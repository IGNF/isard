//! The requests of the streaming: a cell's or a VPC's files, a head, a hierarchy page, a node's points by what the
//! node's content is (`isard_layers::lidar::source::Content`). A node's chunk is sent to the decoding workers with the
//! grid that positions its points (made here from the page's CRS), stopped when the streaming no longer wants it.
//! Natively the same: each fetched through the application's network as a worker fetches it, then decoded by a
//! decoding thread (`host::native::off_thread`) as a worker decodes it

use super::hierarchy::{Cloud, Format, HEAD_BYTES, fail};
use super::{Arrival, PointCloudLayer, Request, Stop};
#[cfg(target_arch = "wasm32")]
use crate::js::get as js_get;
use crate::render::layers::tiles3d::next_request;
use isard_layers::lidar::copc::Key;
use isard_layers::lidar::frame::node_grid;
use isard_layers::lidar::source::{Content, Files};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsCast;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_futures::JsFuture;

/// A node's points to fetch: its file, its key in the file's octree, where its chunk is (offset, bytes, points)
type PointsAt = (usize, Key, (u64, u32, u32));

impl PointCloudLayer {
    /// Runs `task` for request `id` of node `node`: what it gives put in the inbox, a frame asked for
    pub(super) fn spawn(&self, (node, id): (u32, u32), task: impl Future<Output = Arrival> + 'static) {
        let (inbox, redraw) = (self.inbox.clone(), self.redraw.clone());

        crate::host::spawn(async move {
            let arrival = task.await;

            inbox.borrow_mut().push((node, id, arrival));
            redraw();
        });
    }

    /// Stops a request the streaming no longer wants: a node's points in the decoding workers (a pool that cannot stop
    /// it said), the page's files of a cell by their signal
    #[cfg(target_arch = "wasm32")]
    pub(super) fn stop(&self, request: &Request) {
        match &request.stop {
            Stop::Never => {}
            Stop::Worker => {
                if let Some(loader) = &self.loader
                    && let Ok(abort) = js_get(loader, "abort").dyn_into::<js_sys::Function>()
                    && let Err(e) = abort.call1(loader, &request.id.into())
                {
                    crate::host::warn(&format!("isard: a point cloud node's request not stopped: {e:?}"));
                }
            }
            Stop::Signal(controller) => controller.abort(),
        }
    }

    /// Stops a request the streaming no longer wants: its download, its decoding not started
    #[cfg(not(target_arch = "wasm32"))]
    #[expect(clippy::unused_self, reason = "the same call as the browser's")]
    pub(super) fn stop(&self, request: &Request) {
        use crate::host::Aborts as _;

        match &request.stop {
            Stop::Never => {}
            Stop::Abort(abort) => abort.abort(),
        }
    }

    /// Starts the request of node `node` (`key` in the tree) as its content says (`urgent`: one of the view's first,
    /// asked with a high priority); one that cannot start leaves the node without content for good
    pub(super) fn request(&mut self, node: u32, key: u64, urgent: bool) {
        let Some(source) = &self.source else {
            return;
        };
        let id = next_request();
        let at = (node, id);
        let started = match source.content(key) {
            Some(Content::Cell { tile, bbox }) => self.fetch_cell(at, (tile, bbox), source.files_from()),
            Some(Content::Vpc(url)) => {
                let url = url.to_owned();

                self.spawn(at, async move { Arrival::Files(super::files::vpc(url).await) });

                Ok(Request { id, stop: Stop::Never })
            }
            Some(Content::Head { url, .. }) => Ok(self.fetch_head(at, url, HEAD_BYTES)),
            Some(Content::Page { file, key, page }) => self
                .clouds
                .get(file)
                .and_then(Option::as_ref)
                .and_then(|cloud| self.fetch_page(at, cloud, (key, page)))
                .ok_or_else(|| "a hierarchy page too large".to_owned()),
            Some(Content::Points {
                file,
                key: node_key,
                offset,
                size,
                count,
            }) => self.fetch_points(at, key, (file, node_key, (offset, size, count)), urgent),
            // Never asked: the streaming asks only for the nodes with a content
            None => return,
        };

        match started {
            Ok(request) => {
                self.requests.insert(node, request);
            }
            Err(e) => {
                fail(self.source.as_ref().map_or("", |s| s.url(0)), &e);
                self.streaming.missing(node);
            }
        }
    }

