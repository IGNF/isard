//! The loading half of a 3D Tiles layer: the root tileset fetched (and retried), the tiles requested (in the decoding
//! workers, or here), their arrivals received and uploaded a few per frame, external tilesets grafted

use super::fetch::{abort_in_worker, decode_images, fetch_bytes, load_in_worker};
use super::gpu::{GpuMesh, Upload, upload, upload_decoded};
use super::{Arrival, ROOT, Root, TileRequest, Tiles3dLayer, discard, next_request};
use crate::layer::Frame;
use crate::render::shared::loading::{COOLDOWN_MS, Loading, State, root_retry_delay};
use tiles3d::decode;
use tiles3d::tileset::{self, Content};
use wasm_bindgen_futures::JsFuture;

impl Tiles3dLayer {
    /// Fetches the root tileset after `delay_ms`: it arrives as the virtual tile `ROOT`
    pub(super) fn fetch_root(&self, delay_ms: f64) {
        let (inbox, redraw, url) = (self.inbox.clone(), self.redraw.clone(), self.url.clone());

        wasm_bindgen_futures::spawn_local(async move {
            if delay_ms > 0.0 {
                crate::host::sleep(delay_ms).await;
            }

            // After a failure, past the HTTP cache (it may hold the error); nothing shows before the root tileset: urgent
            let arrival = match fetch_bytes(&url, None, delay_ms > 0.0, "high").await {
                Ok(bytes) => Arrival::Tileset(bytes, url),
                Err(e) => refused_or_failed(&e),
            };

            inbox.borrow_mut().push((ROOT, 0, arrival));
            redraw();
        });
    }

    /// The root tileset failed to load (`retry`: worth another attempt)
    fn root_failed(&mut self, error: &str, retry: bool) {
        let Root::Loading(attempt) = self.root else {
            return;
        };
        let delay = if retry { root_retry_delay(attempt + 1) } else { None };
        let next = match delay {
            Some(ms) => format!("retried in {} s", ms / 1000.0),
            None => "given up".to_owned(),
        };

        crate::host::error(&format!("3D Tiles {}: {error}; {next}", self.url));

        match delay {
            Some(ms) => {
                self.root = Root::Loading(attempt + 1);
                self.fetch_root(ms);
            }
            None => self.root = Root::Failed,
        }
    }

    /// Takes in what arrived (the root tileset, tiles' contents), then uploads the meshes queued within the frame's
    /// budget (at least one), the rest waiting for the next frames
    pub(super) fn receive(&mut self, frame: &Frame) {
        let now = js_sys::Date::now();
        let arrivals: Vec<_> = self.inbox.borrow_mut().drain(..).collect();

        for (tile, id, arrival) in arrivals {
            if tile == ROOT {
                self.receive_root(arrival);
            } else {
                self.receive_tile(tile, id, arrival, now);
            }
        }
        if !self.queue.is_empty() {
            self.upload_queued(frame);
        }
    }

    /// The root tileset arrived: grafted, or asked again (`root_failed`)
    fn receive_root(&mut self, arrival: Arrival) {
        match arrival {
            Arrival::Tileset(json, url) => {
                if let Err(e) = self.graft(&json, &url, None) {
                    self.root_failed(&e, false);
                }
            }
            Arrival::Refused => self.root_failed(crate::host::web::REFUSED, false),
            other => {
                discard(other);
                self.root_failed("the tileset could not be loaded", true);
            }
        }
    }

    /// A tile's content arrived for request `id`: an external tileset grafted, a mesh queued for its upload, a JSON
    /// document asked again as a tileset, a failure waiting for the cooldown (`now`, ms)
    fn receive_tile(&mut self, tile: usize, id: u32, arrival: Arrival, now: f64) {
        // Only the answer to the current request of a tile counts (not one that was aborted, then asked again)
        let current = self.states.is_current(tile, id);

        match arrival {
            Arrival::Tileset(json, url) if current => {
                if let Err(e) = self.graft(&json, &url, Some(tile)) {
                    crate::host::warn(&format!("3D Tiles {}: {e}", self.url));
                }
            }
            Arrival::Mesh(_, _) | Arrival::Decoded(_) if current => self.queue.push_back((tile, arrival)),
            Arrival::NotMesh if current => {
                self.json.insert(tile);
                self.states.replace(tile, State::Unloaded);
            }
            Arrival::Failed if current => {
                self.states.replace(tile, State::Failed(now + COOLDOWN_MS));
            }
            Arrival::Refused if current => {
                self.states.replace(tile, State::Empty);
            }
            stale => discard(stale),
        }
    }

