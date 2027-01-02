//! What the streaming asks for, from its request to the GPU, read in this order:
//!
//! 1. `request`: a tile's or a tileset's content asked as a task (`task`: natively on the application's threads, in a
//!    browser on the page's decoding workers, which prepare the images too);
//! 2. `receive`: what the tasks gave taken in, a tile's images decoded natively by the application's decoder; a tileset
//!    is read into its tiles' children, a tile's mesh queued;
//! 3. `upload_queued`, the frame's upload step: the meshes queued put on the GPU within the frame's budget, each then the
//!    content of its node (`install`), raised by the geoid where its heights are altitudes.

use super::tile::{TileContent, tile_content};
use super::{Arrival, SPLAT_BUDGET, Tiles3dLayer};
use crate::city::tiles3d::content::Mesh;
use crate::city::tiles3d::source::ROOT;
use crate::city::tiles3d::task::{Loaded, Tiles3dTask};
use crate::city::tiles3d::tileset::Content;
use isard_graphic_engine::renderer::images::{MeshImages, upload_images};
use isard_graphic_engine::streaming::budgets::Resident as _;
use isard_map::map::update::FrameLoading;
use isard_rhi::memory::Gpu;

impl Tiles3dLayer {
    /// Takes in what arrived: tilesets read into their tiles' children, tiles' contents queued for their upload
    pub(super) fn receive(&mut self) {
        let now = self.app.host.now();

        self.take_finished_tasks();

        let arrivals: Vec<_> = self.inbox.borrow_mut().drain(..).collect();

        for (node, id, arrival) in arrivals {
            self.receive_tile(node, id, arrival, now);
        }
    }

    /// A tile's content arrived for request `id`: a tileset read into the tile's children, a mesh queued for its
    /// upload, a failure asked again after a pause (`now`, ms)
    fn receive_tile(&mut self, node: u32, id: u32, arrival: Arrival, now: f64) {
        // Only the answer to the current request of a tile counts (not one that was aborted, then asked again)
        if self.requests.get(&node).is_none_or(|&request| request != id) {
            return;
        }
        self.requests.remove(&node);

        let key = self.streaming.tree().key(node);

        if matches!(arrival, Arrival::Tileset(..) | Arrival::Mesh(..)) {
            self.app.host.arrived();
        }

        match arrival {
            Arrival::Tileset(json, url) => self.read_tileset(node, key, &json, &url),
            Arrival::Mesh(mesh, images) => self.queue.push_back((node, key, mesh, images)),
            Arrival::Failed => self.streaming.failed(node, now),
        }
    }

    /// Tells the host what of its tileset or of its tiles failed, at each failure: the host tells a few of them
    /// (`LayerFailures`)
    fn tell_failure(&self, why: &str) {
        self.app
            .host
            .failed(&format!("3D Tiles {}: {why}", self.url), &self.url);
    }

    /// Reads the tileset (or implicit subtree) of tile `key` (node `node`), downloaded from `url`, into its children;
    /// one that cannot be read, which is told, leaves the tile without children, or with
    /// those it has already, without a content then
    fn read_tileset(&mut self, node: u32, key: u64, json: &[u8], url: &str) {
        let children = self.source.read(key, json, url).unwrap_or_else(|e| {
            self.tell_failure(&e);

            Vec::new()
        });

        // The tree would ignore other children for a tile that has some, and ask for its content again without end
        if children.is_empty() && !self.streaming.tree().children(node).is_empty() {
            self.streaming.missing(node);

            return;
        }

        self.streaming.children_loaded(node, &self.source, &children);
    }

    /// Uploads the queued meshes in arrival order for the frame's budget at most (at least one), their images with them;
    /// those of tiles no longer loading are let go
    pub(super) fn upload_queued(&mut self, gpu: &dyn Gpu, loading: &FrameLoading<'_>) {
        let mut uploaded = 0;

        while uploaded == 0 || self.app.host.now() < loading.uploads_until {
            let Some((node, key, mesh, images)) = self.queue.pop_front() else {
                break;
            };

            uploaded += 1;
            // Cancelled meanwhile, its node maybe another tile's since
            if !self.streaming.awaits(node) || self.streaming.tree().key(node) != key {
                continue;
            }

            let host = &self.app.host;
            let images = upload_images(gpu, images, self.compress_textures, |e| {
                host.warn(&format!("3D Tiles: a texture not read: {e}"));
            });

            let content = tile_content(gpu, &mesh, images, loading.number, |e| {
                host.warn(&format!("3D Tiles {}: splats not drawn: {e}", self.url));
            });

            self.install(node, content);
        }
    }

