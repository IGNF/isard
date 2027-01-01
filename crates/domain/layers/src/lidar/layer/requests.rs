//! The streaming's requests as tasks (`lidar::task`, on the application's threads or the page's decoding workers
//! through the `Tasks` port): a cell's or a VPC's files, a head, a hierarchy page, a node's points with the grid that
//! places them (made here from the file's CRS); a cell's files the application's own asked of its function. What they
//! gave is taken in at the frame's first step (`receive`), the nodes' vertices uploaded at its upload step within the
//! frame's budget (`upload_next`).

use super::heads::{Cloud, Format};
use super::{DrawnNode, PointCloudLayer, Request, Stop};
use crate::lidar::copc::{Key, MAX_PAGE, Page};
use crate::lidar::files::PointCloudFile;
use crate::lidar::frame::node_grid;
use crate::lidar::pick::Anchor;
use crate::lidar::source::{Content, Files};
use crate::lidar::style::intensity_range;
use crate::lidar::task::{Loaded, NodePoints as Stored, NodeTask, PointCloudTask, Vertices};
use isard_graphic_engine::renderer::meshes::UploadedPoints;
use isard_graphic_engine::renderer::meshes::vertices::points::STRIDE;
use isard_rhi::memory::{BufferUse, Gpu};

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lidar::layer::{FilesSource, PointCloudCrs};
    use isard_map::camera::Camera;
    use isard_map::map::host::LayerHost;
    use isard_map::map::update::update_alone;
    use isard_rhi::memory::Numbers;
    use isard_system::{HostedTasks, Output, Task, Tasks};
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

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