    /// Uploads the queued meshes in arrival order for the frame's budget at most (at least one): those of tiles no
    /// longer loading are discarded. Their mipmaps drawn by an encoder of their own, submitted after them; the bitmaps
    /// closed then
    fn upload_queued(&mut self, frame: &Frame) {
        let start = crate::host::now();
        let mut uploaded = 0;
        let mut encoder = frame.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("3d tiles"),
        });
        let pipelines = self.pipelines.clone();
        let mut bytes = std::mem::take(&mut self.bytes);
        let mut copied = std::mem::take(&mut self.copied);
        let mut up = Upload {
            device: frame.device,
            queue: frame.queue,
            mips: &pipelines.mips,
            image_layout: &pipelines.image_layout,
            splat_layout: &pipelines.splat_layout,
            encoder: &mut encoder,
            scratch: &mut bytes,
            copied: &mut copied,
        };

        while uploaded == 0 || crate::host::now() - start < frame.loading.upload_budget_ms {
            let Some((tile, arrival)) = self.queue.pop_front() else {
                break;
            };

            uploaded += 1;
            if !matches!(self.states.get(tile), Some(State::Loading(_))) {
                discard(arrival);
                continue;
            }

            let mesh = match arrival {
                Arrival::Mesh(mesh, images) => Ok(upload(&mut up, &mesh, images, frame.number, true)),
                Arrival::Decoded(decoded) => match upload_decoded(&mut up, &decoded, frame.number) {
                    Ok(mesh) => {
                        if frame.tiles_cache > 0 {
                            self.cache.keep(tile, &decoded, frame.number);
                        }

                        Ok(mesh)
                    }
                    Err(e) => {
                        // The images not uploaded are closed
                        discard(Arrival::Decoded(decoded));

                        Err(format!("{e:?}"))
                    }
                },
                other => {
                    discard(other);
                    continue;
                }
            };

            self.install(tile, mesh);
        }
        frame.queue.submit([encoder.finish()]);
        for bitmap in copied.drain(..) {
            bitmap.close();
        }
        // The scratch buffer kept for the next tiles, not a city's largest one
        if bytes.capacity() > 16 << 20 {
            bytes = Vec::new();
        }
        self.bytes = bytes;
        self.copied = copied;
    }

    /// A tile's mesh uploaded (raised by the geoid if the layer's heights are altitudes) becomes ready; a failed
    /// upload waits for the cooldown
    fn install(&mut self, tile: usize, mesh: Result<GpuMesh, String>) {
        match mesh {
            Ok(mut gpu) => {
                if self.geoid {
                    // Altitudes, not heights above the ellipsoid: the tile raised by the geoid under its anchor
                    let geodetic = isard_core::body::geodesy::from_ecef(gpu.anchor);
                    let (lon, lat) = (geodetic.x, geodetic.y);

                    gpu.anchor = isard_core::body::geodesy::to_ecef(
                        lon,
                        lat,
                        geodetic.z + isard_core::body::geoid::height(lon, lat),
                    );
                }
                self.states.replace(tile, State::Ready(gpu));
            }
            Err(e) => {
                crate::host::warn(&format!("3D Tiles upload: {e}"));
                self.states
                    .replace(tile, State::Failed(js_sys::Date::now() + COOLDOWN_MS));
            }
        }
    }

    /// Adds a tileset: the root one (`parent` None) or an external one (or implicit subtree) under `parent`
    fn graft(&mut self, json: &[u8], url: &str, parent: Option<usize>) -> Result<(), String> {
        let added = self.tree.add(json, url, parent);

        if let Some(parent) = parent {
            self.states.replace(parent, State::Empty);
        }

        let root = added?;

        if parent.is_none() {
            self.root = Root::Ready(root);
        }

        let nodes = &self.tree.nodes;

        self.states.grow(nodes.len(), |i| {
            matches!(nodes[i].content, Content::None | Content::Unsupported)
        });

        Ok(())
    }

    /// Stops a tile's download: by its abort controller on this thread, else in the worker pool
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

    /// Starts the download of a tile; `urgent`: with a high fetch priority (else low)
    pub(super) fn request(&mut self, tile: usize, urgent: bool) {
        // Implicit tiling: the levels of a subtree already in memory are grafted without a download
        if self.tree.expandable(tile) {
            if let Err(e) = self.graft(&[], "", Some(tile)) {
                crate::host::warn(&format!("3D Tiles {}: {e}", self.url));
            }

            return;
        }

        let Some(node) = self.tree.nodes.get(tile) else {
            return;
        };
        let (url, is_tileset) = match &node.content {
            Content::Mesh(url) => (url.clone(), self.json.contains(&tile)),
            Content::Tileset(url) => (url.clone(), true),
            _ => return,
        };
        let request = TileRequest {
            tile,
            id: next_request(),
            url,
            is_tileset,
            transform: node.transform,
            y_up: node.y_up,
            reload: self.states.failed_before(tile),
            priority: if urgent { "high" } else { "low" },
        };

        // A tile kept on the CPU as decoded: uploaded again from there, neither downloaded nor decoded (after a failure,
        // asked again from the start)
        if !request.is_tileset
            && !request.reload
            && let Some(decoded) = self.cache.get(tile)
        {
            self.states.replace(
                tile,
                State::Loading(Loading {
                    id: request.id,
                    controller: None,
                }),
            );
            self.queue.push_back((tile, Arrival::Decoded(decoded)));
            (self.redraw)();

            return;
        }

        // Meshes go to the worker pool when there is one: fetched and decoded off the main thread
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
    fn wait_for_worker(&mut self, request: &TileRequest, promise: js_sys::Promise) {
        let (tile, id) = (request.tile, request.id);
        let (inbox, redraw) = (self.inbox.clone(), self.redraw.clone());

        self.states
            .replace(tile, State::Loading(Loading { id, controller: None }));
        wasm_bindgen_futures::spawn_local(async move {
            let arrival = match JsFuture::from(promise).await {
                Ok(decoded) => Arrival::Decoded(decoded),
                // A JSON document where a mesh was expected: an external tileset
                Err(e) if format!("{e:?}").contains("JSON document") => Arrival::NotMesh,
                // Aborted downloads land here too: no warning (the tile is no longer waited for)
                Err(e) => refused_or_failed(&e),
            };

            inbox.borrow_mut().push((tile, id, arrival));
            redraw();
        });
    }

    /// Fetches the tile on this thread (abortable) and decodes it here: a tileset, or a mesh and its images
    fn fetch_here(&mut self, request: TileRequest) {
        let Ok(controller) = web_sys::AbortController::new() else {
            return;
        };
        let signal = controller.signal();
        let (inbox, redraw) = (self.inbox.clone(), self.redraw.clone());
        let TileRequest {
            tile,
            id,
            url,
            is_tileset,
            transform,
            y_up,
            reload,
            priority,
        } = request;

        self.states.replace(
            tile,
            State::Loading(Loading {
                id,
                controller: Some(controller),
            }),
        );
        wasm_bindgen_futures::spawn_local(async move {
            let arrival = match fetch_bytes(&url, Some(&signal), reload, priority).await {
                // The content tells what it is when the URI does not
                Ok(bytes) if is_tileset || tileset::sniff(&bytes) == tileset::Kind::Json => {
                    Arrival::Tileset(bytes, url)
                }
                Ok(bytes) => match decode::decode(&bytes, &transform, y_up, &[], &[]) {
                    Ok(mesh) => {
                        let images = decode_images(&mesh).await;

                        Arrival::Mesh(mesh, images)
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
            inbox.borrow_mut().push((tile, id, arrival));
            redraw();
        });
    }
}

/// A download's or a worker's failure: refused for good (`setAllowedOrigins`), or worth another attempt
fn refused_or_failed(error: &wasm_bindgen::JsValue) -> Arrival {
    if crate::host::web::is_refused(&format!("{error:?}")) {
        Arrival::Refused
    } else {
        Arrival::Failed
    }
}
