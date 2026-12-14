//! The heads and the hierarchy pages of the files: fetched by range requests as the streaming asks, parsed by
//! `isard_layers::lidar` (COPC, EPT, Potree), the CRS asked of the page (`resolve`), read into the tree's source
//! (`PointCloudSource::read_head`, `read_page`)

use super::{Arrival, PointCloudLayer, Request, Stop};
#[cfg(target_arch = "wasm32")]
use crate::js::get as js_get;
use isard_layers::lidar::copc::{Copc, Entry, Head, Info, Key, MAX_PAGE, Page, parse_page};
use isard_layers::lidar::frame::Units;
use isard_layers::lidar::points::Layout;
use isard_layers::lidar::source::Content;
#[cfg(not(target_arch = "wasm32"))]
use std::rc::Rc;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsCast;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

/// The page's CRS for a file: `(wkt: string | undefined, code: number | undefined) => { inverse, code? } | undefined`,
/// its `crs` option, else the one registered or built in (its geodesy module) that the file's EPSG code names
#[cfg(target_arch = "wasm32")]
pub type Resolve = js_sys::Function;
/// The application's own CRS for a cloud whose files name no CRS built in: its inverse, and the EPSG code it is when it
/// is one (the geoid's default); none to take the CRS each file names, built in
#[cfg(not(target_arch = "wasm32"))]
pub type Resolve = Option<(Inverse, Option<u32>)>;

/// x, y pairs of a CRS to longitudes, latitudes (degrees), as many: the application's own
#[cfg(not(target_arch = "wasm32"))]
pub type Inverse = Rc<dyn Fn(&[f64]) -> Vec<f64>>;

/// What the page or the application says of a cloud's CRS beyond its files (`addPointCloud`'s `geoid`,
/// `verticalScale`, `verticalOffset`): each, when said, over what a file says
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PointCloudCrs {
    /// Its altitudes are above the geoid (NGF-IGN69), raised by the RAF20 geoid height; else as the file's CRS says
    /// (Lambert 93 and the CC zones, a WKT naming IGN69 or NGF: `isard_geodesy::file_crs::geoid_by_default`)
    pub geoid: Option<bool>,
    /// Metres of a unit of z; else the WKT's vertical unit, else 1
    pub vertical_scale: Option<f64>,
    /// Metres added to its altitudes where it stands (after the scale and the geoid); else 0
    pub vertical_offset: Option<f64>,
}

impl PointCloudCrs {
    /// From the page's three numbers: the geoid (1 yes, 0 no, else unsaid), the vertical scale and offset (not a
    /// number: unsaid)
    #[must_use]
    pub fn from_page(numbers: &[f64]) -> Self {
        let at = |i: usize| numbers.get(i).copied().filter(|v| v.is_finite());

        Self {
            // 1 or 0 exactly, the page's flag: anything else unsaid
            geoid: at(0).and_then(|v| match v.to_bits() {
                b if b == 1f64.to_bits() => Some(true),
                b if b == 0f64.to_bits() => Some(false),
                _ => None,
            }),
            vertical_scale: at(1).filter(|v| *v > 0.0),
            vertical_offset: at(2),
        }
    }
}

/// A file whole: a Potree's or an EPT's metadata, a node's own file
async fn fetch_file(url: &str) -> Result<Vec<u8>, String> {
    #[cfg(target_arch = "wasm32")]
    return browser_fetch(isard_system::Request {
        priority: isard_system::Priority::High,
        ..isard_system::Request::new(url)
    })
    .await;
    #[cfg(not(target_arch = "wasm32"))]
    return crate::host::native::fetch_bytes(url, false, &crate::host::Abort::default()).await;
}

