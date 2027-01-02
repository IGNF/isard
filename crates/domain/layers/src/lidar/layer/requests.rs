//! What the streaming asks for, from its request to the GPU, read in this order:
//!
//! 1. `request`: a node's content asked as a task (`lidar::task`, on the application's threads or the page's decoding
//!    workers through the `Tasks` port): a cell's or a VPC's files, a file's head, a hierarchy page, a node's points with
//!    the grid that places them (made here from the file's CRS); a cell's files the application's own asked of its
//!    function;
//! 2. `receive`, the frame's first step: what the requests gave taken in. Files are read into the tree
//!    (`receive_files`); a head (`receive_head`) is parsed by its format (COPC, EPT, Potree), its CRS asked of the
//!    application (`Resolve`), and kept as a `Cloud`; a hierarchy page (`receive_page`) is read into the tree; a node's
//!    vertices are queued;
//! 3. `upload_next`, the frame's upload step: the vertices queued put on the GPU within the frame's budget.

use super::{DrawnNode, Inverse, PointCloudCrs, PointCloudLayer, Request, Resolve, Stop};
use crate::lidar::copc::{Copc, Entry, Head, Info, Key, MAX_PAGE, Page, parse_page};
use crate::lidar::files::{PointCloudFile, folder, is_ept, is_potree, is_potree1};
use crate::lidar::frame::{Units, node_grid};
use crate::lidar::pick::Anchor;
use crate::lidar::points::Layout;
use crate::lidar::source::{Content, Files};
use crate::lidar::style::intensity_range;
use crate::lidar::task::{Loaded, NodePoints as Stored, NodeTask, PointCloudTask, Vertices};
use isard_graphic_engine::renderer::meshes::UploadedPoints;
use isard_graphic_engine::renderer::meshes::vertices::points::STRIDE;
use isard_rhi::memory::{BufferUse, Gpu};
use std::rc::Rc;

/// The CRS of a file
pub(super) struct Crs {
    inverse: Inverse,
    /// Its ground, the metres of its units
    pub(super) units: Units,
}

impl Crs {
    /// Longitudes and latitudes of x, y pairs
    pub(super) fn inverse(&self, xy: &[f64]) -> Result<Vec<f64>, String> {
        let out = (self.inverse)(xy)?;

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
        layout: crate::lidar::potree::Layout,
    },
    /// A Potree 1.x: each node a file (`r….bin`, `.laz` or `.las`) in the octree's folder (`base`, its trailing `/`
    /// included), each hierarchy file (`r….hrc`) every `step` levels
    Potree1 {
        base: String,
        step: u32,
        nodes: crate::lidar::potree1::Nodes,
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
                    crate::lidar::ept::key_name(key)
                ))
            }
            Format::Potree1 { base, step, nodes } => {
                let extension = match nodes {
                    _ if hierarchy => "hrc",
                    crate::lidar::potree1::Nodes::Binary(_) => "bin",
                    crate::lidar::potree1::Nodes::Las(extension) => extension,
                };

                Some(format!("{base}{}", crate::lidar::potree1::path(key, *step, extension)))
            }
            Format::Copc { .. } | Format::Potree { .. } => None,
        }
    }

    /// The entries of the hierarchy page of node `key`, as its format writes them
    fn parse_page(&self, bytes: &[u8], key: Key) -> Result<Vec<Entry>, String> {
        match &self.format {
            Format::Ept { .. } => crate::lidar::ept::parse_hierarchy(bytes),
            Format::Potree { .. } => crate::lidar::potree::parse_hierarchy(bytes, key),
            Format::Potree1 { step, .. } => crate::lidar::potree1::parse_hierarchy(bytes, key, *step),
            Format::Copc { .. } => parse_page(bytes),
        }
    }
}

impl PointCloudLayer {
    /// Starts the request of node `node` (`key` in the tree) as its content says (`urgent`: one of the view's first,
    /// asked before the others); one that cannot start leaves the node without content for good
    pub(super) fn request(&mut self, node: u32, key: u64, urgent: bool) {
        let Some(source) = &self.source else {
            return;
        };
        let id = isard_system::next_task_id();
        let started = match source.content(key) {
            Some(Content::Cell { bbox, .. }) if matches!(source.files_from(), Files::Asked { .. }) => {
                self.ask_own_files((node, id), bbox)
            }
            Some(content) => self.task_of(key, content, urgent).and_then(|(task, anchor)| {
                self.tasks
                    .borrow_mut()
                    .start(task.task(id))
                    .map_err(|e| format!("{}: {e}", task.url()))?;

                Ok(Request {
                    id,
                    stop: Stop::Task,
                    anchor,
                })
            }),
            // Never asked: the streaming asks only for the nodes with a content
            None => return,
        };

        match started {
            Ok(request) => {
                self.requests.insert(node, request);
            }
            Err(e) => {
                self.fail(self.url_of(node), &e);
                self.streaming.missing(node);
            }
        }
    }