    /// A tile's mesh uploaded (raised by the geoid if the layer's heights are altitudes) becomes the content of its
    /// node, its splats counted against the layer's budget of them
    fn install(&mut self, node: u32, mut gpu: TileContent) {
        if self.geoid {
            // Altitudes, not heights above the ellipsoid: the tile raised by the geoid under its anchor
            let geodetic = isard_geodesy::body::from_ecef(gpu.tile.mesh.anchor);
            let (lon, lat) = (geodetic.x, geodetic.y);

            gpu.tile.mesh.anchor =
                isard_geodesy::body::to_ecef(lon, lat, geodetic.z + isard_geodesy::geoid::height(lon, lat));
        }

        let splats = gpu.splats();

        if splats > 0 {
            self.streaming.weigh(node, splats);
            self.streaming.policy.max_weight = SPLAT_BUDGET;
        }

        let bytes = gpu.bytes();

        // No longer waited for: freed with the frame's
        if let Err(gpu) = self.streaming.loaded(node, gpu, bytes) {
            self.released.push(gpu);
        }
    }

    /// Stops a tile's download: its task cancelled (in a browser the images a worker prepared for it let go)
    pub(super) fn abort(&mut self, id: u32) {
        self.app.tasks.borrow_mut().cancel(id);
        self.prepared.remove(&id);
    }

    /// Starts the task of tile `key`'s content for node `node` (`isard_graphic_engine::streaming::Load`), a tileset or
    /// a tile: the task tells by its bytes; `urgent`: with a high fetch priority (else low). A map without a host for
    /// them (natively threads, in a browser the page's decoding workers) leaves it unloaded, said once for the root
    pub(super) fn request(&mut self, node: u32, key: u64, urgent: bool) {
        // Implicit tiling: the levels of a subtree already in memory are read without a download
        if self.source.expandable(key) {
            self.read_tileset(node, key, &[], "");
            self.app.host.redraw();

            return;
        }

        let url = match self.source.content(key) {
            Some(Content::Mesh(url) | Content::Tileset(url)) => url.clone(),
            // Never asked: the streaming asks only for the tiles with a content
            Some(Content::Unsupported) | None => return,
        };
        let (transform, y_up) = self.source.placement(key);
        let id = isard_system::next_task_id();
        let task = Tiles3dTask {
            url,
            transform,
            y_up,
            urgent,
            // After a failure, past the HTTP cache (it may hold the error)
            reload: self.streaming.failed_before(node),
            compress: self.compress_textures,
        };

        match self.app.tasks.borrow_mut().start(task.task(id)) {
            Ok(()) => {
                self.requests.insert(node, id);
            }
            Err(e) => {
                if key == ROOT {
                    self.tell_failure(&e);
                }
                self.streaming.missing(node);
            }
        }
    }

    /// The tasks of its requests that finished, made arrivals: natively a tile's images decoded first by the
    /// application's decoder (as it answers later), in a browser those the worker prepared taken with it; in the order
    /// they were asked, the most wanted first (their numbers grow: `isard_system::next_task_id`)
    fn take_finished_tasks(&mut self) {
        let mut tasks = self.app.tasks.borrow_mut();
        let mut finished: Vec<_> = self
            .requests
            .iter()
            .filter_map(|(&node, &id)| Some((node, id, Loaded::from_output(tasks.take(id)?))))
            .collect();

        drop(tasks);
        finished.sort_unstable_by_key(|&(_, id, _)| id);
        for (node, id, loaded) in finished {
            let key = self.streaming.tree().key(node);
            let arrival = match loaded {
                Ok(Loaded::Children(document)) => {
                    let url = match self.source.content(key) {
                        Some(Content::Mesh(url) | Content::Tileset(url)) => url.clone(),
                        Some(Content::Unsupported) | None => String::new(),
                    };

                    Arrival::Tileset(document, url)
                }
                Ok(Loaded::Tile(mesh)) => {
                    self.tile_arrived(node, id, *mesh);
                    continue;
                }
                // A tile may have nothing at its URL; without its root tileset the layer shows nothing: said and retried
                Ok(Loaded::Missing) if key == ROOT => {
                    self.tell_failure("the tileset could not be loaded; retried");

                    Arrival::Failed
                }
                // The page's rules told the refusal as they made it
                Ok(Loaded::Missing | Loaded::Refused) => {
                    self.requests.remove(&node);
                    self.streaming.missing(node);
                    continue;
                }
                Err(e) => {
                    self.tell_failure(&format!("{e}; retried"));

                    Arrival::Failed
                }
            };

            self.inbox.borrow_mut().push((node, id, arrival));
        }
    }

