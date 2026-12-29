//! The loading half of a 3D Tiles layer: the tiles and tilesets the streaming asks for loaded as tasks (`task`:
//! natively on the application's threads, their images then decoded by the application's decoder; in a browser on the
//! page's decoding workers, their images prepared there), their arrivals received and uploaded a few per frame, the
//! tilesets read into their tiles' children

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
    /// Takes in what arrived (tilesets read into their tiles' children, tiles' contents queued), then uploads the
    /// meshes queued within the frame's budget (at least one), the rest waiting for the next frames
    pub(super) fn receive(&mut self, gpu: &dyn Gpu, loading: &FrameLoading<'_>) {
        let now = self.app.host.now();

        self.take_finished_tasks();

        let arrivals: Vec<_> = self.inbox.borrow_mut().drain(..).collect();

        for (node, id, arrival) in arrivals {
            self.receive_tile(node, id, arrival, now);
        }
        if !self.queue.is_empty() {
            self.upload_queued(gpu, loading);
        }
    }

    /// A tile's content arrived for request `id`: a tileset read into the tile's children, a mesh queued for its
    /// upload, a JSON document asked again as a tileset, a failure asked again after a pause (`now`, ms), a refusal
    /// never asked again. A failure of the root tileset goes to the console
    fn receive_tile(&mut self, node: u32, id: u32, arrival: Arrival, now: f64) {
        // Only the answer to the current request of a tile counts (not one that was aborted, then asked again)
        if self.requests.get(&node).is_none_or(|&request| request != id) {
            return;
        }
        self.requests.remove(&node);

        let key = self.streaming.tree().key(node);

        match arrival {
            Arrival::Tileset(json, url) => self.read_tileset(node, key, &json, &url),
            Arrival::Mesh(mesh, images) => self.queue.push_back((node, mesh, images)),
            Arrival::Failed => {
                if key == ROOT {
                    self.app.host.error(&format!(
                        "3D Tiles {}: the tileset could not be loaded; retried",
                        self.url
                    ));
                }
                self.streaming.failed(node, now);
            }
            Arrival::Refused => {
                if key == ROOT {
                    self.app.host.error(&format!("3D Tiles {}: {REFUSED}", self.url));
                }
                self.streaming.missing(node);
            }
        }
    }

    /// Reads the tileset (or implicit subtree) of tile `key` (node `node`), downloaded from `url`, into its children;
    /// one that cannot be read leaves the tile without children (an error in the console for the root tileset), or with
    /// those it has already, without a content then
    fn read_tileset(&mut self, node: u32, key: u64, json: &[u8], url: &str) {
        let children = self.source.read(key, json, url).unwrap_or_else(|e| {
            let message = format!("3D Tiles {}: {e}", self.url);

            if key == ROOT {
                self.app.host.error(&message);
            } else {
                self.app.host.warn(&message);
            }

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
    fn upload_queued(&mut self, gpu: &dyn Gpu, loading: &FrameLoading<'_>) {
        let mut uploaded = 0;

        while uploaded == 0 || self.app.host.now() < loading.uploads_until {
            let Some((node, mesh, images)) = self.queue.pop_front() else {
                break;
            };

            uploaded += 1;
            // Cancelled meanwhile
            if !self.streaming.awaits(node) {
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
                    self.app.host.error(&format!("3D Tiles {}: {e}", self.url));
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
                Ok(Loaded::Missing) if key == ROOT => Arrival::Failed,
                Ok(Loaded::Missing) => {
                    self.requests.remove(&node);
                    self.streaming.missing(node);
                    continue;
                }
                Ok(Loaded::Refused) => Arrival::Refused,
                Err(e) => {
                    self.app.host.warn(&e);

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

/// A root tileset outside the allowed origins
const REFUSED: &str = "outside the allowed origins (`setAllowedOrigins`)";

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::city::tiles3d::layer::{Tiles3dHost, Tiles3dOptions};
    use isard_map::camera::Camera;
    use isard_map::map::host::LayerHost;
    use isard_map::map::layer::Layer;
    use isard_rhi::memory::Numbers;
    use isard_system::{HostedTasks, Output, Task, Tasks};
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    /// A server without the file asked: every task answered at once that nothing is there
    #[derive(Default)]
    struct NothingThere(Vec<u32>);

    impl Tasks for NothingThere {
        fn broadcast(&mut self, _: u32, _: &[u8]) {}
        fn start(&mut self, task: Task) {
            self.0.push(task.id);
        }
        fn cancel(&mut self, _: u32) {}
        fn forget(&mut self, _: u32) {}
        fn finished(&mut self) -> Vec<(u32, Output)> {
            self.0
                .drain(..)
                .map(|id| (id, Ok(Loaded::Missing.to_words())))
                .collect()
        }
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
                max_error: 16.0,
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
            layer.update(&crate::Frame::of_view(&gpu, &view, now), &FrameLoading::alone(now));
        }
        assert_eq!(asked.get(), 2, "the tileset, then the tile's content");
    }

    #[test]
    fn a_root_tileset_missing_is_an_error_in_the_console_and_asked_again() {
        let mut tasks = HostedTasks::default();
        let console = Rc::new(Console::default());

        tasks.set_host(Box::new(NothingThere::default()));

        let options = Tiles3dOptions {
            url: "https://t/tileset.json".into(),
            max_error: 16.0,
            geoid: false,
            compress_textures: false,
            splats: None,
        };
        let mut layer = Tiles3dLayer::new(
            options,
            Tiles3dHost {
                tasks: Rc::new(RefCell::new(tasks)),
                decode_images: None,
                host: console.clone(),
            },
        );
        let (gpu, view) = (Numbers::default(), Camera::new(2.35, 48.85, 12.0).view());
        let mut frame_at = |now: f64| {
            console.now.set(now);
            layer.update(&crate::Frame::of_view(&gpu, &view, now), &FrameLoading::alone(now));
        };

        frame_at(0.0);
        frame_at(16.0);
        assert_eq!(
            *console.errors.borrow(),
            ["3D Tiles https://t/tileset.json: the tileset could not be loaded; retried"]
        );

        // Past its pause, it is asked again, and still missing
        frame_at(60_000.0);
        frame_at(60_016.0);
        assert_eq!(console.errors.borrow().len(), 2);
    }
}
