//! The loading half of a 3D Tiles layer: the tiles and tilesets the streaming asks for requested (in a browser in the
//! decoding workers, or here; natively here, through the application's network and image decoder), their arrivals
//! received and uploaded a few per frame, the tilesets read into their tiles' children

#[cfg(target_arch = "wasm32")]
use super::fetch::{abort_in_worker, decode_images, fetch_bytes, load_in_worker};
use super::{
    Arrival, SPLAT_BUDGET, TileBackend, TileContent, TileRequest, Tiles3dFrame, Tiles3dLayer, discard, next_request,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::host::Aborts as _;
use crate::loading::{Loading, Resident as _};
use isard_layers::city::tiles3d::content;
use isard_layers::city::tiles3d::source::ROOT;
use isard_layers::city::tiles3d::tileset::Content;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_futures::JsFuture;

impl<B: TileBackend> Tiles3dLayer<B> {
    /// Takes in what arrived (tilesets read into their tiles' children, tiles' contents queued), then uploads the
    /// meshes queued within the frame's budget (at least one), the rest waiting for the next frames
    pub(super) fn receive(&mut self, frame: &Tiles3dFrame, gpu: &B::Gpu<'_>) {
        let now = crate::host::now();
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
        if self.requests.get(&node).is_none_or(|loading| loading.id != id) {
            discard(arrival);
            return;
        }
        self.requests.remove(&node);

        let key = self.streaming.tree().key(node);

        match arrival {
            Arrival::Tileset(json, url) => self.read_tileset(node, key, &json, &url),
            Arrival::Mesh(..) => self.queue.push_back((node, arrival)),
            #[cfg(target_arch = "wasm32")]
            Arrival::Decoded(_) => self.queue.push_back((node, arrival)),
            Arrival::NotMesh => {
                self.json.insert(key);
                self.request(node, key, false);
            }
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

        self.streaming.children_loaded(node, &children);
    }

    /// Uploads the queued meshes in arrival order for the frame's budget at most (at least one), through the backend
    /// (`TileBackend`: its images made images of the GPU's memory, mipmapped; in a browser its bitmaps closed once
    /// copied): those of tiles no longer loading are discarded; kept on the CPU as decoded within the map's budget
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

            // Kept on the CPU by the tile's key: its node may go with the tree's pruning
            let tile = self.streaming.tree().key(node) as usize;

            let content = match arrival {
                Arrival::Mesh(mesh, images) => {
                    // Kept on the CPU as decoded, within the map's budget for them (`tilesCache`)
                    #[cfg(not(target_arch = "wasm32"))]
                    if frame.tiles_cache > 0 {
                        self.cache.keep(tile, &(mesh.clone(), images.clone()), frame.number);
                    }

                    Ok(self
                        .backend
                        .upload(gpu, (&mesh, images), (frame.number, self.compress_textures)))
                }
                #[cfg(target_arch = "wasm32")]
                Arrival::Decoded(decoded) => match self.backend.upload_decoded(gpu, &decoded, frame.number) {
                    Ok(content) => {
                        if frame.tiles_cache > 0 {
                            self.cache.keep(tile, &decoded, frame.number);
                        }

                        Ok(content)
                    }
                    Err(e) => {
                        // The images not uploaded are closed
                        discard(Arrival::Decoded(decoded));

                        Err(e)
                    }
                },
                other => {
                    discard(other);
                    continue;
                }
            };

            self.install(node, content);
        }
        self.backend.end(gpu);
    }

    /// A tile's mesh uploaded (raised by the geoid if the layer's heights are altitudes) becomes the content of its
    /// node, its splats counted against the layer's budget of them; a failed upload is asked again after a pause
    fn install(&mut self, node: u32, mesh: Result<TileContent, String>) {
        match mesh {
            Ok(mut gpu) => {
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
            Err(e) => {
                crate::host::warn(&format!("3D Tiles upload: {e}"));
                self.streaming.failed(node, crate::host::now());
            }
        }
    }

    /// Stops a tile's download: by its abort controller on this thread, else in the worker pool
    #[cfg(target_arch = "wasm32")]
    pub(super) fn abort(&self, loading: &Loading) {
        match &loading.controller {
            Some(controller) => controller.abort(),
            None => {
                if let Some(loader) = &self.loader {
                    abort_in_worker(loader, loading.id);
                }
            }
        }
    }

    /// Stops a tile's download: by its abort, natively
    #[cfg(not(target_arch = "wasm32"))]
    #[expect(clippy::unused_self, reason = "the browser's workers are the layer's")]
    pub(super) fn abort(&self, loading: &Loading) {
        if let Some(controller) = &loading.controller {
            controller.abort();
        }
    }

    /// Starts the download of tile `key`'s content for node `node` (`isard_graphic_engine::streaming::Load`);
    /// `urgent`: with a high fetch priority (else low)
    pub(super) fn request(&mut self, node: u32, key: u64, urgent: bool) {
        // Implicit tiling: the levels of a subtree already in memory are read without a download
        if self.source.expandable(key) {
            self.read_tileset(node, key, &[], "");
            (self.redraw)();

            return;
        }

        let (url, is_tileset) = match self.source.content(key) {
            Some(Content::Mesh(url)) => (url.clone(), self.json.contains(&key)),
            Some(Content::Tileset(url)) => (url.clone(), true),
            // Never asked: the streaming asks only for the tiles with a content
            Some(Content::Unsupported) | None => return,
        };
        let (transform, y_up) = self.source.placement(key);
        let request = TileRequest {
            node,
            id: next_request(),
            url,
            is_tileset,
            transform,
            y_up,
            // After a failure, past the HTTP cache (it may hold the error)
            reload: self.streaming.failed_before(node),
            priority: if urgent { "high" } else { "low" },
        };

        // A tile kept on the CPU as decoded: uploaded again from there, neither downloaded nor decoded (after a failure,
        // asked again from the start)
        #[cfg(target_arch = "wasm32")]
        if !request.is_tileset
            && !request.reload
            && let Some(decoded) = self.cache.get(key as usize)
        {
            self.requests.insert(
                node,
                Loading {
                    id: request.id,
                    controller: None,
                },
            );
            self.queue.push_back((node, Arrival::Decoded(decoded)));
            (self.redraw)();

            return;
        }

        // Natively, a tile kept on the CPU as decoded: uploaded again from there (after a failure, asked again)
        #[cfg(not(target_arch = "wasm32"))]
        if !request.is_tileset
            && !request.reload
            && let Some((mesh, images)) = self.cache.get(key as usize)
        {
            self.requests.insert(
                node,
                Loading {
                    id: request.id,
                    controller: None,
                },
            );
            self.queue.push_back((node, Arrival::Mesh(mesh, images)));
            (self.redraw)();

            return;
        }

        // Meshes go to the worker pool when there is one: fetched and decoded off the main thread
        #[cfg(target_arch = "wasm32")]
        if !request.is_tileset
            && let Some(loader) = &self.loader
            && let Some(promise) = load_in_worker(
                loader,
                request.id,
                &request.url,
                &request.transform,
                (request.y_up, request.reload, true, self.compress_textures),
                request.priority,
            )
        {
            self.wait_for_worker(&request, promise);

            return;
        }

        self.fetch_here(request);
    }

    /// The tile is loading in a worker: its arrival (decoded, a JSON document, a failure) is awaited
    #[cfg(target_arch = "wasm32")]
    fn wait_for_worker(&mut self, request: &TileRequest, promise: js_sys::Promise) {
        let (node, id) = (request.node, request.id);
        let (inbox, redraw) = (self.inbox.clone(), self.redraw.clone());

        self.requests.insert(node, Loading { id, controller: None });
        wasm_bindgen_futures::spawn_local(async move {
            let arrival = match JsFuture::from(promise).await {
                Ok(decoded) => Arrival::Decoded(decoded),
                // A JSON document where a mesh was expected: an external tileset
                Err(e) if format!("{e:?}").contains("JSON document") => Arrival::NotMesh,
                // Aborted downloads land here too: no warning (the tile is no longer waited for)
                Err(e) => refused_or_failed(&e),
            };

            inbox.borrow_mut().push((node, id, arrival));
            redraw();
        });
    }

    /// Fetches the tile on this thread (abortable) and decodes it here: a tileset, or a mesh and its images
    #[cfg(target_arch = "wasm32")]
    fn fetch_here(&mut self, request: TileRequest) {
        let Ok(controller) = web_sys::AbortController::new() else {
            return;
        };
        let signal = controller.signal();
        let (inbox, redraw) = (self.inbox.clone(), self.redraw.clone());
        let TileRequest {
            node,
            id,
            url,
            is_tileset,
            transform,
            y_up,
            reload,
            priority,
        } = request;

        self.requests.insert(
            node,
            Loading {
                id,
                controller: Some(controller),
            },
        );
        wasm_bindgen_futures::spawn_local(async move {
            let arrival = match fetch_bytes(&url, Some(&signal), reload, priority).await {
                // The content tells what it is when the URI does not
                Ok(bytes) if is_tileset || is_json(&bytes) => Arrival::Tileset(bytes, url),
                Ok(bytes) => match content::decode(&bytes, &transform, y_up, &[], &[]) {
                    Ok(mesh) => {
                        let images = decode_images(&mesh).await;

                        Arrival::Mesh(std::rc::Rc::new(mesh), images)
                    }
                    Err(e) => {
                        crate::host::warn(&format!("{url}: {e}"));

                        Arrival::Failed
                    }
                },
                Err(e) => refused_or_failed(&e),
            };

            if signal.aborted() {
                discard(arrival);

                return;
            }
            inbox.borrow_mut().push((node, id, arrival));
            redraw();
        });
    }
}

/// Natively, fetches the tile through the application's network (abortable) and decodes it here: a tileset, or a
/// mesh and its images, decoded by the application's decoder
#[cfg(not(target_arch = "wasm32"))]
impl<B: TileBackend> Tiles3dLayer<B> {
    fn fetch_here(&mut self, request: TileRequest) {
        let Some(abort) = crate::host::Abort::start() else {
            return;
        };
        let (inbox, redraw) = (self.inbox.clone(), self.redraw.clone());
        let TileRequest {
            node,
            id,
            url,
            is_tileset,
            transform,
            y_up,
            reload,
            ..
        } = request;

        self.requests.insert(
            node,
            Loading {
                id,
                controller: Some(abort.clone()),
            },
        );
        crate::host::spawn(async move {
            let arrival = match crate::host::native::fetch_bytes(&url, reload, &abort).await {
                // The content tells what it is when the URI does not
                Ok(bytes) if is_tileset || is_json(&bytes) => Arrival::Tileset(bytes, url),
                Ok(bytes) => match content::decode_here(&bytes, &transform, y_up) {
                    Ok(mesh) => {
                        let mut images = Vec::with_capacity(mesh.images.len());

                        for (bytes, mime) in &mesh.images {
                            images.push(super::TileImage::of(bytes, mime).await.map(std::rc::Rc::new));
                        }

                        Arrival::Mesh(std::rc::Rc::new(mesh), images)
                    }
                    Err(e) => {
                        crate::host::warn(&format!("{url}: {e}"));

                        Arrival::Failed
                    }
                },
                Err(_) => Arrival::Failed,
            };

            if abort.aborted() {
                return;
            }
            inbox.borrow_mut().push((node, id, arrival));
            redraw();
        });
    }
}

/// A root tileset outside the allowed origins
#[cfg(target_arch = "wasm32")]
const REFUSED: &str = crate::host::web::REFUSED;
/// A root tileset outside the allowed origins (natively, the application's network says)
#[cfg(not(target_arch = "wasm32"))]
const REFUSED: &str = "outside the allowed origins";

/// A download's or a worker's failure: refused for good (`setAllowedOrigins`), or worth another attempt
#[cfg(target_arch = "wasm32")]
fn refused_or_failed(error: &wasm_bindgen::JsValue) -> Arrival {
    if crate::host::web::is_refused(&format!("{error:?}")) {
        Arrival::Refused
    } else {
        Arrival::Failed
    }
}

/// Whether a download is a JSON document (an external tileset behind a URI that does not say so): its first byte past
/// the white space opens an object
fn is_json(bytes: &[u8]) -> bool {
    bytes.trim_ascii_start().starts_with(b"{")
}
