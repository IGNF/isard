//! The loading half of a 3D Tiles layer: the tiles and tilesets the streaming asks for loaded as tasks
//! (`isard_layers::city::tiles3d::task`: natively on the application's threads, their images then decoded by the
//! application's decoder; in a browser on the page's decoding workers, their images prepared there), their arrivals
//! received and uploaded a few per frame, the tilesets read into their tiles' children

use super::{Arrival, SPLAT_BUDGET, TileBackend, TileContent, Tiles3dFrame, Tiles3dLayer, discard};
use isard_graphic_engine::streaming::budgets::Resident as _;
use isard_layers::city::tiles3d::content;
use isard_layers::city::tiles3d::source::ROOT;
use isard_layers::city::tiles3d::task::{Loaded, Tiles3dTask};
use isard_layers::city::tiles3d::tileset::Content;

impl<B: TileBackend> Tiles3dLayer<B> {
    /// Takes in what arrived (tilesets read into their tiles' children, tiles' contents queued), then uploads the
    /// meshes queued within the frame's budget (at least one), the rest waiting for the next frames
    pub(super) fn receive(&mut self, frame: &Tiles3dFrame, gpu: &B::Gpu<'_>) {
        let now = crate::host::now();

        self.take_finished_tasks();

        let arrivals: Vec<_> = self.inbox.borrow_mut().drain(..).collect();

        for (node, id, arrival) in arrivals {
            self.receive_tile(node, id, arrival, now);
        }
        if !self.queue.is_empty() {
            self.upload_queued(frame, gpu);
        }
    }

    /// A tile's content arrived for request `id`: a tileset read into the tile's children, a mesh queued for its
    /// upload, a JSON document asked again as a tileset, a failure asked again after a pause (`now`, ms), a refusal
    /// never asked again. A failure of the root tileset goes to the console
    fn receive_tile(&mut self, node: u32, id: u32, arrival: Arrival, now: f64) {
        // Only the answer to the current request of a tile counts (not one that was aborted, then asked again)
        if self.requests.get(&node).is_none_or(|&request| request != id) {
            discard(arrival);
            return;
        }
        self.requests.remove(&node);

        let key = self.streaming.tree().key(node);

        match arrival {
            Arrival::Tileset(json, url) => self.read_tileset(node, key, &json, &url),
            Arrival::Mesh(..) => self.queue.push_back((node, arrival)),
            Arrival::Failed => {
                if key == ROOT {
                    crate::host::error(&format!(
                        "3D Tiles {}: the tileset could not be loaded; retried",
                        self.url
                    ));
                }
                self.streaming.failed(node, now);
            }
            Arrival::Refused => {
                if key == ROOT {
                    crate::host::error(&format!("3D Tiles {}: {REFUSED}", self.url));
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
                crate::host::error(&message);
            } else {
                crate::host::warn(&message);
            }

            Vec::new()
        });

        self.streaming.children_loaded(node, &self.source, &children);
    }

