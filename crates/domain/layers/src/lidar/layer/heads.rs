//! The heads and the hierarchy pages of the files, as their tasks gave them (`requests`): parsed by `lidar`'s formats
//! (COPC, EPT, Potree), the CRS asked of the application (`Resolve`), read into the tree's source
//! (`PointCloudSource::read_head`, `read_page`)

use super::{Inverse, PointCloudCrs, PointCloudLayer, Resolve};
use crate::lidar::copc::{Copc, Entry, Head, Info, Key, parse_page};
use crate::lidar::files::{folder, is_ept, is_potree, is_potree1};
use crate::lidar::frame::Units;
use crate::lidar::points::Layout;
use crate::lidar::source::Content;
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

impl PointCloudLayer {
    /// An error of a file, in the application's console
    pub(super) fn fail(&self, url: &str, error: &str) {
        self.host.error(&format!("Point cloud {url}: {error}"));
    }

    /// A head arrived for node `node` (`key` in the tree): read into the tree (the file open), or given up (not a
    /// cloud, a CRS the application does not know: never asked again)
    pub(super) fn receive_head(&mut self, (node, key): (u32, u64), bytes: &[u8]) {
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
    pub(super) fn receive_page(&mut self, (node, key): (u32, u64), bytes: &[u8]) {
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
}