    /// Starts reading a cell's files (`tile` and its box): `LiDAR HD`'s index tile, or the page's own
    fn fetch_cell(
        &self,
        at: (u32, u32),
        (tile, bbox): ((u32, u32, u32), [f64; 4]),
        files: &Files,
    ) -> Result<Request, String> {
        let id = at.1;

        if matches!(files, Files::Asked { .. }) {
            let own = self.own.as_ref().ok_or("no function giving the files")?;

            #[cfg(target_arch = "wasm32")]
            {
                let (controller, found) = super::files::own(own, bbox);

                self.spawn(at, async move { Arrival::Files(found.await) });

                return Ok(Request {
                    id,
                    stop: controller.map_or(Stop::Never, Stop::Signal),
                });
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                let found = own(bbox);

                self.spawn(at, async move { Arrival::Files(found.await) });

                return Ok(Request { id, stop: Stop::Never });
            }
        }

        #[cfg(target_arch = "wasm32")]
        {
            let loader = self
                .loader
                .as_ref()
                .ok_or("LiDAR HD's tiles are read by the decoding workers")?;
            let found = super::files::lidar_hd_tile(loader, tile)?;

            self.spawn(at, async move { Arrival::Files(found.await) });

            Ok(Request { id, stop: Stop::Never })
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let abort = <crate::host::Abort as crate::host::Aborts>::start().ok_or("no network")?;

            self.spawn(at, {
                let abort = abort.clone();

                async move { Arrival::Files(super::files::lidar_hd_tile(tile, abort).await) }
            });

            Ok(Request {
                id,
                stop: Stop::Abort(abort),
            })
        }
    }

    /// The grid positioning the points of node `key` (in the tree) of `cloud`, its anchor, the vertical there and the
    /// anchor's altitude
    fn grid(
        &self,
        cloud: &Cloud,
        key: u64,
    ) -> Result<(isard_layers::lidar::frame::PositionGrid, super::Anchor), String> {
        let (cube, units) = self
            .source
            .as_ref()
            .and_then(|source| source.cube(key))
            .ok_or("a node of no octree")?;
        let (grid, anchor, up, base) = node_grid(cube, &units, |xy| cloud.crs.inverse(xy))?;

        Ok((grid, (anchor, up, base)))
    }

    /// Asks the workers for a node's points: its chunk, how to decompress it, and the grid that positions them
    #[cfg(target_arch = "wasm32")]
    fn fetch_points(
        &self,
        at: (u32, u32),
        key: u64,
        (file, node, chunk): PointsAt,
        urgent: bool,
    ) -> Result<Request, String> {
        let loader = self.loader.as_ref().ok_or("no decoding workers")?;
        let cloud = self
            .clouds
            .get(file)
            .and_then(Option::as_ref)
            .ok_or("a file not open")?;
        let (grid, anchor) = self.grid(cloud, key)?;
        let id = at.1;
        let priority = JsValue::from_str(if urgent { "high" } else { "low" });
        let grid = js_sys::Float64Array::from(&grid.numbers()[..]).into();
        let (url, load) = node_load(cloud, &node, chunk);
        let (method, values) = load_call(&url, &load, id, grid, priority);
        let load: js_sys::Function = js_get(loader, method)
            .dyn_into()
            .map_err(|_| "the decoding workers do not decode point clouds")?;
        let args = js_sys::Array::new();

        for value in values {
            args.push(&value);
        }

        let promise: js_sys::Promise = load
            .apply(loader, &args)
            .map_err(|e| format!("{e:?}"))?
            .dyn_into()
            .map_err(|_| "loadPoints gave no promise")?;

        self.spawn(at, async move {
            Arrival::Points(JsFuture::from(promise).await.map_err(|e| format!("{e:?}")), anchor)
        });

        Ok(Request { id, stop: Stop::Worker })
    }

    /// A node's points fetched through the application's network, then decoded by a decoding thread, as the workers
    /// do in a browser: its chunk, how to decompress it, and the grid that positions them
    #[cfg(not(target_arch = "wasm32"))]
    fn fetch_points(
        &self,
        at: (u32, u32),
        key: u64,
        (file, node, chunk): PointsAt,
        _urgent: bool,
    ) -> Result<Request, String> {
        let abort = <crate::host::Abort as crate::host::Aborts>::start().ok_or("no network")?;
        let cloud = self
            .clouds
            .get(file)
            .and_then(Option::as_ref)
            .ok_or("a file not open")?;
        let (grid, anchor) = self.grid(cloud, key)?;
        let (url, load) = node_load(cloud, &node, chunk);

        self.spawn(at, {
            let abort = abort.clone();

            async move { Arrival::Points(load_here(&url, load, grid, &abort).await, anchor) }
        });

        Ok(Request {
            id: at.1,
            stop: Stop::Abort(abort),
        })
    }
}