/// `length` bytes of a file from `start` (a range request): a COPC file's head, a hierarchy page
async fn fetch_range(url: &str, start: u64, length: u64) -> Result<Vec<u8>, String> {
    #[cfg(target_arch = "wasm32")]
    {
        let body = browser_fetch(isard_system::Request {
            priority: isard_system::Priority::High,
            range: Some(start..start + length.max(1)),
            ..isard_system::Request::new(url)
        })
        .await?;
        let length = usize::try_from(length).map_err(|e| e.to_string())?;

        // A server that ignores ranges answers with the whole file: cut when it holds the range (a small file)
        if body.len() <= length {
            return Ok(body);
        }

        let start = usize::try_from(start).map_err(|e| e.to_string())?;

        body.get(start..start + length)
            .map(<[u8]>::to_vec)
            .ok_or_else(|| format!("{url}: the server ignores range requests (HTTP 206 expected)"))
    }
    #[cfg(not(target_arch = "wasm32"))]
    return crate::host::native::fetch_range(url, start, length, (&crate::host::Abort::default(), 1)).await;
}

/// A request through the browser's `Fetch` port (`isard_system::web::Browser`, the page's request rules): its body,
/// nothing there an error
#[cfg(target_arch = "wasm32")]
pub(super) async fn browser_fetch(request: isard_system::Request) -> Result<Vec<u8>, String> {
    use isard_system::Fetch as _;

    match isard_system::web::Browser::new(None).fetch(&request).await {
        Ok(Some(body)) => Ok(body.to_vec()),
        Ok(None) => Err(format!("{}: nothing there", request.url)),
        Err(e) => Err(format!("{}: {e}", request.url)),
    }
}

/// Bytes asked for first: the header and the VLRs of a COPC file (1.5 KB with a WKT), its info VLR at 375
pub(super) const HEAD_BYTES: u64 = 65_536;
/// The most the VLRs may hold
const MAX_HEAD: usize = 16 << 20;

/// How x, y pairs of a file's CRS go to longitudes and latitudes
enum Inversion {
    /// A CRS built in (`isard_geodesy::crs`), natively; in a browser the page's geodesy module (the same crate) is
    /// asked for it, the engine's module left without its tables
    #[cfg(not(target_arch = "wasm32"))]
    BuiltIn(isard_geodesy::crs::Crs),
    /// The page's own: `(xy: Float64Array) => Float64Array`
    #[cfg(target_arch = "wasm32")]
    Page(js_sys::Function),
    /// The application's own
    #[cfg(not(target_arch = "wasm32"))]
    Own(Inverse),
}

/// The CRS of a file
pub(super) struct Crs {
    inverse: Inversion,
    /// Its ground, the metres of its units
    pub(super) units: Units,
}

impl Crs {
    /// Longitudes and latitudes of x, y pairs
    pub(super) fn inverse(&self, xy: &[f64]) -> Result<Vec<f64>, String> {
        let out = match &self.inverse {
            #[cfg(not(target_arch = "wasm32"))]
            Inversion::BuiltIn(crs) => xy
                .as_chunks::<2>()
                .0
                .iter()
                .flat_map(|&[x, y]| crs.inverse(glam::DVec2::new(x, y)).to_array())
                .collect(),
            #[cfg(target_arch = "wasm32")]
            Inversion::Page(inverse) => {
                let out = inverse
                    .call1(&JsValue::NULL, &js_sys::Float64Array::from(xy))
                    .map_err(|e| format!("{e:?}"))?;
                let out: js_sys::Float64Array = out.dyn_into().map_err(|_| "the CRS's inverse gave no Float64Array")?;

                out.to_vec()
            }
            #[cfg(not(target_arch = "wasm32"))]
            Inversion::Own(inverse) => inverse(xy),
        };

        if out.len() != xy.len() || !out.iter().all(|v| v.is_finite()) {
            return Err("the CRS's inverse gave positions that are not numbers".into());
        }

        Ok(out)
    }
}

/// How a cloud keeps its nodes
pub(super) enum Format {
    /// A COPC file: each node a LAZ chunk of it, read by a range request, decompressed as its LAZ VLR says
    Copc { laz: Vec<u8> },
    /// An EPT: each node a LAZ file beside its `ept.json` (`base`: the folder, its trailing `/` included), each
    /// hierarchy file too
    Ept { base: String },
    /// A Potree 2.0: its hierarchy's chunks ranges of `hierarchy.bin`, its nodes ranges of `octree.bin`, beside its
    /// `metadata.json` (`base`: the folder), stored as `layout` says
    Potree {
        base: String,
        layout: isard_layers::lidar::potree::Layout,
    },
    /// A Potree 1.x: each node a file (`r….bin`, `.laz` or `.las`) in the octree's folder (`base`, its trailing `/`
    /// included), each hierarchy file (`r….hrc`) every `step` levels
    Potree1 {
        base: String,
        step: u32,
        nodes: isard_layers::lidar::potree1::Nodes,
    },
}