    /// Uploads the queued meshes in arrival order for the frame's budget at most (at least one), through the backend
    /// (`TileBackend`: its images made images of the GPU's memory; in a browser its bitmaps closed once copied): those
    /// of tiles no longer loading are discarded
    fn upload_queued(&mut self, frame: &Tiles3dFrame, gpu: &B::Gpu<'_>) {
        let mut uploaded = 0;

        self.backend.begin(gpu);
        while uploaded == 0 || crate::host::now() < frame.uploads_until {
            let Some((node, arrival)) = self.queue.pop_front() else {
                break;
            };

            uploaded += 1;
            // Cancelled meanwhile
            if !self.streaming.awaits(node) {
                discard(arrival);
                continue;
            }

            let Arrival::Mesh(mesh, images) = arrival else {
                discard(arrival);
                continue;
            };
            let content = self
                .backend
                .upload(gpu, (&mesh, images), (frame.number, self.compress_textures));

            self.install(node, content);
        }
        self.backend.end(gpu);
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

    /// Stops a tile's download: its task cancelled (in a browser the images a worker prepared for it closed)
    pub(super) fn abort(&mut self, id: u32) {
        self.tasks.borrow_mut().cancel(id);
        #[cfg(target_arch = "wasm32")]
        if let Some(images) = self.prepared.remove(&id) {
            close(&images);
        }
    }

    /// Starts the task of tile `key`'s content for node `node` (`isard_graphic_engine::streaming::Load`), a tileset or
    /// a tile: the task tells by its bytes; `urgent`: with a high fetch priority (else low). A map without a host for
    /// them (natively threads, in a browser the page's decoding workers) leaves it unloaded, said once for the root
    pub(super) fn request(&mut self, node: u32, key: u64, urgent: bool) {
        // Implicit tiling: the levels of a subtree already in memory are read without a download
        if self.source.expandable(key) {
            self.read_tileset(node, key, &[], "");
            (self.redraw)();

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

        match self.tasks.borrow_mut().start(task.task(id)) {
            Ok(()) => {
                self.requests.insert(node, id);
            }
            Err(e) => {
                if key == ROOT {
                    crate::host::error(&format!("3D Tiles {}: {e}", self.url));
                }
                self.streaming.missing(node);
            }
        }
    }

    /// The tasks of its requests that finished, made arrivals: natively a tile's images decoded first by the
    /// application's decoder (as it answers later), in a browser those the worker prepared taken with it
    fn take_finished_tasks(&mut self) {
        let mut tasks = self.tasks.borrow_mut();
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
                    crate::host::warn(&e);

                    Arrival::Failed
                }
            };

            self.inbox.borrow_mut().push((node, id, arrival));
        }
    }

    /// A tile's images decoded by the application's decoder, then the tile put in the inbox
    #[cfg(not(target_arch = "wasm32"))]
    fn tile_arrived(&self, node: u32, id: u32, mesh: content::Mesh) {
        let (inbox, redraw) = (self.inbox.clone(), self.redraw.clone());

        crate::host::spawn(async move {
            let mut images = Vec::with_capacity(mesh.images.len());

            for (bytes, mime) in &mesh.images {
                images.push(super::TileImage::of(bytes, mime).await.map(std::rc::Rc::new));
            }
            inbox
                .borrow_mut()
                .push((node, id, Arrival::Mesh(std::rc::Rc::new(mesh), images)));
            redraw();
        });
    }

    /// A tile put in the inbox with the images the worker prepared for it (one per `Mesh::images`, none where one
    /// could not be)
    #[cfg(target_arch = "wasm32")]
    fn tile_arrived(&mut self, node: u32, id: u32, mesh: content::Mesh) {
        let images = self
            .prepared
            .remove(&id)
            .map(|images| images.iter().map(|image| image.is_object().then_some(image)).collect())
            .unwrap_or_default();

        self.inbox
            .borrow_mut()
            .push((node, id, Arrival::Mesh(std::rc::Rc::new(mesh), images)));
    }

    /// The images a worker prepared for task `id` (`tiles3dArrived`), kept until its words are taken
    ///
    /// # Errors
    ///
    /// The layer does not wait for task `id`: the images given back, for the caller to close
    #[cfg(target_arch = "wasm32")]
    pub fn images_prepared(&mut self, id: u32, images: js_sys::Array) -> Result<(), js_sys::Array> {
        if !self.requests.values().any(|&request| request == id) {
            return Err(images);
        }
        self.prepared.insert(id, images);

        Ok(())
    }
}

/// The bitmaps among the images a worker prepared closed (a texture it compressed or transcoded is only bytes)
#[cfg(target_arch = "wasm32")]
pub fn close(images: &js_sys::Array) {
    use wasm_bindgen::JsCast;

    for image in images.iter() {
        if let Ok(bitmap) = image.dyn_into::<web_sys::ImageBitmap>() {
            bitmap.close();
        }
    }
}

/// A root tileset outside the allowed origins
const REFUSED: &str = "outside the allowed origins (`setAllowedOrigins`)";