    /// The task loading `content` (node `key` in the tree), and where a node's points are anchored
    fn task_of(
        &self,
        key: u64,
        content: Content<'_>,
        urgent: bool,
    ) -> Result<(PointCloudTask, Option<Anchor>), String> {
        let task = match content {
            Content::Cell { tile, .. } => PointCloudTask::IndexTile(tile),
            Content::Vpc(url) => PointCloudTask::Vpc { url: url.to_owned() },
            Content::Head { url, .. } => PointCloudTask::Head { url: url.to_owned() },
            Content::Page { file, key, page } => page_task(self.cloud(file)?, key, page)?,
            Content::Points {
                file,
                key: node,
                offset,
                size,
                count,
            } => {
                let cloud = self.cloud(file)?;
                let (cube, units) = self
                    .source
                    .as_ref()
                    .and_then(|source| source.cube(key))
                    .ok_or("a node of no octree")?;
                let (grid, position, up, base) = node_grid(cube, &units, |xy| cloud.crs.inverse(xy))?;
                let (url, range, points) = node_points(cloud, &node, (offset, size, count))?;
                let task = NodeTask {
                    url,
                    range,
                    points,
                    grid: Box::new(grid),
                    urgent,
                };

                return Ok((PointCloudTask::Node(task), Some(Anchor { position, up, base })));
            }
        };

        Ok((task, None))
    }

    /// File `file` of the source, once its head is read
    fn cloud(&self, file: usize) -> Result<&Cloud, String> {
        self.clouds
            .get(file)
            .and_then(Option::as_ref)
            .ok_or_else(|| "a file not open".to_owned())
    }

    /// Asks the application's function for its files over a cell's box (`bbox`: west, south, east, north), what it
    /// gives put in the inbox
    fn ask_own_files(&self, (node, id): (u32, u32), bbox: [f64; 4]) -> Result<Request, String> {
        let own = self.own.as_ref().ok_or("no function giving the files")?;
        let (inbox, host) = (self.inbox.clone(), self.host.clone());
        let stop = own(
            bbox,
            Box::new(move |files| {
                inbox.borrow_mut().push((node, id, files));
                host.redraw();
            }),
        );

        Ok(Request {
            id,
            stop: Stop::Own(stop),
            anchor: None,
        })
    }

    /// Stops a request the streaming no longer wants: its task (not run if not yet, its result dropped), the
    /// application's files of a cell as its function said
    pub(super) fn stop(&self, request: Request) {
        match request.stop {
            Stop::Task => self.tasks.borrow_mut().cancel(request.id),
            Stop::Own(Some(stop)) => stop(),
            Stop::Own(None) => {}
        }
    }