/// A file once its head is read
pub(super) struct Cloud {
    /// Its URL
    pub(super) url: String,
    pub(super) format: Format,
    /// Its octree's cube and spacing
    pub(super) info: Info,
    pub(super) crs: Crs,
    pub(super) layout: Layout,
    /// Points of the whole cloud
    pub(super) points: u64,
    /// The LAS point format of a COPC file (an EPT's nodes say theirs)
    pub(super) point_format: Option<u8>,
    /// The lowest and highest altitudes of its points (CRS z)
    pub(super) altitudes: [f64; 2],
    /// The WKT of its CRS, as the file gives it
    pub(super) wkt: Option<String>,
    /// Its points have colors (LAS point formats 2, 3, 7 and 8; an EPT's schema with them, a Potree's attributes)
    pub(super) colors: bool,
    /// The center of its cube: longitude, latitude
    pub(super) center: [f64; 2],
}

impl Cloud {
    /// The URL of a node's own file, for the formats of a file a node (EPT, Potree 1.x): its points, or its
    /// hierarchy (`hierarchy`); None for the others
    pub(super) fn node_url(&self, key: &Key, hierarchy: bool) -> Option<String> {
        match &self.format {
            Format::Ept { base } => {
                let (folder, extension) = if hierarchy {
                    ("ept-hierarchy", "json")
                } else {
                    ("ept-data", "laz")
                };

                Some(format!(
                    "{base}{folder}/{}.{extension}",
                    isard_layers::lidar::ept::key_name(key)
                ))
            }
            Format::Potree1 { base, step, nodes } => {
                let extension = match nodes {
                    _ if hierarchy => "hrc",
                    isard_layers::lidar::potree1::Nodes::Binary(_) => "bin",
                    isard_layers::lidar::potree1::Nodes::Las(extension) => extension,
                };

                Some(format!(
                    "{base}{}",
                    isard_layers::lidar::potree1::path(key, *step, extension)
                ))
            }
            Format::Copc { .. } | Format::Potree { .. } => None,
        }
    }

    /// The entries of the hierarchy page of node `key`, as its format writes them
    fn parse_page(&self, bytes: &[u8], key: Key) -> Result<Vec<Entry>, String> {
        match &self.format {
            Format::Ept { .. } => isard_layers::lidar::ept::parse_hierarchy(bytes),
            Format::Potree { .. } => isard_layers::lidar::potree::parse_hierarchy(bytes, key),
            Format::Potree1 { step, .. } => isard_layers::lidar::potree1::parse_hierarchy(bytes, key, *step),
            Format::Copc { .. } => parse_page(bytes),
        }
    }
}

/// What a head says: the file open, or more bytes to ask for (its VLRs past the first)
enum Read {
    Open(Box<Cloud>),
    More(u64),
}

/// The page's own CRS for a file (`resolve`, of its WKT and the EPSG code it names): its inverse and the code it is,
/// none to take the CRS built in
#[cfg(target_arch = "wasm32")]
fn own(wkt: Option<&str>, code: Option<u32>, resolve: &Resolve) -> Result<Option<(Inversion, Option<u32>)>, String> {
    let wkt = wkt.map_or(JsValue::UNDEFINED, JsValue::from_str);
    let code = code.map_or(JsValue::UNDEFINED, JsValue::from);
    let resolved = resolve.call2(&JsValue::NULL, &wkt, &code).map_err(|e| {
        e.dyn_ref::<js_sys::Error>()
            .map_or_else(|| format!("{e:?}"), |e| String::from(e.message()))
    })?;

    if resolved.is_undefined() || resolved.is_null() {
        return Ok(None);
    }

    let inverse: js_sys::Function = js_get(&resolved, "inverse")
        .dyn_into()
        .map_err(|_| "the CRS has no inverse")?;

    Ok(Some((
        Inversion::Page(inverse),
        js_get(&resolved, "code").as_f64().map(|c| c as u32),
    )))
}

