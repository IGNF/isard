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
    /// one that cannot be read leaves the tile without children (an error in the console for the root tileset)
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

            self.install(node, tile_content(gpu, &mesh, images, loading.number));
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
    /// application's decoder (as it answers later), in a browser those the worker prepared taken with it
    fn take_finished_tasks(&mut self) {
        let mut tasks = self.app.tasks.borrow_mut();
        let finished: Vec<_> = self
            .requests
            .iter()
            .filter_map(|(&node, &id)| Some((node, id, Loaded::from_output(tasks.take(id)?))))
            .collect();

        drop(tasks);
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