/// What a node's points are fetched from and how they are decoded, on every platform: the decoding workers' call in
/// a browser (`load_call`), the decoding threads' natively (`load_here`)
enum NodeLoad {
    /// A COPC chunk by its range, decompressed as the LAZ VLR says (`loadPoints`)
    Copc {
        range: (u64, u64),
        laz: Vec<u8>,
        layout: isard_layers::lidar::points::Layout,
        count: u32,
    },
    /// A Potree node by its range of `octree.bin` (2.0), or its whole file (1.x, a length of 0: `loadPotree`)
    Potree {
        range: (u64, u64),
        layout: isard_layers::lidar::potree::Layout,
        count: u32,
    },
    /// An EPT or Potree 1.x node's whole LAS or LAZ file (`loadPointsFile`)
    File,
}

/// The URL a node's points are fetched from and how they are decoded: a COPC chunk by its range and LAZ VLR, a Potree
/// 2.0 node by its range, a Potree 1.x binary node's whole file positioned from its corner; an EPT or Potree 1.x node's
/// whole LAS or LAZ file
fn node_load(cloud: &Cloud, key: &Key, (offset, size, count): (u64, u32, u32)) -> (String, NodeLoad) {
    let range = (offset, u64::from(size));

    match &cloud.format {
        Format::Copc { laz } => (
            cloud.url.clone(),
            NodeLoad::Copc {
                range,
                laz: laz.clone(),
                layout: cloud.layout,
                count,
            },
        ),
        Format::Potree { base, layout } => (
            format!("{base}octree.bin"),
            NodeLoad::Potree {
                range,
                layout: layout.clone(),
                count,
            },
        ),
        Format::Potree1 {
            nodes: isard_layers::lidar::potree1::Nodes::Binary(layout),
            ..
        } => (
            cloud.node_url(key, false).unwrap_or_default(),
            NodeLoad::Potree {
                range: (0, 0),
                layout: isard_layers::lidar::potree1::node_layout(layout, &cloud.info, key),
                count,
            },
        ),
        Format::Ept { .. } | Format::Potree1 { .. } => (cloud.node_url(key, false).unwrap_or_default(), NodeLoad::File),
    }
}

/// A node's vertices: its bytes fetched (a range asked again after a 429, as the workers do), then decoded by a
/// decoding thread
#[cfg(not(target_arch = "wasm32"))]
async fn load_here(
    url: &str,
    load: NodeLoad,
    grid: isard_layers::lidar::frame::PositionGrid,
    abort: &crate::host::Abort,
) -> Result<Vec<u8>, String> {
    use crate::host::native::{BUSY_ATTEMPTS, fetch_bytes, fetch_range, off_thread};

    let ranged = |(start, length): (u64, u64)| fetch_range(url, start, length, (abort, BUSY_ATTEMPTS));
    let decoded = match load {
        NodeLoad::Copc {
            range,
            laz,
            layout,
            count,
        } => {
            let chunk = ranged(range).await?;

            off_thread(move || isard_layers::lidar::points::copc_vertices(&chunk, &laz, &layout, &grid, count)).await
        }
        NodeLoad::Potree { range, layout, count } => {
            let bytes = if range.1 > 0 {
                ranged(range).await?
            } else {
                fetch_bytes(url, false, abort).await?
            };

            off_thread(move || isard_layers::lidar::points::potree_vertices(&bytes, &layout, &grid, count)).await
        }
        NodeLoad::File => {
            let file = fetch_bytes(url, false, abort).await?;

            off_thread(move || isard_layers::lidar::points::laz_file_vertices(&file, &grid)).await
        }
    };

    decoded.ok_or_else(|| "no decoding thread".to_owned())?
}

/// The decoding workers' method for a node's points (`node_load`) and its arguments
#[cfg(target_arch = "wasm32")]
fn load_call(url: &str, load: &NodeLoad, id: u32, grid: JsValue, priority: JsValue) -> (&'static str, Vec<JsValue>) {
    let start = |id: u32, (offset, size): (u64, u64)| {
        vec![
            JsValue::from(id),
            JsValue::from_str(url),
            JsValue::from(offset as f64),
            JsValue::from(size as f64),
        ]
    };

    match load {
        NodeLoad::Copc {
            range,
            laz,
            layout,
            count,
        } => {
            let mut values = start(id, *range);

            values.extend([
                js_sys::Uint8Array::from(&laz[..]).into(),
                js_sys::Float64Array::from(&layout.numbers()[..]).into(),
                grid,
                JsValue::from(*count),
                priority,
            ]);

            ("loadPoints", values)
        }
        NodeLoad::Potree { range, layout, count } => {
            let mut values = start(id, *range);

            values.extend([
                js_sys::Float64Array::from(&layout.numbers()[..]).into(),
                grid,
                JsValue::from(*count),
                priority,
            ]);

            ("loadPotree", values)
        }
        NodeLoad::File => (
            "loadPointsFile",
            vec![JsValue::from(id), JsValue::from_str(url), grid, priority],
        ),
    }
}