    /// Takes in what the current requests gave (the files of a cell read into its children, heads, pages, nodes'
    /// vertices queued for their upload); the answer to a request stopped, then asked again, does not count
    pub fn receive(&mut self) {
        let now = self.host.now();
        let own: Vec<_> = self.inbox.borrow_mut().drain(..).collect();

        for (node, id, files) in own {
            if self.requests.get(&node).is_some_and(|request| request.id == id) {
                self.requests.remove(&node);
                if files.is_ok() {
                    self.host.arrived();
                }
                self.receive_files(node, files, now);
            }
        }

        let mut finished: Vec<_> = {
            let mut tasks = self.tasks.borrow_mut();

            self.requests
                .iter()
                .filter(|(_, request)| matches!(request.stop, Stop::Task))
                .filter_map(|(&node, request)| Some((request.id, node, Loaded::from_output(tasks.take(request.id)?))))
                .collect()
        };

        // In the order they were asked, the view's first ones first: not that of the map holding the requests, which
        // changes from one run to the next, the first node uploaded giving the range of the intensities
        finished.sort_unstable_by_key(|&(id, ..)| id);

        for (_, node, loaded) in finished {
            let Some(request) = self.requests.remove(&node) else {
                continue;
            };

            if matches!(loaded, Ok(Loaded::Children(_) | Loaded::Files(_) | Loaded::Vertices(_))) {
                self.host.arrived();
            }

            match loaded {
                Ok(Loaded::Children(bytes)) => self.receive_children(node, &bytes, now),
                Ok(Loaded::Files(files)) => self.receive_files(node, Ok(files), now),
                Ok(Loaded::Vertices(vertices)) => {
                    if let Some(anchor) = request.anchor {
                        let key = self.streaming.tree().key(node);

                        self.queue.push_back((node, key, vertices, anchor));
                    }
                }
                Ok(Loaded::Missing) => {
                    self.fail(self.url_of(node), "nothing there");
                    self.streaming.missing(node);
                }
                Ok(Loaded::Unreadable(why)) => {
                    self.fail(self.url_of(node), &why);
                    self.streaming.missing(node);
                }
                // The page's rules (`setAllowedOrigins`) have said it
                Ok(Loaded::Refused) => self.streaming.missing(node),
                Ok(Loaded::Throttled) => {
                    self.fail(
                        self.url_of(node),
                        "its server is down or asks for fewer requests; retried",
                    );
                    self.streaming.throttled(node, now);
                }
                Err(e) => {
                    self.fail(self.url_of(node), &format!("{e}; retried"));
                    self.streaming.failed(node, now);
                }
            }
        }
    }

    /// Tells the host an error of a file
    pub(super) fn fail(&self, url: &str, error: &str) {
        self.host.failed(&format!("Point cloud {url}: {error}"), url);
    }

    /// The URL of node `node`'s file, for a message
    fn url_of(&self, node: u32) -> &str {
        let key = self.streaming.tree().key(node);

        match self
            .source
            .as_ref()
            .and_then(|source| Some((source, source.content(key)?)))
        {
            Some((_, Content::Head { url, .. } | Content::Vpc(url))) => url,
            Some((source, Content::Page { file, .. } | Content::Points { file, .. })) => source.url(file),
            _ => "",
        }
    }

    /// The bytes of a head, a hierarchy page or a VPC arrived for node `node`, read as its content says
    fn receive_children(&mut self, node: u32, bytes: &[u8], now: f64) {
        let key = self.streaming.tree().key(node);

        match self.source.as_ref().and_then(|source| source.content(key)) {
            Some(Content::Head { .. }) => self.receive_head((node, key), bytes),
            Some(Content::Page { .. }) => self.receive_page((node, key), bytes),
            // The others' URLs against its own (a `data:` URL holds one)
            Some(Content::Vpc(url)) => {
                let base = (!url.starts_with("data:")).then_some(url);
                let files = crate::lidar::files::vpc::files(bytes, base);

                self.receive_files(node, files, now);
            }
            _ => {}
        }
    }

    /// A head arrived for node `node` (`key` in the tree): read into the tree (the file open), or given up (not a
    /// cloud, a CRS the application does not know: never asked again)
    fn receive_head(&mut self, (node, key): (u32, u64), bytes: &[u8]) {
        let Some(source) = &mut self.source else {
            return;
        };
        let Some(Content::Head { file, url }) = source.content(key) else {
            return;
        };
        let url = url.to_owned();
        let read = read_head(bytes, &url, (&self.resolve, &self.crs_options)).and_then(|cloud| {
            Ok((
                source.read_head(key, cloud.info, cloud.crs.units, |xy| cloud.crs.inverse(xy))?,
                cloud,
            ))
        });

        match read {
            Ok((children, cloud)) => {
                if self.clouds.len() <= file {
                    self.clouds.resize_with(file + 1, || None);
                }
                self.clouds[file] = Some(cloud);
                self.streaming.children_loaded(node, &*source, &children);
            }
            Err(e) => {
                self.fail(&url, &e);
                self.streaming.missing(node);
            }
        }
    }