/// The application's own CRS (`resolve`), for every file
#[cfg(not(target_arch = "wasm32"))]
#[expect(clippy::unnecessary_wraps, reason = "the same call as the page's, which may throw")]
fn own(_wkt: Option<&str>, _code: Option<u32>, resolve: &Resolve) -> Result<Option<(Inversion, Option<u32>)>, String> {
    Ok(resolve
        .as_ref()
        .map(|(inverse, code)| (Inversion::Own(inverse.clone()), *code)))
}

/// The CRS built in that `code` names, natively (`isard_geodesy::crs`)
#[cfg(not(target_arch = "wasm32"))]
fn built_in(code: u32) -> Result<Inversion, String> {
    isard_geodesy::crs::Crs::from_epsg(code)
        .map(Inversion::BuiltIn)
        .ok_or_else(|| not_built_in(code))
}

/// In a browser, the page gives every CRS it knows (`resolve`: built in by its geodesy module, or registered): one it
/// did not give is not built in
#[cfg(target_arch = "wasm32")]
fn built_in(code: u32) -> Result<Inversion, String> {
    Err(not_built_in(code))
}

/// The message of a file whose CRS is neither built in nor given
fn not_built_in(code: u32) -> String {
    format!("the CRS of the file, EPSG:{code}, is not built in: give it as `crs` (proj4('EPSG:{code}'))")
}

/// The CRS of a file from its WKT (`isard_geodesy::file_crs`: its EPSG code, its vertical unit): the page's or the application's own
/// when it has one (`own`), else the one built in that the code names; its ground from the options (`options`) over
/// what the file says (the geoid by default for Lambert 93, the CC zones, a WKT naming IGN69 or NGF); the metres of its
/// units measured at the octree's center. Every platform's
fn resolve_crs(wkt: Option<&str>, info: &Info, (resolve, options): (&Resolve, &PointCloudCrs)) -> Result<Crs, String> {
    let file = isard_geodesy::file_crs::read(wkt.unwrap_or_default());
    let (inverse, code) = if let Some((inverse, code)) = own(wkt, file.code, resolve)? {
        (inverse, code.or(file.code))
    } else {
        let code = file.code.ok_or("the file names no CRS: give it as `crs`")?;

        (built_in(code)?, Some(code))
    };
    let mut crs = Crs {
        inverse,
        units: Units {
            geoid: options
                .geoid
                .unwrap_or_else(|| isard_geodesy::file_crs::geoid_by_default(code, wkt)),
            vertical: options.vertical_scale.or(file.vertical_scale).unwrap_or(1.0),
            metres: 1.0,
            offset: options.vertical_offset.unwrap_or(0.0),
        },
    };

    // Metres of a unit of the CRS, as every platform measures it
    crs.units.metres = isard_layers::lidar::frame::unit_metres(info, |xy| crs.inverse(xy))?;

    Ok(crs)
}

/// A cloud open: the center of its cube placed by its CRS
fn open(mut cloud: Cloud) -> Result<Read, String> {
    let [x, y, z] = cloud.info.center;
    let center = isard_layers::lidar::frame::geodetic(&[[x, y, z]], &cloud.crs.units, |xy| cloud.crs.inverse(xy))?[0];

    cloud.center = [center.x, center.y];

    Ok(Read::Open(Box::new(cloud)))
}

