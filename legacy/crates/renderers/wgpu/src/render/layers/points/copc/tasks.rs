//! The streaming's requests as tasks (`isard_layers::lidar::task`, on the application's threads or the page's
//! decoding workers through the `Tasks` port): a cell's or a VPC's files, a head, a hierarchy page, a node's points
//! with the grid that places them (made here from the file's CRS); a cell's files the page's or the application's own
//! asked of its function. What they gave is taken in at the frame's first step (`receive`), the nodes' vertices
//! uploaded at its upload step within the frame's budget (`upload_next`, `UPLOAD_MS`).

use super::hierarchy::{Cloud, Format, fail};
use super::{Anchor, NodePoints, PointCloudLayer, Request, Stop};
use crate::engine::Engine;
use crate::render::layers::tiles3d::next_request;
use isard_engine::loading::Resident as _;
use isard_graphic_engine::renderer::meshes::UploadedPoints;
use isard_graphic_engine::renderer::meshes::vertices::points::STRIDE;
use isard_layers::lidar::copc::{Key, MAX_PAGE, Page};
use isard_layers::lidar::files::PointCloudFile;
use isard_layers::lidar::frame::node_grid;
use isard_layers::lidar::source::{Content, Files};
use isard_layers::lidar::style::intensity_range;
use isard_layers::lidar::task::{Loaded, NodePoints as Stored, NodeTask, PointCloudTask, Vertices};
use isard_rhi::memory::{BufferUse, Gpu};