    /// A hierarchy page arrived for node `node` (`key` in the tree): read into the tree, or given up (a page that
    /// cannot be read)
    fn receive_page(&mut self, (node, key): (u32, u64), bytes: &[u8]) {
        let Some(source) = &mut self.source else {
            return;
        };
        let Some(Content::Page { file, key: page, .. }) = source.content(key) else {
            return;
        };
        let Some(cloud) = self.clouds.get(file).and_then(Option::as_ref) else {
            return;
        };
        let read = cloud
            .parse_page(bytes, page)
            .and_then(|entries| source.read_page(key, &entries, |xy| cloud.crs.inverse(xy)));

        match read {
            Ok(children) => self.streaming.children_loaded(node, &*source, &children),
            Err(e) => {
                let url = cloud.url.clone();

                self.fail(&url, &format!("hierarchy page: {e}"));
                self.streaming.missing(node);
            }
        }
    }

    /// The files of a cell, or of the VPC, arrived for node `node`: read into its children (a footprint each), or asked
    /// again after a pause
    fn receive_files(&mut self, node: u32, files: Result<Vec<PointCloudFile>, String>, now: f64) {
        let Some(source) = &mut self.source else {
            return;
        };

        match files {
            Ok(files) => {
                let children = source.read_files(self.streaming.tree().key(node), files);

                self.streaming.children_loaded(node, &*source, &children);
            }
            Err(e) => {
                let url = self.url_of(node);

                self.host.failed(&format!("isard: a point cloud's files: {e}"), url);
                self.streaming.failed(node, now);
            }
        }
    }

    /// Whether nodes came from their tasks and wait for their upload (`upload_next`)
    #[must_use]
    pub fn uploads_waiting(&self) -> bool {
        !self.queue.is_empty()
    }

    /// Uploads the first node come from its task through `gpu` in frame `frame`, where its request anchored it (one no
    /// longer waited for, stopped meanwhile, its node maybe another's since, dropped); whether others still wait
    pub fn upload_next(&mut self, gpu: &dyn Gpu, frame: u64) -> bool {
        if let Some((node, key, vertices, anchor)) = self.queue.pop_front()
            && self.streaming.awaits(node)
            && self.streaming.tree().key(node) == key
        {
            self.upload_node(gpu, frame, node, (&vertices, anchor));
        }

        !self.queue.is_empty()
    }

    /// Puts a node's vertices on the GPU, where its request anchored it: the content of its node. A node without
    /// points, though its hierarchy says it has some, has nothing to draw: not asked again
    fn upload_node(&mut self, gpu: &dyn Gpu, frame: u64, node: u32, (vertices, anchor): (&Vertices, Anchor)) {
        let vertices = vertices.bytes();

        if self.auto_intensity.is_none() {
            self.auto_intensity = intensity_range(vertices);
        }

        let count = (vertices.len() / STRIDE) as u32;

        if count == 0 {
            self.streaming.missing(node);

            return;
        }

        // Instances, which a point picked is copied out of (`picked_vertex`)
        let buffer = gpu.buffer(BufferUse::Instances, vertices);
        let points = DrawnNode {
            points: UploadedPoints { buffer, count },
            anchor,
            used: frame,
        };
        let bytes = points.bytes();

        // No longer waited for: freed with the frame's
        if let Err(points) = self.streaming.loaded(node, points, bytes) {
            self.released.push(points);
        }
    }
}

/// The task of hierarchy page `page` of node `key` of `cloud`: the node's hierarchy file (EPT, Potree 1.x), else the
/// page's range, in a Potree's `hierarchy.bin` or the COPC file
fn page_task(cloud: &Cloud, key: Key, page: Page) -> Result<PointCloudTask, String> {
    if page.size > MAX_PAGE {
        return Err("a hierarchy page too large".to_owned());
    }

    let range = byte_range(page.offset, page.size);

    Ok(match (cloud.node_url(&key, true), &cloud.format) {
        (Some(url), _) => PointCloudTask::Page { url, range: None },
        (None, Format::Potree { base, .. }) => PointCloudTask::Page {
            url: format!("{base}hierarchy.bin"),
            range: Some(range?),
        },
        (None, _) => PointCloudTask::Page {
            url: cloud.url.clone(),
            range: Some(range?),
        },
    })
}

/// The bytes of a file a node or a page takes, as its hierarchy says; an error past what a file may hold
fn byte_range(offset: u64, size: u64) -> Result<std::ops::Range<u64>, String> {
    let end = offset.checked_add(size).ok_or("a node past the end of any file")?;

    Ok(offset..end)
}