/// A file's head read: a Potree's `metadata.json` or `cloud.js`, an EPT's `ept.json` (`url` its address), else a COPC
/// file's header and VLRs; the CRS from the page (`resolve`)
fn read_head(bytes: &[u8], url: &str, crs: (&Resolve, &PointCloudCrs)) -> Result<Read, String> {
    // A cloud of files beside its metadata: its layout each node's own, this one a placeholder, its colors those of
    // the metadata
    let files = |format: Format, info: Info, wkt: Option<String>, points: u64, altitudes: [f64; 2], colors: bool| {
        open(Cloud {
            url: url.to_owned(),
            format,
            crs: resolve_crs(wkt.as_deref(), &info, crs)?,
            info,
            layout: Layout {
                format: if colors { 3 } else { 1 },
                record_length: 34,
                scale: [1.0; 3],
                offset: [0.0; 3],
            },
            points,
            point_format: None,
            altitudes,
            wkt,
            colors,
            center: [0.0; 2],
        })
    };

    if is_potree(url) {
        let p = isard_layers::lidar::potree::parse(bytes)?;
        let format = Format::Potree {
            base: folder(url),
            layout: p.layout,
        };

        return files(format, p.info, p.crs, p.points, p.altitudes, p.colors);
    }
    if is_potree1(url) {
        let p = isard_layers::lidar::potree1::parse(bytes)?;
        let format = Format::Potree1 {
            base: format!("{}{}/", folder(url), p.octree_dir),
            step: p.step,
            nodes: p.nodes,
        };

        return files(format, p.info, p.crs, p.points, p.altitudes, p.colors);
    }
    if is_ept(url) {
        let e = isard_layers::lidar::ept::parse(bytes)?;

        return files(
            Format::Ept { base: folder(url) },
            e.info,
            e.crs,
            e.points,
            e.altitudes,
            e.colors,
        );
    }

    let copc = match Copc::parse(bytes)? {
        Head::Ready(copc) => *copc,
        Head::More(n) if n <= MAX_HEAD && bytes.len() < n => return Ok(Read::More(n as u64)),
        Head::More(_) => return Err("VLRs too large".into()),
    };
    let crs = resolve_crs(copc.wkt.as_deref(), &copc.info, crs)?;
    let header = &copc.header;
    let layout = Layout {
        format: header.point_format,
        record_length: usize::from(header.record_length),
        scale: header.scale,
        offset: header.offset,
    };

    open(Cloud {
        url: url.to_owned(),
        info: copc.info,
        crs,
        colors: layout.has_colors(),
        layout,
        points: header.point_count,
        point_format: Some(header.point_format),
        altitudes: [header.min[2], header.max[2]],
        wkt: copc.wkt,
        format: Format::Copc { laz: copc.laz },
        center: [0.0; 2],
    })
}

/// Whether a URL is an EPT's `ept.json`
pub(super) fn is_ept(url: &str) -> bool {
    url.split(['?', '#'])
        .next()
        .is_some_and(|path| path.ends_with("ept.json"))
}

/// Whether a URL is a Potree 2.0's `metadata.json`
pub(super) fn is_potree(url: &str) -> bool {
    url.split(['?', '#'])
        .next()
        .is_some_and(|path| path.ends_with("metadata.json"))
}

/// Whether a URL is a Potree 1.x's `cloud.js`
pub(super) fn is_potree1(url: &str) -> bool {
    url.split(['?', '#'])
        .next()
        .is_some_and(|path| path.ends_with("cloud.js"))
}

/// The folder of a URL, its trailing `/` included: where a cloud's other files are
pub(super) fn folder(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);

    path[..path.rfind('/').map_or(0, |i| i + 1)].to_owned()
}

/// An error of a file, in the console
pub(super) fn fail(url: &str, error: &str) {
    crate::host::error(&format!("Point cloud {url}: {error}"));
}

/// Whether a failed request is the network's (asked again after a pause), not a refusal (`setAllowedOrigins`, final)
fn network(error: &str) -> bool {
    #[cfg(target_arch = "wasm32")]
    return !crate::host::web::is_refused(error);
    #[cfg(not(target_arch = "wasm32"))]
    return {
        let _ = error;

        true
    };
}

impl PointCloudLayer {
    /// Fetches the head of the file at `url` (its first `length` bytes for a COPC file) for node `node`
    pub(super) fn fetch_head(&self, (node, id): (u32, u32), url: &str, length: u64) -> Request {
        let url = url.to_owned();

        self.spawn((node, id), async move {
            // A Potree's or an EPT's metadata whole (a few kilobytes), a COPC file's head by a range
            Arrival::Head(if is_ept(&url) || is_potree(&url) || is_potree1(&url) {
                fetch_file(&url).await
            } else {
                fetch_range(&url, 0, length).await
            })
        });

        Request { id, stop: Stop::Never }
    }