impl PointCloudLayer {
    /// Starts the request of node `node` (`key` in the tree) as its content says (`urgent`: one of the view's first,
    /// asked before the others); one that cannot start leaves the node without content for good
    pub(super) fn request(&mut self, node: u32, key: u64, urgent: bool) {
        let Some(source) = &self.source else {
            return;
        };
        let id = next_request();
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
                fail(self.source.as_ref().map_or("", |s| s.url(0)), &e);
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
                let (grid, anchor, up, base) = node_grid(cube, &units, |xy| cloud.crs.inverse(xy))?;
                let (url, range, points) = node_points(cloud, &node, (offset, size, count));
                let task = NodeTask {
                    url,
                    range,
                    points,
                    grid,
                    urgent,
                };

                return Ok((PointCloudTask::Node(task), Some((anchor, up, base))));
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

    /// Asks the page's (the application's) function for its files over a cell's box (`bbox`: west, south, east,
    /// north), what it gives put in the inbox
    fn ask_own_files(&self, (node, id): (u32, u32), bbox: [f64; 4]) -> Result<Request, String> {
        let own = self.own.as_ref().ok_or("no function giving the files")?;
        let (inbox, redraw) = (self.inbox.clone(), self.redraw.clone());
        #[cfg(target_arch = "wasm32")]
        let (controller, found) = super::files::own(own, bbox);
        #[cfg(not(target_arch = "wasm32"))]
        let found = own(bbox);

        crate::host::spawn(async move {
            let files = found.await;

            inbox.borrow_mut().push((node, id, files));
            redraw();
        });

        Ok(Request {
            id,
            #[cfg(target_arch = "wasm32")]
            stop: controller.map_or(Stop::Never, Stop::Signal),
            #[cfg(not(target_arch = "wasm32"))]
            stop: Stop::Never,
            anchor: None,
        })
    }

    /// Stops a request the streaming no longer wants: its task (not run if not yet, its result dropped), the page's
    /// files of a cell by their signal
    pub(super) fn stop(&self, request: &Request) {
        match &request.stop {
            Stop::Never => {}
            Stop::Task => self.tasks.borrow_mut().cancel(request.id),
            #[cfg(target_arch = "wasm32")]
            Stop::Signal(controller) => controller.abort(),
        }
    }

    /// Takes in what the current requests gave (the files of a cell read into its children, heads, pages, nodes'
    /// vertices queued for their upload); the answer to a request stopped, then asked again, does not count
    pub(in crate::render::layers::points) fn receive(&mut self) {
        let now = crate::host::now();
        let own: Vec<_> = self.inbox.borrow_mut().drain(..).collect();

        for (node, id, files) in own {
            if self.requests.get(&node).is_some_and(|request| request.id == id) {
                self.requests.remove(&node);
                self.receive_files(node, files, now);
            }
        }

        let finished: Vec<_> = {
            let mut tasks = self.tasks.borrow_mut();

            self.requests
                .iter()
                .filter(|(_, request)| matches!(request.stop, Stop::Task))
                .filter_map(|(&node, request)| Some((node, Loaded::from_output(tasks.take(request.id)?))))
                .collect()
        };

        for (node, loaded) in finished {
            let Some(request) = self.requests.remove(&node) else {
                continue;
            };

            match loaded {
                Ok(Loaded::Children(bytes)) => self.receive_children(node, &bytes, now),
                Ok(Loaded::Files(files)) => self.receive_files(node, Ok(files), now),
                Ok(Loaded::Vertices(vertices)) => {
                    if let Some(anchor) = request.anchor {
                        self.queue.push_back((node, vertices, anchor));
                    }
                }
                Ok(Loaded::Missing) => {
                    fail(self.url_of(node), "nothing there");
                    self.streaming.missing(node);
                }
                Ok(Loaded::Refused) => self.streaming.missing(node),
                Ok(Loaded::Throttled) => self.streaming.throttled(node, now),
                Err(e) => {
                    fail(self.url_of(node), &format!("{e}; retried"));
                    self.streaming.failed(node, now);
                }
            }
        }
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
                let files = isard_layers::lidar::files::vpc::files(bytes, base);

                self.receive_files(node, files, now);
            }
            _ => {}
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
                crate::host::warn(&format!("isard: a point cloud's files: {e}"));
                self.streaming.failed(node, now);
            }
        }
    }

    /// Uploads the first node come from its task, where its request anchored it (one no longer waited for, stopped
    /// meanwhile, dropped); whether others still wait
    pub(in crate::render::layers::points) fn upload_next(&mut self, gpu: &dyn Gpu, frame: u64) -> bool {
        if let Some((node, vertices, anchor)) = self.queue.pop_front()
            && self.streaming.awaits(node)
        {
            self.upload_node(gpu, frame, node, (&vertices, anchor));
        }

        !self.queue.is_empty()
    }

    /// Puts a node's vertices on the GPU, where its request anchored it: the content of its node. A node without
    /// points is asked again after a pause
    fn upload_node(
        &mut self,
        gpu: &dyn Gpu,
        frame: u64,
        node: u32,
        (vertices, (anchor, up, base)): (&Vertices, Anchor),
    ) {
        let vertices = vertices.bytes();

        if self.auto_intensity.is_none() {
            self.auto_intensity = intensity_range(vertices);
        }

        let count = (vertices.len() / STRIDE) as u32;

        if count == 0 {
            crate::host::warn("Point cloud upload: a node without points");
            self.streaming.failed(node, crate::host::now());

            return;
        }

        // Instances, which a point picked is copied out of (`pointCloudPoint`)
        let buffer = gpu.buffer(BufferUse::Instances, vertices);
        let points = NodePoints {
            points: UploadedPoints { buffer, count },
            anchor,
            up,
            base,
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

    Ok(match (cloud.node_url(&key, true), &cloud.format) {
        (Some(url), _) => PointCloudTask::Page { url, range: None },
        (None, Format::Potree { base, .. }) => PointCloudTask::Page {
            url: format!("{base}hierarchy.bin"),
            range: Some(page.offset..page.offset + page.size),
        },
        (None, _) => PointCloudTask::Page {
            url: cloud.url.clone(),
            range: Some(page.offset..page.offset + page.size),
        },
    })
}

/// Where a node's points are and how they are stored: a COPC chunk by its range and LAZ VLR, a Potree 2.0 node by its
/// range, a Potree 1.x binary node's whole file positioned from its corner; an EPT or Potree 1.x node's whole LAS or
/// LAZ file
fn node_points(
    cloud: &Cloud,
    key: &Key,
    (offset, size, count): (u64, u32, u32),
) -> (String, Option<std::ops::Range<u64>>, Stored) {
    let range = Some(offset..offset + u64::from(size).max(1));
    let file = || cloud.node_url(key, false).unwrap_or_default();

    match &cloud.format {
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
            nodes: isard_layers::lidar::potree1::Nodes::Binary(layout),
            ..
        } => (
            file(),
            None,
            Stored::Potree {
                layout: isard_layers::lidar::potree1::node_layout(layout, &cloud.info, key),
                count,
            },
        ),
        Format::Ept { .. } | Format::Potree1 { .. } => (file(), None, Stored::LasFile),
    }
}

/// The point clouds' side of the frame (`isard_graphic_engine::renderer::frame`): what their tasks gave taken in at its
/// first step, their nodes uploaded at its upload step
impl Engine {
    /// What the point clouds' tasks gave, taken in by their layers
    pub(crate) fn receive_point_clouds(&mut self) {
        for (_, slot) in self.map.layers.iter_mut() {
            if let isard_engine::map::Slot::Layer(layer) = slot {
                let layer: &mut dyn std::any::Any = layer.as_mut();

                if let Some(cloud) = layer.downcast_mut::<PointCloudLayer>() {
                    cloud.receive();
                }
            }
        }
    }

    /// Uploads the first point cloud node come from its task; whether others still wait
    pub(crate) fn upload_next_point_node(&mut self) -> bool {
        let shared = self.shared.clone();
        let (gpu, frame) = (&shared.memory, self.map.frame);
        let mut uploaded = false;

        for (_, slot) in self.map.layers.iter_mut() {
            if let isard_engine::map::Slot::Layer(layer) = slot {
                let layer: &mut dyn std::any::Any = layer.as_mut();

                if let Some(cloud) = layer.downcast_mut::<PointCloudLayer>() {
                    if !uploaded && !cloud.queue.is_empty() {
                        cloud.upload_next(gpu, frame);
                        uploaded = true;
                    }
                    if uploaded && !cloud.queue.is_empty() {
                        return true;
                    }
                }
            }
        }

        false
    }
}