/// Where a node's points are and how they are stored: a COPC chunk by its range and LAZ VLR, a Potree 2.0 node by its
/// range, a Potree 1.x binary node's whole file positioned from its corner; an EPT or Potree 1.x node's whole LAS or
/// LAZ file
fn node_points(
    cloud: &Cloud,
    key: &Key,
    (offset, size, count): (u64, u32, u32),
) -> Result<(String, Option<std::ops::Range<u64>>, Stored), String> {
    let range = Some(byte_range(offset, u64::from(size))?);
    let file = || cloud.node_url(key, false).unwrap_or_default();

    Ok(match &cloud.format {
        Format::Copc { laz } => (
            cloud.url.clone(),
            range,
            Stored::Copc {
                laz: laz.clone(),
                layout: cloud.layout,
                count,
            },
        ),
        Format::Potree { base, layout } => (
            format!("{base}octree.bin"),
            range,
            Stored::Potree {
                layout: layout.clone(),
                count,
            },
        ),
        Format::Potree1 {
            nodes: crate::lidar::potree1::Nodes::Binary(layout),
            ..
        } => (
            file(),
            None,
            Stored::Potree {
                layout: crate::lidar::potree1::node_layout(layout, &cloud.info, key),
                count,
            },
        ),
        Format::Ept { .. } | Format::Potree1 { .. } => (file(), None, Stored::LasFile),
    })
}

/// An application's `Resolve`: its own CRS for every file (`own`: its inverse, and the EPSG code it is when it is one),
/// else the one built in (`isard_geodesy::crs`) that the file's WKT names. In a browser, the page's function stands for
/// it (its geodesy module knows the same CRS), the engine's module left without the CRS's tables
#[must_use]
pub fn own_or_built_in(own: Option<(Inverse, Option<u32>)>) -> Resolve {
    Rc::new(move |_wkt, code| {
        if let Some(own) = &own {
            return Ok(own.clone());
        }

        let code = code.ok_or_else(|| unknown_crs(None))?;
        let crs = isard_geodesy::crs::Crs::from_epsg(code).ok_or_else(|| unknown_crs(Some(code)))?;
        let inverse: Inverse = Rc::new(move |xy: &[f64]| {
            Ok(xy
                .as_chunks::<2>()
                .0
                .iter()
                .flat_map(|&[x, y]| crs.inverse(glam::DVec2::new(x, y)).to_array())
                .collect())
        });

        Ok((inverse, Some(code)))
    })
}

/// The message of a file whose CRS is neither built in nor given: the EPSG code it names, if any
#[must_use]
pub fn unknown_crs(code: Option<u32>) -> String {
    match code {
        Some(code) => {
            format!("the CRS of the file, EPSG:{code}, is not built in: give it as `crs` (proj4('EPSG:{code}'))")
        }
        None => "the file names no CRS: give it as `crs`".to_owned(),
    }
}

/// The CRS of a file from its WKT (`isard_geodesy::file_crs`: its EPSG code, its vertical unit), as the application
/// resolves it (`resolve`); its ground from the options (`options`) over what the file says (the geoid by default for
/// Lambert 93, the CC zones, a WKT naming IGN69 or NGF); the metres of its units measured at the octree's center
fn resolve_crs(wkt: Option<&str>, info: &Info, (resolve, options): (&Resolve, &PointCloudCrs)) -> Result<Crs, String> {
    let file = isard_geodesy::file_crs::read(wkt.unwrap_or_default());
    let (inverse, code) = resolve(wkt, file.code)?;
    let code = code.or(file.code);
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
    crs.units.metres = crate::lidar::frame::unit_metres(info, |xy| crs.inverse(xy))?;

    Ok(crs)
}

/// A cloud open: the center of its cube placed by its CRS
fn open(mut cloud: Cloud) -> Result<Cloud, String> {
    let [x, y, z] = cloud.info.center;
    let center = crate::lidar::frame::geodetic(&[[x, y, z]], &cloud.crs.units, |xy| cloud.crs.inverse(xy))?[0];

    cloud.center = [center.x, center.y];

    Ok(cloud)
}