    /// Fetches hierarchy page `page` of node `key` of `cloud` for node `node`: the node's hierarchy file (EPT, Potree
    /// 1.x), else the page's range, in a Potree's `hierarchy.bin` or the COPC file. None for a page too large
    pub(super) fn fetch_page(
        &self,
        (node, id): (u32, u32),
        cloud: &Cloud,
        (key, page): (Key, Page),
    ) -> Option<Request> {
        if page.size > MAX_PAGE {
            return None;
        }

        let file = cloud.node_url(&key, true);
        let ranged = match &cloud.format {
            Format::Potree { base, .. } => format!("{base}hierarchy.bin"),
            _ => cloud.url.clone(),
        };

        self.spawn((node, id), async move {
            Arrival::Page(match file {
                Some(file) => fetch_file(&file).await,
                None => fetch_range(&ranged, page.offset, page.size).await,
            })
        });

        Some(Request { id, stop: Stop::Never })
    }

    /// A head arrived for node `node` (`key` in the tree): read into the tree (the file open), or its VLRs asked whole,
    /// or given up (not a cloud, a CRS the page does not know: never asked again), or asked again after a pause (the
    /// network)
    pub(super) fn receive_head(&mut self, (node, key): (u32, u64), bytes: Result<Vec<u8>, String>, now: f64) {
        let Some(source) = &mut self.source else {
            return;
        };
        let Some(Content::Head { file, url }) = source.content(key) else {
            return;
        };
        let url = url.to_owned();
        let read = bytes
            .map_err(|e| (network(&e), e))
            .and_then(|b| read_head(&b, &url, (&self.resolve, &self.crs_options)).map_err(|e| (false, e)));

        match read {
            Ok(Read::Open(cloud)) => {
                match source.read_head(key, cloud.info, cloud.crs.units, |xy| cloud.crs.inverse(xy)) {
                    Ok(children) => {
                        if self.clouds.len() <= file {
                            self.clouds.resize_with(file + 1, || None);
                        }
                        self.clouds[file] = Some(*cloud);
                        self.streaming.children_loaded(node, &*source, &children);
                    }
                    Err(e) => {
                        fail(&url, &e);
                        self.streaming.missing(node);
                    }
                }
            }
            Ok(Read::More(length)) => {
                let request = self.fetch_head((node, super::next_request()), &url, length);

                self.requests.insert(node, request);
            }
            Err((true, e)) => {
                fail(&url, &format!("{e}; retried"));
                self.streaming.failed(node, now);
            }
            Err((false, e)) => {
                fail(&url, &e);
                self.streaming.missing(node);
            }
        }
    }

    /// A hierarchy page arrived for node `node` (`key` in the tree): read into the tree, or asked again after a pause
    /// (the network), or given up (a page that cannot be read)
    pub(super) fn receive_page(&mut self, (node, key): (u32, u64), bytes: Result<Vec<u8>, String>, now: f64) {
        let Some(source) = &mut self.source else {
            return;
        };
        let Some(Content::Page { file, key: page, .. }) = source.content(key) else {
            return;
        };
        let Some(cloud) = self.clouds.get(file).and_then(Option::as_ref) else {
            return;
        };

        match bytes {
            Ok(bytes) => {
                let read = cloud
                    .parse_page(&bytes, page)
                    .and_then(|entries| source.read_page(key, &entries, |xy| cloud.crs.inverse(xy)));

                match read {
                    Ok(children) => self.streaming.children_loaded(node, &*source, &children),
                    Err(e) => {
                        fail(&cloud.url, &format!("hierarchy page: {e}"));
                        self.streaming.missing(node);
                    }
                }
            }
            Err(e) if network(&e) => {
                fail(&cloud.url, &format!("hierarchy page: {e}; retried"));
                self.streaming.failed(node, now);
            }
            Err(e) => {
                fail(&cloud.url, &format!("hierarchy page: {e}"));
                self.streaming.missing(node);
            }
        }
    }
}