    /// A tile put in the inbox with its images (one per `Mesh::images`, none where one could not be read): those a worker
    /// prepared for it, else decoded by the application's decoder, which may answer later
    fn tile_arrived(&mut self, node: u32, id: u32, mut mesh: Mesh) {
        let encoded = std::mem::take(&mut mesh.images);
        let mesh = Box::new(mesh);

        match &self.app.decode_images {
            Some(decode) if !encoded.is_empty() => {
                let (inbox, host) = (self.inbox.clone(), self.app.host.clone());

                decode(
                    encoded,
                    Box::new(move |images| {
                        inbox.borrow_mut().push((node, id, Arrival::Mesh(mesh, images)));
                        host.redraw();
                    }),
                );
            }
            _ => {
                let images = self.prepared.remove(&id).unwrap_or_default();

                self.inbox.borrow_mut().push((node, id, Arrival::Mesh(mesh, images)));
            }
        }
    }

    /// The images a worker prepared for task `id` (`taskArrived`), kept until the tile itself is taken
    ///
    /// # Errors
    ///
    /// The layer does not wait for task `id`: the images given back
    pub fn images_prepared(&mut self, id: u32, images: MeshImages) -> Result<(), MeshImages> {
        if !self.requests.values().any(|&request| request == id) {
            return Err(images);
        }
        self.prepared.insert(id, images);

        Ok(())
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::city::tiles3d::layer::{Tiles3dHost, Tiles3dOptions};
    use isard_map::camera::Camera;
    use isard_map::map::host::LayerHost;
    use isard_map::map::update::update_alone;
    use isard_rhi::memory::Numbers;
    use isard_system::{HostedTasks, Output, Task, Tasks};
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    /// A server whose tasks end at once: the answer of each, given its URL
    struct Answering {
        answer: fn(&str) -> Output,
        finished: Vec<(u32, Output)>,
    }

    impl Tasks for Answering {
        fn broadcast(&mut self, _: u32, _: &[u8]) {}
        fn start(&mut self, task: Task) {
            let url = Tiles3dTask::from_bytes(&task.input).expect("a tile's task").url;

            self.finished.push((task.id, (self.answer)(&url)));
        }
        fn cancel(&mut self, _: u32) {}
        fn forget(&mut self, _: u32) {}
        fn finished(&mut self) -> Vec<(u32, Output)> {
            std::mem::take(&mut self.finished)
        }
    }

    /// What the console of an application is told of a tileset over two minutes of frames, its server giving `answer`
    /// at each URL
    fn errors_of(answer: fn(&str) -> Output) -> Vec<String> {
        let mut tasks = HostedTasks::default();
        let console = Rc::new(Console::default());

        tasks.set_host(Box::new(Answering {
            answer,
            finished: Vec::new(),
        }));

        let mut layer = Tiles3dLayer::new(
            Tiles3dOptions {
                url: "https://t/tileset.json".into(),
                geoid: false,
                compress_textures: false,
                splats: None,
            },
            Tiles3dHost {
                tasks: Rc::new(RefCell::new(tasks)),
                decode_images: None,
                host: console.clone(),
            },
        );
        let (gpu, view) = (Numbers::default(), Camera::new(2.38, 48.84, 14.0).view());

        for now in [0.0, 16.0, 32.0, 48.0, 60_000.0, 60_016.0] {
            console.now.set(now);
            update_alone(&mut layer, &crate::Frame::of_view(&gpu, &view, now));
        }

        console.errors.take()
    }

    /// An application with a clock set by hand and the errors its console was told
    #[derive(Default)]
    pub(in crate::city::tiles3d::layer) struct Console {
        pub(in crate::city::tiles3d::layer) now: Cell<f64>,
        errors: RefCell<Vec<String>>,
    }

    impl LayerHost for Console {
        fn now(&self) -> f64 {
            self.now.get()
        }
        fn redraw(&self) {}
        fn redraw_at(&self, _: f64) {}
        fn error(&self, message: &str) {
            self.errors.borrow_mut().push(message.to_owned());
        }
        fn warn(&self, _: &str) {}
    }

    /// A server of a tileset whose root tile has a child, and a tileset again behind its content's URL
    #[derive(Default)]
    struct TilesetsOnly {
        asked: Rc<Cell<usize>>,
        finished: Vec<(u32, Output)>,
    }

    impl Tasks for TilesetsOnly {
        fn broadcast(&mut self, _: u32, _: &[u8]) {}
        fn start(&mut self, task: Task) {
            let tile = r#""boundingVolume":{"region":[0.041,0.852,0.042,0.853,0,100]},"geometricError""#;
            let json = format!(
                r#"{{"asset":{{"version":"1.0"}},"geometricError":1e6,"root":{{{tile}:1e6,"content":{{"uri":"a.b3dm"}},"children":[{{{tile}:0}}]}}}}"#
            );

            self.asked.set(self.asked.get() + 1);
            self.finished
                .push((task.id, Ok(Loaded::Children(json.into_bytes()).to_words())));
        }
        fn cancel(&mut self, _: u32) {}
        fn forget(&mut self, _: u32) {}
        fn finished(&mut self) -> Vec<(u32, Output)> {
            std::mem::take(&mut self.finished)
        }
    }

    #[test]
    fn a_tileset_as_the_content_of_a_tile_with_children_is_asked_once() {
        let mut tasks = HostedTasks::default();
        let asked = Rc::new(Cell::new(0));
        let console = Rc::new(Console::default());

        tasks.set_host(Box::new(TilesetsOnly {
            asked: asked.clone(),
            finished: Vec::new(),
        }));

        let mut layer = Tiles3dLayer::new(
            Tiles3dOptions {
                url: "https://t/tileset.json".into(),
                geoid: false,
                compress_textures: false,
                splats: None,
            },
            Tiles3dHost {
                tasks: Rc::new(RefCell::new(tasks)),
                decode_images: None,
                host: console.clone(),
            },
        );
        let (gpu, view) = (Numbers::default(), Camera::new(2.38, 48.84, 14.0).view());

        for frame in 0..50 {
            let now = f64::from(frame) * 1_000.0;

            console.now.set(now);
            update_alone(&mut layer, &crate::Frame::of_view(&gpu, &view, now));
        }
        assert_eq!(asked.get(), 2, "the tileset, then the tile's content");
    }

    #[test]
    fn a_root_tileset_missing_is_an_error_in_the_console_and_asked_again() {
        let errors = errors_of(|_| Ok(Loaded::Missing.to_words()));

        // Past its pause, it is asked again, and still missing
        assert_eq!(
            errors,
            ["3D Tiles https://t/tileset.json: the tileset could not be loaded; retried"; 2]
        );
    }

    #[test]
    fn a_root_tileset_the_page_s_rules_refuse_is_told_by_them_alone() {
        assert_eq!(errors_of(|_| Ok(Loaded::Refused.to_words())), Vec::<String>::new());
    }

    #[test]
    fn a_tile_that_fails_is_told_to_the_host_at_each_failure() {
        let errors = errors_of(|url| {
            if url != "https://t/tileset.json" {
                return Err(format!("{url}: HTTP 500"));
            }

            let volume = r#""boundingVolume":{"region":[0.041,0.852,0.042,0.853,0,100]}"#;
            let content = r#""geometricError":0,"content":{"uri":"a.b3dm"}"#;
            let json = format!(r#"{{"asset":{{"version":"1.0"}},"geometricError":1e6,"root":{{{volume},{content}}}}}"#);

            Ok(Loaded::Children(json.into_bytes()).to_words())
        });

        assert_eq!(
            errors,
            ["3D Tiles https://t/tileset.json: https://t/a.b3dm: HTTP 500; retried"; 2]
        );
    }
}