/// A file's head read: a Potree's `metadata.json` or `cloud.js`, an EPT's `ept.json` (`url` its address), else a COPC
/// file's header and VLRs; the CRS from the application (`resolve`)
fn read_head(bytes: &[u8], url: &str, crs: (&Resolve, &PointCloudCrs)) -> Result<Cloud, String> {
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
        let p = crate::lidar::potree::parse(bytes)?;
        let format = Format::Potree {
            base: folder(url),
            layout: p.layout,
        };

        return files(format, p.info, p.crs, p.points, p.altitudes, p.colors);
    }
    if is_potree1(url) {
        let p = crate::lidar::potree1::parse(bytes)?;
        let format = Format::Potree1 {
            base: format!("{}{}/", folder(url), p.octree_dir),
            step: p.step,
            nodes: p.nodes,
        };

        return files(format, p.info, p.crs, p.points, p.altitudes, p.colors);
    }
    if is_ept(url) {
        let e = crate::lidar::ept::parse(bytes)?;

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
        // Its task asked for the VLRs whole, unless they were too large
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lidar::layer::FilesSource;
    use isard_map::camera::Camera;
    use isard_map::map::host::LayerHost;
    use isard_map::map::update::update_alone;
    use isard_rhi::memory::Numbers;
    use isard_system::{HostedTasks, Output, Task, Tasks};
    use std::cell::{Cell, RefCell};

    /// What the layer told its host
    #[derive(Default)]
    struct Told {
        now: Cell<f64>,
        failed: RefCell<Vec<(String, String)>>,
        arrived: Cell<usize>,
    }

    impl LayerHost for Told {
        fn now(&self) -> f64 {
            self.now.get()
        }
        fn redraw(&self) {}
        fn redraw_at(&self, _: f64) {}
        fn error(&self, _: &str) {}
        fn warn(&self, _: &str) {}
        fn failed(&self, message: &str, url: &str) {
            self.failed.borrow_mut().push((message.to_owned(), url.to_owned()));
        }
        fn arrived(&self) {
            self.arrived.set(self.arrived.get() + 1);
        }
    }

    /// A server that answers every task alike
    struct Answers(fn() -> Loaded, Vec<u32>);

    impl Tasks for Answers {
        fn broadcast(&mut self, _: u32, _: &[u8]) {}
        fn start(&mut self, task: Task) {
            self.1.push(task.id);
        }
        fn cancel(&mut self, _: u32) {}
        fn forget(&mut self, _: u32) {}
        fn finished(&mut self) -> Vec<(u32, Output)> {
            self.1.drain(..).map(|id| (id, Ok((self.0)().to_words()))).collect()
        }
    }

    /// What a cloud of `files` tells its host over two frames of a view of Paris, its tasks answered by `answer`
    fn told(files: FilesSource, answer: fn() -> Loaded) -> Rc<Told> {
        let gpu = Numbers::default();
        let host = Rc::new(Told::default());
        let mut tasks = HostedTasks::default();

        tasks.set_host(Box::new(Answers(answer, Vec::new())));

        let resolve = Rc::new(|_: Option<&str>, _: Option<u32>| Err("no CRS".to_owned()));
        let crs = (resolve as _, PointCloudCrs::default());
        let tasks = Rc::new(RefCell::new(tasks));
        let mut layer = PointCloudLayer::new(&gpu, None, crs, tasks, host.clone()).unwrap();
        let mut camera = Camera::new(2.35, 48.85, 15.0);

        (camera.width, camera.height) = (800.0, 600.0);
        layer.set_files(files, 14);

        let view = camera.view();

        for now in [0.0, 16.0] {
            host.now.set(now);
            update_alone(&mut layer, &crate::Frame::of_view(&gpu, &view, now));
        }

        host
    }

    fn vpc() -> FilesSource {
        FilesSource::Vpc("https://h.org/paris.vpc".to_owned())
    }

    #[test]
    fn a_vpc_that_cannot_be_read_is_told_with_its_url() {
        let host = told(vpc(), || Loaded::Children(b"no JSON".to_vec()));
        let failed = host.failed.borrow();

        assert_eq!(failed.len(), 1, "{failed:?}");
        assert_eq!(failed[0].1, "https://h.org/paris.vpc");
    }

    #[test]
    fn a_url_the_page_refuses_is_not_told_again() {
        assert_eq!(*told(vpc(), || Loaded::Refused).failed.borrow(), []);
        assert_eq!(told(vpc(), || Loaded::Missing).failed.borrow().len(), 1);
    }

    #[test]
    fn the_files_the_application_s_function_gives_count_as_arrived() {
        let host = told(
            FilesSource::Own(Rc::new(|_, given| {
                given(Ok(Vec::new()));

                None
            })),
            || Loaded::Missing,
        );

        assert!(host.arrived.get() > 0);
    }
}
