//! The frame loop: the backdrop, the ground (consecutive raster layers composited over the relief) and the layers
//! over it, bottom to top.
//! Prepared first (the tiles loaded and uploaded, the draws recorded), then the buffers written, then encoded in one
//! pass.

use super::timing::{self, Part};
use super::{Engine, as_raster, as_raster_mut, scene};
use crate::layer::{Encode, Frame, Layer};
use crate::render::layers::raster::RasterLayer;
use crate::render::shared::view::write_as;
use isard_graphic_engine::renderer::encode::StencilUse;
use isard_graphic_engine::renderer::frame::LayerFrame;
use isard_graphic_engine::renderer::graph::{Id, ORDER};
use isard_graphic_engine::renderer::pages::SourcePages;
use isard_graphic_engine::streaming::budgets::Memory;
use isard_layers::lidar::layer::upload_next_node;
use isard_layers::vector_tiles::loading::labels::LabelImages;
use isard_layers::xyz::host::DecodedImage;
use isard_layers::xyz::layer::UNCLIPPED;
use isard_map::map::update::FrameInputs;
use isard_rhi::encode::Commands as _;
use isard_rhi::wgpu::encode::WgpuCommands;

/// An entry of the frame's scene (`Engine::placeholders`): the backend's part in its place, a layer drawing from its
/// own list (`Layer::scene_draws`) by its index, or the ground's list
enum Walked {
    Part(isard_graphic_engine::renderer::draw::Placeholder),
    Layer(usize),
    /// A group of raster layers (or the relief's ground alone), its draw in the raster pass and its list (`Ground::list`):
    /// in the frame, its relief in the depths
    Ground(usize, isard_graphic_engine::renderer::draw::DrawList),
}
use isard_map::camera::View;
use wasm_bindgen::prelude::*;

pub(in crate::engine) use isard_layers::labels::placing::Placing;

use isard_map::map::update::Step;

/// The page's frame in the renderer's order (`isard_graphic_engine::renderer::frame`), the camera's view drawn into the
/// canvas
impl isard_graphic_engine::renderer::frame::FrameSource for Engine {
    type Into<'a> = ();

    fn take_results(&mut self) {
        if let Some(timing) = &mut self.timing {
            timing.poll(self.gpu.queue.get_timestamp_period());
        }
        if let Some(copy) = self.depth_copy.get_mut() {
            copy.poll(&self.shared.memory);
        }
        self.poll_probe();
        // The vector tiles and model files the native threads finished (the page hands its workers' over itself)
        let host = self.layer_host();

        self.map
            .vector_tiles
            .take_results(&mut self.map.map.layers, isard_system::platform::now(), &host);
        // What the point clouds' tasks gave, taken in by their layers (the page hands its workers' over itself)
        isard_layers::lidar::layer::receive_all(&mut self.map.map.layers);
        #[cfg(not(target_arch = "wasm32"))]
        self.take_model_files();
    }

    fn apply_changes(&mut self) {
        self.map.map.frame += 1;
        // The flight under way at the frame's time: a frame asked for while it goes on
        if self.map.map.nav.advance_flight(isard_system::platform::now()) {
            (self.redraw)();
        }
        // The user's controls that go on by themselves: the wheel's eased zoom, the inertia, the street-level flight
        self.step_controls(isard_system::platform::now());
        // After the probes' answers: the top round the eye as fresh as it is
        self.follow_camera();
        self.map.map.nav.update_views();
    }

    fn stream(&mut self) -> Option<f64> {
        let view = self.map.map.nav.view.clone();
        let (now, moving) = self.camera_motion();

        self.place_things();

        self.stream_vector_tiles(&view, moving, now)
    }

    fn now(&self) -> f64 {
        isard_system::platform::now()
    }

    fn start_uploads(&mut self) -> f64 {
        self.map.map.start_uploads(isard_system::platform::now());
        self.map.map.uploads_until
    }

    fn upload_next(&mut self) -> bool {
        let host = self.layer_host();
        let map = &mut self.map;
        let gpu = &self.shared.memory;

        if map.vector_tiles.waiting() {
            let mut images = LabelImages {
                sprites: &mut map.sprites,
                atlases: &mut map.map.atlases,
            };

            return map
                .vector_tiles
                .upload_next(gpu, &mut map.map.layers, map.map.frame, &mut images, &host)
                || upload_next_node(&mut map.map.layers, gpu, map.map.frame);
        }

        upload_next_node(&mut map.map.layers, gpu, map.map.frame)
    }

    fn draw(&mut self, (): ()) -> Result<bool, String> {
        // The glyphs and icons added since the last frame
        let shared = self.shared.clone();

        self.map.map.atlases.upload(&shared.memory)?;
        // The vector tiles' labels, joined again when their tiles drawn changed
        // The style layers' zoom ranges are judged by the map's zoom, not by their tiles'
        let zoom = self.map.map.nav.camera.zoom;
        let shown = self.map.vector_tiles.show_labels(
            &shared.memory,
            &mut self.map.map.layers,
            (zoom, isard_system::platform::now()),
        );

        if let Err(error) = shown {
            isard_system::platform::warn(&format!("isard: the vector tiles' labels not shown: {error}"));
        }

        let view = self.map.map.nav.view.clone();
        let size = (
            (self.map.map.nav.camera.width * self.pixel_ratio).round() as u32,
            (self.map.map.nav.camera.height * self.pixel_ratio).round() as u32,
        );

        self.map.map.tiles_loading = self.render_view(&view, size, None, Placing::Camera);

        // The floor under the center not settled (asked, on its way back, measured while tiles loaded): the map not
        // idle until it is, the camera's height following it; a frame asked for once the tiles are all there (while
        // they load, those that arrive ask for theirs, a probe on its way back for its own)
        let floor_settled = self
            .probe
            .as_ref()
            .is_none_or(isard_analysis::visibility::probe::Probe::floor_settled);

        if !floor_settled && !self.map.map.tiles_loading {
            (self.redraw)();
        }

        Ok(self.map.map.tiles_loading || !floor_settled)
    }

    fn purge(&mut self) {
        self.release_freed();
    }
}

#[wasm_bindgen]
impl Engine {
    /// The clock and the console a frame's step reports a failure with (`VectorTileLoading`)
    pub(crate) fn layer_host(&self) -> isard_layers::layered_map::host::LayersHost<crate::host::Platform> {
        isard_layers::layered_map::host::LayersHost::<crate::host::Platform>::new(self.redraw.clone())
    }

    /// Brings its vector tile layers' tiles to `view` at `now` (ms), the camera `moving` or not
    /// (`VectorTileLoading::stream`); the time of the next frame needed though nothing changes
    fn stream_vector_tiles(&mut self, view: &View, moving: bool, now: f64) -> Option<f64> {
        let map = &mut self.map;

        map.vector_tiles.stream(
            &mut map.map.layers,
            (view, &map.map.nav.relief_tops),
            (map.map.frame, moving, now),
        )
    }

    /// Draws a frame: the backdrop, the ground; returns true while tiles are still loading (a new frame will be asked
    /// through `redraw`)
    pub fn render(&mut self) -> bool {
        self.advance_flows(isard_system::platform::now());

        let next = isard_graphic_engine::renderer::frame::frame(self, ())
            .unwrap_or_else(|e| unreachable!("wgpu reports its errors itself: {e}"));

        self.wake_at(next.wake_at);
        next.again
    }

    /// Draws `view` at `size` (device pixels) into `into`, or into the canvas and presents it: the camera's view, or
    /// another's of the same frame (an eye of an immersive session, `xr`), its labels placed as `placing` says. Whether
    /// tiles are still loading
    pub(in crate::engine) fn render_view(
        &mut self,
        view: &View,
        (w, h): (u32, u32),
        into: Option<&wgpu::TextureView>,
        placing: Placing,
    ) -> bool {
        // Into the canvas, at its size; into a texture, the canvas left as it is
        if into.is_some() {
            self.gpu.resize_frame((w, h));
        } else {
            self.gpu.resize(w, h);
        }

        let (now, moving) = self.camera_motion();
        let (preload, relief_tops) = (
            self.map.map.nav.preload_view.clone(),
            self.map.map.nav.relief_tops.clone(),
        );

        // The vector tiles left past the frame's upload step (`FrameSource::upload_next`): a frame asked for them, as
        // the page draws a frame only when asked
        let tiles_waiting = self.map.vector_tiles.waiting();

        if tiles_waiting {
            (self.redraw)();
        }

        let flight = preload
            .as_ref()
            .map(|(generation, destination)| (*generation, destination));
        let loading = self.map.map.frame_loading(moving, flight, &relief_tops);
        // The frame the relief and the raster layers update in: the GPU's memory kept apart from the engine, which
        // changes while they do
        let shared = self.shared.clone();
        let inputs = FrameInputs {
            frame: &LayerFrame::of_view(&shared.memory, view, now),
            loading: &loading,
        };

        self.map.map.nav.drawn = Some(view.clone());
        self.sun_view = self.scene.as_ref().map(|scene| scene.sun_camera(view));

        // With the shadows, for the labels hidden behind the buildings, and for what is under a screen point
        // (`surface`) once something solid stands on the ground
        let wants_depth = self.scene.is_some()
            || self.effects.wants_depth()
            || self.wants_viewshed()
            || self.imagery_wants_scene_depth()
            || self
                .map
                .map
                .layers
                .iter()
                .any(|(_, slot)| slot.wants_scene_depth() || slot.solid());

        // The relief's ground alone, for the fills' patterns over it
        let wants_ground = self.map.map.terrain.is_some()
            && self
                .map
                .map
                .layers
                .iter()
                .any(|(_, slot)| slot.wants_ground_depth(self.map.map.nav.camera.zoom));

        self.prepare_targets((w, h), (wants_depth, wants_ground));
        self.prepare_depth_copy(view, (now, moving));

        // The sky and the globe base, under everything; both lie as deep as the lowest ground under relief (a canyon
        // at the horizon shows the halo beyond, not the base)
        let depth = isard_layers::backdrop::depth(view, self.map.map.terrain.as_ref().map(|(_, e)| *e));

        self.backdrop.prepare(&self.shared.memory, view, depth);

        let clip = self.map.clip_in(view);

        self.view_binding.write(&self.gpu.queue, view, &clip);
        for (copy_view, copy) in self.copy_views.iter().zip(view.copies()) {
            write_as(&self.gpu.queue, &copy_view.buffer, &view.copy(copy), (0, false), &clip);
        }

        // An immersive session's first eye selects the vector tiles its view wants (its second draws what the first
        // chose); the camera's view selected them in the frame's own step (`FrameSource::stream`)
        if placing == Placing::Eye {
            let wake = self.stream_vector_tiles(view, moving, now);

            self.wake_at(wake);
        }

        let (steps, loading) = self.update_map(&inputs, placing);

        self.apply_masks();
        self.map.map.keep_to_budgets();

        self.raster_pass.upload(&mut self.map.map.ground, &self.shared);
        self.redraw_if_relief_arrived();
        if let (Some(scene), Some(sun), Some(depth), Some(map)) = (
            &mut self.scene,
            &self.sun_view,
            &self.scene_depth,
            self.targets.sun_map(),
        ) {
            let flat = self.map.map.terrain.is_none() && view.globe.factor <= 0.0;

            scene.prepare(
                (&self.shared.memory, &self.gpu.queue),
                (view, sun, &clip),
                (depth.image, map, (w, h)),
                flat,
            );
        }
        // What reads the camera's depth of the solid scene
        self.prepare_viewshed(view, (w, h), self.scene_depth.as_ref().map(|d| d.image));
        self.prepare_imagery(view, (w, h), self.scene_depth.as_ref().map(|d| d.image));
        self.prepare_sights(view, (w, h));
        self.prepare_effects(view);
        self.encode(view, &steps, now, into);
        for image in self.copied_images.drain(..) {
            DecodedImage::close(&image);
        }
        self.run_probe();
        // The images the frame copied into the pools, read now
        for (_, slot) in self.map.map.layers.iter_mut() {
            if let Some(source) = as_raster_mut(&mut **slot) {
                source.release_all();
            }
        }
        if let Some((terrain, _)) = &mut self.map.map.terrain {
            terrain.release_all();
        }
        // After the draw, the vector tiles' tasks started (as Cesium sends its requests)
        self.map.vector_tiles.dispatch_tasks(&self.map.map.layers);

        loading || tiles_waiting
    }
}

impl Engine {
    /// Asks for a frame at `wake` (ms, the host's clock) unless one is asked for by then: a request of the vector
    /// tiles waiting for its turn, a retry, a cancel, due though nothing moves
    pub(crate) fn wake_at(&self, wake: Option<f64>) {
        let Some(at) = wake else {
            return;
        };

        if at >= self.vector_wake.get() {
            return;
        }

        let (cell, redraw) = (self.vector_wake.clone(), self.redraw.clone());

        cell.set(at);
        isard_system::platform::spawn(async move {
            isard_system::platform::sleep(at - isard_system::platform::now()).await;
            if cell.get() <= at {
                cell.set(f64::INFINITY);
            }
            redraw();
        });
    }

    /// The objects the layers gave back freed, as no list names them once the layers make their lists again: after
    /// the page's draw (the renderer's purge, `FrameSource::purge`), before an immersive session's eyes
    pub(super) fn release_freed(&self) {
        isard_rhi::memory::Gpu::release(&self.shared.memory);
        // The custom materials no layer holds any more: their pipelines let go
        self.shared.sweep_custom();
    }

    /// Prepares the slots bottom to top: each layer over the ground on its own, consecutive raster layers in one
    /// composited draw over the relief, which is prepared before them and finished after. The steps to encode, and
    /// whether tiles are still loading
    fn update_map(&mut self, inputs: &FrameInputs<'_>, placing: Placing) -> (Vec<Step>, bool) {
        // The relief round a viewshed's observers and the projectors loaded, off the view too
        let (around, heights) = self.observed_relief(inputs.frame.view);
        // Out of the engine while it prepares: the hooks read it as given (`isard_map::map::update::FrameHooks`)
        let mut map = std::mem::take(&mut self.map);
        let prepared = map.map.update(
            inputs,
            (&around, heights),
            &mut Hooks {
                engine: self,
                inputs,
                placing,
            },
        );

        self.map = map;
        prepared
    }

    /// Places the labels before the layers are prepared, from the top layer down (`isard_layers::labels::placing::Placement`):
    /// a label shows only where none placed before it does; a frame asked for while a layer waits for it or a
    /// placement goes on over the next frames
    fn place_labels(
        &mut self,
        map: &Map,
        layers: &mut isard_layers::layered_map::Layers<dyn Layer>,
        (inputs, placing): (&FrameInputs<'_>, Placing),
    ) {
        let relief = map
            .terrain
            .as_ref()
            .and_then(|(source, e)| isard_map::ground::frame_relief(source, *e));

        if self.placement.place(
            &mut isard_layers::labels::layer::symbol_layers_mut(layers),
            (&map.nav.camera, inputs.frame.view),
            relief,
            (inputs.frame.now, inputs.loading.moving),
            placing,
            &isard_system::platform::now,
        ) {
            (self.redraw)();
        }
    }

    /// What a layer gets to prepare this frame
    fn frame_state<'a>(&'a self, map: &'a Map, inputs: &FrameInputs<'a>) -> Frame<'a> {
        let view = inputs.frame.view;

        Frame {
            device: &self.gpu.device,
            queue: &self.gpu.queue,
            view_layout: &self.view_binding.layout,
            camera: &map.nav.camera,
            pixel_ratio: self.pixel_ratio,
            ground: &self.raster_pass,
            ground_drawn: &map.ground,
            view,
            sun: self.sun_view.as_ref(),
            relief: map.terrain.as_ref().map(|(source, e)| (source, *e)),
            shared: &self.shared,
            atlases: &map.atlases,
            fog: self.backdrop.atmosphere.map(|a| a.fog(view)),
            number: map.frame,
            moving: inputs.loading.moving,
            flight: inputs.loading.flight,
            relief_tops: inputs.loading.relief_tops,
            loading: map.loading,
            memory: Memory {
                held: map.tiles_held,
                budget: map.tiles_budget(),
            },
            uploads_until: map.uploads_until,
            drape: None,
            night: self.scene.as_ref().map_or(0.0, scene::Scene::night),
            #[cfg(target_arch = "wasm32")]
            scene_depth: self.scene_depth.as_ref().map(|d| &d.color),
            ground_depth: self.ground_depth.as_ref().map(|d| &d.color),
            ground_image: self.ground_depth.as_ref().map(|d| d.image),
            scene_image: self.scene_depth.as_ref().map(|d| d.image),
            canvas: self.gpu.size(),
            effect_ids: self.effects.wants_ids(),
        }
    }

    /// The raster layers' masks in the slots their tiles were just copied into
    fn apply_masks(&mut self) {
        for (_, slot) in self.map.map.layers.iter_mut() {
            if let Some(source) = as_raster_mut(&mut **slot) {
                source.prepare_mask(&self.shared.memory);
            }
        }
    }

    /// The raster layers' reprojected tiles and masks of the frame drawn into their pools, and their polar caps
    /// (`isard_graphic_engine::renderer::pages::slots`), a slot at a time, before anything reads them
    fn encode_masks(&self, encoder: &mut wgpu::CommandEncoder, encode: &Encode) {
        for (_, slot) in &self.map.map.layers {
            let Some(source) = as_raster(&**slot) else {
                continue;
            };
            let caps = source.caps.as_ref().map(isard_layers::xyz::caps::Caps::drawing);

            for masking in std::iter::once(source.masking()).chain(caps) {
                self.encode_slots(encoder, encode, &masking);
            }
        }
    }

    /// One pool's slots drawn (`encode_masks`)
    fn encode_slots(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        encode: &Encode,
        masking: &isard_graphic_engine::renderer::pages::slots::Masking,
    ) {
        for list in masking.jobs.stages() {
            let Some(target) = isard_graphic_engine::renderer::draw::Resources::offscreen(masking, list) else {
                continue;
            };
            let drawn = isard_graphic_engine::renderer::graph::Drawn {
                view: encode.view,
                off_camera: false,
                clip: isard_graphic_engine::renderer::view::NO_CLIP,
                target: Some(target),
                parts: vec![isard_graphic_engine::renderer::graph::Part {
                    node: "raster slots",
                    pass: isard_graphic_engine::renderer::draw::Pass::Offscreen,
                    lists: vec![(list, masking as &dyn isard_graphic_engine::renderer::draw::Resources).into()],
                    copies: &[],
                }],
            };

            self.encode_off_frame_node(encoder, encode, None, &drawn);
        }
    }

    /// Asks one more frame when relief came in during this one: the camera followed the relief before this frame's
    /// uploads, else that frame would stay, drawn from the former altitude. By the relief's generation, not by the
    /// altitude under the center: a settle moves the center (`Camera::settle_elevation`), the ground there differs on
    /// a slope, and a frame asked on that difference asked the next forever
    fn redraw_if_relief_arrived(&self) {
        if self
            .map
            .map
            .terrain
            .as_ref()
            .is_some_and(|(source, _)| self.map.map.nav.relief_changed(source.generation()))
        {
            (self.redraw)();
        }
    }

    /// Encodes the frame: what the layers draw off it first (`Layer::offscreen`), then in one pass cleared to the
    /// background, the backdrop, the steps; presented. The pass's samples and depth are not kept past it: multisampled,
    /// only what it resolves into the canvas is (a store and a load of every sample, on a GPU drawing by tiles, would
    /// cost more than the frame). Timed (`setGpuTiming`), a pass a part, the samples and depth kept between them.
    /// `now`: the frame's time (ms), as the effects read it
    #[expect(clippy::too_many_lines, reason = "the frame's passes in their order, timed or not")]
    fn encode(&self, view: &View, steps: &[Step], now: f64, into: Option<&wgpu::TextureView>) {
        // The target's texture, unless drawn into another
        let frame = if into.is_some() {
            None
        } else {
            let Some(frame) = self.gpu.frame_texture() else {
                return;
            };

            Some(frame)
        };
        let Some(canvas) = into.or(frame.as_ref().map(|f| &f.view)) else {
            return;
        };
        // With effects, the frame is drawn into their texture, the last drawing into the canvas
        let target = self.effects.frame_view().unwrap_or(canvas);
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());

        self.shared.memory.encode_mips(&mut encoder);

        let [r, g, b] = self.background.map(f64::from);
        let multisampled = self.gpu.msaa.is_some();
        // Timed, the frame is drawn in a pass a part: its samples and depth kept from one to the next
        let mut parts = self.timing.as_ref().map(timing::Timing::frame);
        let split = parts.is_some();
        let keep = if split || !multisampled {
            wgpu::StoreOp::Store
        } else {
            wgpu::StoreOp::Discard
        };
        let begin = |encoder: &mut wgpu::CommandEncoder,
                     first: bool,
                     timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>| {
            encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("frame"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: self.gpu.msaa.as_ref().unwrap_or(target),
                        depth_slice: None,
                        resolve_target: self.gpu.msaa.as_ref().map(|_| target),
                        ops: wgpu::Operations {
                            load: if first {
                                wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 })
                            } else {
                                wgpu::LoadOp::Load
                            },
                            store: keep,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.gpu.depth,
                        depth_ops: Some(wgpu::Operations {
                            load: if first {
                                wgpu::LoadOp::Clear(1.0)
                            } else {
                                wgpu::LoadOp::Load
                            },
                            store: if split {
                                wgpu::StoreOp::Store
                            } else {
                                wgpu::StoreOp::Discard
                            },
                        }),
                        stencil_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(0),
                            store: wgpu::StoreOp::Discard,
                        }),
                    }),
                    timestamp_writes,
                    ..Default::default()
                })
                .forget_lifetime()
        };
        let encode = Encode {
            view,
            view_group: &self.view_binding.view.group,
            view_uniforms: &self.view_binding.view.uniforms,
            size: self.gpu.size(),
            ground: &self.raster_pass,
            ground_drawn: &self.map.map.ground,
            grid: &self.grid,
            clipped: self.map.clip_volume.is_some(),
            shared: &self.shared,
        };

        // The frame walked from its graph (`isard_graphic_engine::renderer::graph::FRAME`): the nodes before the frame's pass on the
        // encoder, then those of the frame's pass (the frame, the shadows, the lights, the labels above them, the
        // overlays) and after it (the effects, which draw the ids they read)
        let at = ORDER
            .iter()
            .position(|&id| id == Id::Frame)
            .unwrap_or_else(|| unreachable!("the frame is a node of its graph"));
        // The frame walked by the scene (`isard_graphic_engine::renderer::frame::walk`) for the nodes it describes: each of its lists the
        // backend's part in its place for now (`Placeholder`: the relief, then each layer, its hooks drawing it)
        let placeholders = self.placeholders(steps, view);
        // The view, then the copies of the world it reaches besides (`View::copies`): the ground and the layers drawn
        // again a world over, but those laying over the frame what they drew off it (`Layering::repeats`)
        let worlds: Vec<View> = view.copies().into_iter().map(|k| view.copy(k)).collect();
        let depth_copy = self.depth_copy.borrow();
        let observing = self.wants_viewshed() || self.projector_observers().next().is_some();
        let observed_relief = self.map.map.observed_relief(observing);
        let walked = isard_graphic_engine::renderer::frame::walk(
            &isard_graphic_engine::renderer::frame::Scene {
                view,
                backdrop: Some(self.backdrop.draws.listed()),
                layers: self.scene_lists(&placeholders),
                copies: &worlds,
                // The relief's ground: its groups' lists
                ground: placeholders
                    .iter()
                    .filter_map(|w| match w {
                        Walked::Ground(_, list) => Some(
                            (
                                list,
                                &self.map.map.ground as &dyn isard_graphic_engine::renderer::draw::Resources,
                            )
                                .into(),
                        ),
                        _ => None,
                    })
                    .collect(),
                shadows: self
                    .scene
                    .as_ref()
                    .map(scene::Scene::shadows)
                    .zip(self.sun_view.as_ref())
                    .map(|(shadows, sun)| shadows.drawn(sun)),
                analyses: isard_graphic_engine::renderer::frame::SceneAnalyses {
                    observer_depths: self.map.viewshed.observer_depths(),
                    comparisons: self.map.viewshed.comparisons(),
                    // The lines of sight, then the viewshed's cones
                    outlines: [self.map.sights.lists(), self.map.viewshed.outlines()].concat(),
                    tints: self.map.viewshed.tints(),
                },
                depth_copy: depth_copy
                    .as_ref()
                    .map(isard_graphic_engine::renderer::depth_copy::DepthCopy::listed),
                clip: self.map.clip_in(view),
                images: self.scene_images(observed_relief.as_ref()),
            },
            &self.targets,
        );
        let node = |id: Id| {
            let name = node_name(id);

            walked
                .iter()
                .find(|drawn| drawn.parts.iter().any(|part| Some(part.node) == name))
        };

        // The raster layers' masks in their pools, before anything reads them
        self.encode_masks(&mut encoder, &encode);
        for &id in &ORDER[..at] {
            match id {
                Id::GroundDepth => {
                    if let Some(drawn) = node(id) {
                        self.encode_depth_node(&mut encoder, &encode, parts.as_mut(), (drawn, false));
                    }
                }
                Id::SunDepth | Id::SceneDepth => {
                    if let Some(drawn) = node(id) {
                        self.encode_depth_node(&mut encoder, &encode, parts.as_mut(), (drawn, id == Id::SunDepth));
                    }
                }
                // What the layers draw off the frame, before its pass (the splats hidden by the scene's depth)
                Id::Offscreen => {
                    // The layers' dispatches first (the splats' sort and projection, which their drawing off the frame
                    // reads), then their hooks, then the layers drawing from their own lists off the frame (the walk's
                    // nodes)
                    self.encode_dispatches(&mut encoder, &encode, parts.as_mut());
                    for step in steps {
                        if let Step::Layer(i) = step
                            && let Some((id, layer)) = self.map.map.layers.get(*i)
                        {
                            layer.offscreen(&mut encoder, &encode, &mut timing::PassTimes::new(parts.as_mut(), *id));
                        }
                    }
                    let offscreen = node_name(Id::Offscreen);
                    let off_frame = walked.iter().filter(|drawn| {
                        drawn.target.is_some()
                            && drawn.parts.iter().any(|part| {
                                part.pass == isard_graphic_engine::renderer::draw::Pass::Offscreen
                                    && Some(part.node) == offscreen
                            })
                    });

                    for drawn in off_frame {
                        self.encode_off_frame_node(&mut encoder, &encode, parts.as_mut(), drawn);
                    }
                }
                // Each face of the observers' cubes (the walk's nodes, in its order), an observer's comparison after
                // its six
                Id::ViewshedDepths => {
                    let name = node_name(id);
                    let nodes = walked
                        .iter()
                        .filter(|drawn| drawn.parts.iter().any(|part| Some(part.node) == name));

                    self.encode_viewshed(&mut encoder, &encode, parts.as_mut(), nodes);
                }
                // Each projector's depth of the solid scene, drawn from its view (the walk's nodes, in its order)
                Id::ProjectorDepths => {
                    let projectors = node_name(id);
                    let depths = walked
                        .iter()
                        .filter(|drawn| drawn.parts.iter().any(|part| Some(part.node) == projectors));

                    for (index, drawn) in depths.enumerate() {
                        self.encode_projector_depth(&mut encoder, &encode, parts.as_mut(), (drawn, index));
                    }
                }
                // What the engine encoded so far submitted (the scene's depth they test against), then the page draws
                // its custom layers and submits its own work, laid over the frame at their places in the frame's pass
                Id::PageLayers => {
                    if self.map.map.layers.iter().any(|(_, slot)| slot.draws_page()) {
                        let done = std::mem::replace(
                            &mut encoder,
                            self.gpu
                                .device
                                .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") }),
                        );

                        self.gpu.queue.submit([done.finish()]);
                        for (_, layer) in &self.map.map.layers {
                            layer.draw_page((&self.gpu.device, &self.gpu.queue), view);
                        }
                    }
                }
                // Copied for what is under a screen point (`surface`), read back a frame or two later
                Id::DepthCopy => {
                    if let Some(drawn) = node(id) {
                        self.encode_off_frame_node(&mut encoder, &encode, parts.as_mut(), drawn);
                    }
                }
                // The frame's pass and after it: the second walk's
                other => debug_assert!(false, "{other:?} before the frame's pass"),
            }
        }

        let mut pass = FramePass {
            pass: None,
            encoder: &mut encoder,
            begin: &begin,
            first: true,
            parts,
            clear: &self.stencil_clear,
            stencil: StencilUse::default(),
        };
        let views = std::iter::once((view, &self.view_binding.view))
            .chain(worlds.iter().zip(&self.copy_views))
            .collect::<Vec<_>>();
        let per_world = views
            .iter()
            .map(|&(view, group)| Encode {
                view,
                view_group: &group.group,
                view_uniforms: &group.uniforms,
                ..encode
            })
            .collect::<Vec<_>>();

        // The steps of the frame's pass's part `id` in the walk's order (the steps': `placeholders`), each laid as the
        // walk says (its copies, its columns); a layer once, whatever its lists (its stages off the frame before its
        // own: `Layer::scene_stages`)
        let steps_in = |id: Id| -> Vec<(Step, isard_graphic_engine::renderer::graph::Layering)> {
            let name = isard_graphic_engine::renderer::graph::FRAME
                .iter()
                .find(|node| node.id == id)
                .map(|node| node.name);
            let mut steps: Vec<_> = walked
                .iter()
                .flat_map(|drawn| &drawn.parts)
                .filter(|part| {
                    Some(part.node) == name && part.pass == isard_graphic_engine::renderer::draw::Pass::Color
                })
                .flat_map(|part| &part.lists)
                .filter_map(|l| {
                    let step = match l.resources.backend() {
                        Some(n) => Some(Step::Layer(n as usize)),
                        // A layer's own list: drawn by its hooks too (its copies, its columns, its timing); the
                        // ground's
                        None => self
                            .layer_of_list(l.list)
                            .map(Step::Layer)
                            .or_else(|| ground_of_list(&placeholders, l.list).map(Step::Rasters)),
                    };

                    step.map(|step| (step, l.layering))
                })
                .collect();

            steps.dedup_by(|a, b| matches!((&a.0, &b.0), (Step::Layer(x), Step::Layer(y)) if x == y));
            steps
        };

        for &id in &ORDER[at..] {
            match id {
                Id::Frame => {
                    pass.part(Part::Backdrop);
                    // The backdrop's list, first of the frame's (the walk's)
                    if let Some(drawn) = node(Id::Frame) {
                        let backdrop = drawn
                            .parts
                            .iter()
                            .flat_map(|part| &part.lists)
                            .find(|l| std::ptr::eq(l.list, self.backdrop.draws.list()));

                        if let Some(&isard_graphic_engine::renderer::graph::Listed { list, resources, .. }) = backdrop {
                            crate::layer::encode_list(&mut pass, (list, resources), &encode);
                        }
                    }
                    // The raster layers' polar caps over the sphere, in the layers' order
                    if self.backdrop.draws.draws_sphere() {
                        for (_, slot) in &self.map.map.layers {
                            if let Some(source) = as_raster(&**slot)
                                && let Some(caps) = source.caps()
                            {
                                let over = caps.drawn.over(self.backdrop.draws.globe_uniforms());

                                crate::layer::encode_list(&mut pass, (caps.drawn.list(), &over), &encode);
                            }
                        }
                    }
                    // Each step on every copy before the next: the ground of a copy under the layers of the others
                    for (step, layering) in &steps_in(Id::Frame) {
                        for (copy, encode) in per_world.iter().enumerate() {
                            if copy > 0 && !layering.repeats {
                                continue;
                            }

                            match step {
                                Step::Rasters(draw) => {
                                    let Some(list) = ground_list(&placeholders, *draw) else {
                                        continue;
                                    };
                                    pass.part(Part::Ground);
                                    crate::layer::encode_list(&mut pass, (list, &self.map.map.ground), encode);
                                }
                                Step::Layer(i) => {
                                    let Some((id, layer)) = self.map.map.layers.get(*i) else {
                                        continue;
                                    };

                                    pass.part(Part::Layer(*id));
                                    self.in_columns(&mut pass, layering.columns, |pass| layer.encode(pass, encode));
                                }
                            }
                        }
                    }
                }
                Id::Shadows => {
                    // The scene's list, by the generic path
                    if let Some(scene) = &self.scene {
                        let shadows = scene.shadows();

                        pass.part(Part::Shadows);
                        crate::layer::encode_list(&mut pass, (shadows.list(), shadows), &encode);
                    }
                }
                // Each in its columns of the swipe, as the layer itself
                Id::Lights => {
                    // The walk's part of the lights (the layers' placeholders in their order), at night
                    let lights = node(Id::Lights)
                        .into_iter()
                        .flat_map(|drawn| &drawn.parts)
                        .filter(|part| part.pass == isard_graphic_engine::renderer::draw::Pass::Lights)
                        .flat_map(|part| &part.lists);

                    if let Some(scene) = self.scene.as_ref().filter(|scene| scene.night() > 0.0) {
                        for l in lights {
                            let index = l
                                .resources
                                .backend()
                                .map(|i| i as usize)
                                .or_else(|| self.layer_of_list(l.list));

                            if let Some((_, layer)) = index.and_then(|i| self.map.map.layers.get(i)) {
                                self.in_columns(&mut pass, l.layering.columns, |pass| {
                                    layer.encode_lights(pass.render(), &encode, scene.night());
                                });
                            }
                        }
                    }
                }
                // With a sun, the labels last (the walk's): the shadows and the night darkened all the rest, under them
                Id::AboveShadows => {
                    for (step, layering) in &steps_in(Id::AboveShadows) {
                        let Step::Layer(i) = step else {
                            continue;
                        };
                        let Some((id, layer)) = self.map.map.layers.get(*i) else {
                            continue;
                        };

                        for (copy, encode) in per_world.iter().enumerate() {
                            if copy == 0 || layering.repeats {
                                pass.part(Part::Layer(*id));
                                self.in_columns(&mut pass, layering.columns, |pass| layer.encode(pass, encode));
                            }
                        }
                    }
                }
                // The quads' images, behind what stands before them; the outlines (the lines of sight); a panorama's
                // images over the scene, the projectors' images, then what can be seen from the viewshed's observers,
                // over everything
                Id::Overlays => {
                    // The walk's parts laid over the scene: the images on quads, the outlines, the panoramas'
                    // images, the projectors'
                    let overlays = node_name(Id::Overlays);
                    let images: Vec<&isard_graphic_engine::renderer::graph::Part<'_, View>> = node(Id::Frame)
                        .into_iter()
                        .flat_map(|drawn| &drawn.parts)
                        .filter(|part| Some(part.node) == overlays)
                        .collect();
                    let draw_images = |pass: &mut _, lists: &[isard_graphic_engine::renderer::graph::Listed<'_>]| {
                        for l in lists {
                            crate::layer::encode_list(pass, (l.list, l.resources), &encode);
                        }
                    };

                    if let Some(quads) = images.first().filter(|part| !part.lists.is_empty()) {
                        pass.part(Part::Projectors);
                        draw_images(&mut pass, &quads.lists);
                    }
                    if let Some(outlines) = images.get(1).filter(|part| !part.lists.is_empty()) {
                        pass.part(Part::Viewshed);
                        draw_images(&mut pass, &outlines.lists);
                    }
                    if let Some(panoramas) = images.get(2).filter(|part| !part.lists.is_empty()) {
                        pass.part(Part::Panorama);
                        draw_images(&mut pass, &panoramas.lists);
                    }
                    if let Some(projected) = images.get(3).filter(|part| !part.lists.is_empty()) {
                        pass.part(Part::Projectors);
                        draw_images(&mut pass, &projected.lists);
                    }
                    if let Some(tints) = images.get(4).filter(|part| !part.lists.is_empty()) {
                        pass.part(Part::Viewshed);
                        draw_images(&mut pass, &tints.lists);
                    }
                }
                // The features' ids the effects read: drawn by them, first (`effects::encode_ids`)
                Id::Ids => {}
                Id::Effects => {
                    if self.effects.frame_view().is_some() {
                        let (encoder, timestamps) = pass.standalone(Part::Effects);
                        let ids_views: Vec<View> =
                            std::iter::once(view.clone()).chain(worlds.iter().cloned()).collect();

                        self.effects.encode(
                            &self.shared.memory,
                            encoder,
                            canvas,
                            (view, &self.view_binding.view.group),
                            self.scene_depth
                                .as_ref()
                                .zip(self.targets.camera())
                                .map(|(d, (image, _))| (&d.color, image)),
                            (now / 1000.0, self.pixel_ratio),
                            timestamps.as_ref(),
                            |pass| self.encode_pick_layers(pass, &ids_views, (&self.effect_slots, true)),
                        );
                    }
                }
                // Before the frame's pass: the first walk's; the picking pass's, not the frame's
                other => debug_assert!(false, "{other:?} in the frame's pass"),
            }
        }

        let parts = pass.finish();
        let read = self
            .timing
            .as_ref()
            .zip(parts)
            .and_then(|(timing, parts)| timing.finish(&self.gpu.device, &mut encoder, (self.map.map.frame, parts)));

        // The reads asked of the memory this frame, copied after what it draws, mapped once sent
        self.shared.memory.encode_reads(&mut encoder);
        self.gpu.queue.submit([encoder.finish()]);
        self.shared.memory.map_reads();
        if let (Some(timing), Some(buffer)) = (&self.timing, &read) {
            timing.map(buffer);
        }
        if let Some(frame) = frame {
            frame.present(&self.gpu.queue);
        }
    }
}

impl Engine {
    /// The page's effects over the frame: the frame drawn into a texture of their own while one draws; the pickable
    /// layers' views and ids for those reading the features' ids
    fn prepare_effects(&mut self, view: &View) {
        let size = self.gpu.size();

        self.effects.prepare(&self.shared.memory, size, self.gpu.config.format);
        self.effect_slots = if self.effects.wants_ids() {
            self.map.map.pick_slots(None, true).unwrap_or_default()
        } else {
            Vec::new()
        };
        if self.effect_slots.is_empty() {
            return;
        }

        let views: Vec<View> = std::iter::once(view.clone())
            .chain(view.copies().into_iter().map(|copy| view.copy(copy)))
            .collect();
        let ids: Vec<u32> = self.effect_slots.iter().map(|&(id, _)| id).collect();

        self.write_pick_views(&views, ids.len());
        self.effects.set_layers(&self.shared.memory, &ids);
    }

    /// Runs `encode` in the columns of the canvas of layer `id` if it is a layer of the swipe (a scissor), else over
    /// all of it
    fn in_columns(&self, pass: &mut FramePass<'_>, columns: Option<[f32; 2]>, encode: impl FnOnce(&mut FramePass<'_>)) {
        let Some([from, to]) = columns else {
            encode(pass);
            return;
        };
        let (width, height) = self.gpu.size();
        let from = (from.max(0.0) as u32).min(width);
        let to = (to.max(0.0) as u32).clamp(from, width);

        pass.render().set_scissor_rect(from, 0, to - from, height);
        encode(pass);
        pass.render().set_scissor_rect(0, 0, width, height);
    }

    /// The frame graph's targets at the canvas's `size` (`isard_graphic_engine::renderer::frame::Targets`): the sun's map with a sun, the
    /// camera's depth when `camera` (its readers: the shadows, the layers hidden behind the buildings, the analyses)
    fn prepare_targets(&mut self, size: (u32, u32), (camera, ground): (bool, bool)) {
        self.targets
            .prepare(&self.shared.memory, size, (self.sun_view.is_some(), camera, false))
            .and_then(|()| self.targets.prepare_ground(&self.shared.memory, size, ground))
            .unwrap_or_else(|e| unreachable!("the frame's targets within the device's textures: {e}"));
        self.scene_depth = self
            .targets
            .camera()
            .map(|images| scene::SceneDepth::of(&self.shared.memory, images));
        self.ground_depth = self
            .targets
            .ground()
            .map(|images| scene::SceneDepth::of(&self.shared.memory, images));
    }

    /// The frame's `steps` as the frame graph walks them, in their order: a group of raster layers by its list (`Ground::list`,
    /// `view` choosing its indices: in the frame, its relief in the depths), a layer by its index in the scene's place
    /// (`Placeholder`), its hooks drawing it (its solid surfaces' depth, the frame, its lights at night); a layer
    /// drawing from its scene list alone (`Layer::scene_draws`) has its list there instead (`Walked::Layer`)
    fn placeholders(&self, steps: &[Step], view: &View) -> Vec<Walked> {
        use isard_graphic_engine::renderer::draw::{Pass, Passes, Placeholder};

        let layer = Passes::NONE.with(Pass::Depth).with(Pass::Color).with(Pass::Lights);

        steps
            .iter()
            .filter_map(|step| match *step {
                Step::Rasters(draw) => Some(Walked::Ground(
                    draw,
                    self.map
                        .map
                        .ground
                        .list(draw, &isard_map::ground::tiles::ground_view(view)),
                )),
                Step::Layer(i) => match self.map.map.layers.get(i) {
                    Some((_, l)) if l.scene_draws().is_some() => Some(Walked::Layer(i)),
                    Some((_, _)) => Some(Walked::Part(Placeholder::new(i as u32, layer))),
                    _ => None,
                },
            })
            .collect()
    }

    /// The scene's lists of `walked` (`placeholders`): a placeholder's, the ground's, or a layer's own
    /// (`Layer::scene_draws`) after its stages off the frame (`Layer::scene_stages`)
    fn scene_lists<'a>(&'a self, walked: &'a [Walked]) -> isard_graphic_engine::renderer::frame::Lists<'a> {
        use isard_graphic_engine::renderer::graph::{Layering, Listed};

        // How a layer is laid in the frame: on the copies of the world, above the shadows, in its columns of the swipe
        let layering = |i: usize| match self.map.map.layers.get(i) {
            Some((id, layer)) => Layering {
                repeats: layer.repeats(),
                above_shadows: layer.above_shadows(),
                columns: swipe_columns(self.swipe.as_ref(), *id, self.pixel_ratio),
            },
            _ => Layering::PLAIN,
        };
        let laid = |lists: Vec<(
            &'a isard_graphic_engine::renderer::draw::DrawList,
            &'a dyn isard_graphic_engine::renderer::draw::Resources,
        )>,
                    i: usize| {
            let layering = layering(i);

            lists
                .into_iter()
                .map(move |(list, resources)| Listed {
                    list,
                    resources,
                    layering,
                })
                .collect::<Vec<_>>()
        };

        walked
            .iter()
            .flat_map(|w| match w {
                // A layer drawing with hooks of its own: its stages off the frame first (a vector layer's pixels over
                // the relief)
                Walked::Part(p) => {
                    let i =
                        isard_graphic_engine::renderer::draw::Resources::backend(p).map_or(usize::MAX, |i| i as usize);
                    let mut lists = match self.map.map.layers.get(i) {
                        Some((_, layer)) => layer.scene_stages(),
                        _ => Vec::new(),
                    };

                    lists.push((&p.list, p as &dyn isard_graphic_engine::renderer::draw::Resources));
                    laid(lists, i)
                }
                // A draw of the ground: its pages composed off the frame first
                Walked::Ground(k, list) => self
                    .map
                    .map
                    .ground
                    .compositions(*k)
                    .into_iter()
                    .chain(std::iter::once((
                        list,
                        &self.map.map.ground as &dyn isard_graphic_engine::renderer::draw::Resources,
                    )))
                    .map(Into::into)
                    .collect(),
                Walked::Layer(i) => match self.map.map.layers.get(*i) {
                    Some((_, layer)) => {
                        let mut lists = layer.scene_stages();

                        lists.extend(layer.scene_draws());
                        laid(lists, *i)
                    }
                    _ => Vec::new(),
                },
            })
            .collect()
    }

    /// The layer whose own list `list` is (`Layer::scene_draws`), by its index
    fn layer_of_list(&self, list: &isard_graphic_engine::renderer::draw::DrawList) -> Option<usize> {
        self.map.map.layers.iter().position(|(_, layer)| {
            layer.scene_draws().is_some_and(|(own, _)| std::ptr::eq(own, list))
                || layer.scene_stages().iter().any(|(own, _)| std::ptr::eq(*own, list))
        })
    }

    /// The layers' dispatches of the frame (`Layer::scene_dispatches`) in one compute pass, timed as the first's part,
    /// walked by the renderer (`encode_dispatches`), their kernels made the first time
    fn encode_dispatches(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        encode: &Encode,
        parts: Option<&mut timing::FrameParts>,
    ) {
        let (ids, lists): (Vec<u32>, Vec<_>) = self
            .map
            .map
            .layers
            .iter()
            .filter_map(|(id, layer)| layer.scene_dispatches().map(|list| (*id, list)))
            .filter(|(_, (list, _))| !list.is_empty())
            .unzip();
        let Some(&first) = ids.first() else {
            return;
        };
        let shared = &self.shared;
        let mut kernels = shared.kernels.borrow_mut();

        // A kernel wgpu does not make: reported by the device's handler, its dispatches left out
        let _made = kernels.make(&shared.backend, &lists, encode.clipped);

        let mut times = timing::PassTimes::new(parts, first);
        let mut commands = WgpuCommands::new(encoder, (&shared.memory, &shared.backend));

        commands.time_next(times.render());
        // A compute pass always begins on wgpu
        let _dispatched = commands.compute(|pass| {
            isard_graphic_engine::renderer::encode::encode_dispatches(
                pass,
                &lists,
                (&kernels, encode.clipped, encode.view_uniforms),
            );
        });
    }

    /// An off-frame node of the frame graph (`isard_graphic_engine::renderer::frame::walk`): a layer's own list drawn into its targets
    /// (`Resources::offscreen`: a point cloud's lit points), cleared, kept for the frame's pass to lay over
    fn encode_off_frame_node(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        encode: &Encode,
        parts: Option<&mut timing::FrameParts>,
        drawn: &isard_graphic_engine::renderer::graph::Drawn<'_, View>,
    ) {
        let Some(target) = &drawn.target else {
            return;
        };
        // Timed as its layer's part
        let id = drawn
            .parts
            .iter()
            .flat_map(|part| &part.lists)
            .find_map(|l| self.layer_of_list(l.list))
            .and_then(|i| self.map.map.layers.get(i))
            .map(|(id, _)| *id);
        let mut times = timing::PassTimes::new(parts, id.unwrap_or(u32::MAX));
        let mut commands = WgpuCommands::new(encoder, (&self.shared.memory, &self.shared.backend));
        // From its list's own view (a page of the ground, seen from above), else the camera's
        let own_view = drawn
            .parts
            .iter()
            .flat_map(|part| &part.lists)
            .find_map(|l| l.resources.offscreen_view(l.list));
        let views = isard_graphic_engine::renderer::encode::NodeViews {
            view: own_view.unwrap_or(encode.view_uniforms),
            picks: &[],
            copies: &[],
        };

        commands.time_next(times.render());
        // A target freed this frame: nothing drawn into it
        let _drawn = commands.pass(&target.pass(), |pass| {
            crate::render::draw::encode_node(pass, drawn, views, &self.shared);
        });
    }

    /// A depth node of the frame graph (`isard_graphic_engine::renderer::frame::walk`: the sun's map when `from_sun`, the camera's
    /// depth) drawn into its targets: each of its lists a placeholder of the backend's (the relief's ground, a layer's
    /// solid surfaces: `Layer::encode_depth`), or a list of the scene's drawn from its draws
    fn encode_depth_node(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        encode: &Encode,
        mut parts: Option<&mut timing::FrameParts>,
        (drawn, from_sun): (&isard_graphic_engine::renderer::graph::Drawn<'_, View>, bool),
    ) {
        let Some(target) = &drawn.target else {
            return;
        };
        let mut commands = WgpuCommands::new(encoder, (&self.shared.memory, &self.shared.backend));

        commands.time_next(parts.as_mut().and_then(|p| p.next(Part::Shadows)));
        let encode = match (from_sun, &self.scene) {
            (true, Some(scene)) => Encode {
                view: drawn.view,
                view_group: &scene.sun_view().group,
                view_uniforms: &scene.sun_view().uniforms,
                ..*encode
            },
            _ => *encode,
        };
        // A target freed this frame: nothing drawn into it
        let _drawn = commands.pass(&target.pass(), |pass| {
            self.encode_depth_lists(pass.raw(), drawn, &encode);
        });
    }

    /// Records a walk's node of the solid scene's depth drawn from a point (a projector's, a face of a viewshed's
    /// cube): its lists (the relief round those points, the layers' solid surfaces) drawn from its view, written in
    /// `group`, into its target; timed as `part`
    pub(super) fn encode_depth_from_point(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        encode: &Encode,
        (parts, part): (Option<&mut timing::FrameParts>, Part),
        (drawn, group): (
            &isard_graphic_engine::renderer::graph::Drawn<'_, View>,
            &crate::render::shared::view::ViewGroup,
        ),
    ) {
        let Some(target) = &drawn.target else {
            return;
        };
        let mut commands = WgpuCommands::new(encoder, (&self.shared.memory, &self.shared.backend));
        let encode = Encode {
            view: drawn.view,
            view_group: &group.group,
            view_uniforms: &group.uniforms,
            // The scene as it stands (`NO_CLIP`)
            clipped: false,
            ..*encode
        };

        commands.time_next(parts.and_then(|parts| parts.next(part)));
        // A target freed this frame: nothing drawn into it
        let _drawn = commands.pass(&target.pass(), |pass| {
            self.encode_depth_lists(pass.raw(), drawn, &encode);
        });
    }

    /// Records the viewshed's nodes of the walk, in its order: each face of an observer's cube (the solid scene's depth
    /// from its view, the faces' groups in turn), then the observer's comparison into the accumulation, drawn from its
    /// list as any list of the scene
    fn encode_viewshed<'a>(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        encode: &Encode,
        mut parts: Option<&mut timing::FrameParts>,
        nodes: impl Iterator<Item = &'a isard_graphic_engine::renderer::graph::Drawn<'a, View>>,
    ) {
        let mut face_groups = self.viewshed_views.iter();

        for drawn in nodes {
            let is_face = drawn
                .parts
                .iter()
                .all(|part| part.pass == isard_graphic_engine::renderer::draw::Pass::Depth);

            if is_face {
                if let Some(group) = face_groups.next() {
                    self.encode_depth_from_point(
                        encoder,
                        encode,
                        (parts.as_deref_mut(), Part::Viewshed),
                        (drawn, group),
                    );
                }
                continue;
            }

            let Some(target) = &drawn.target else {
                continue;
            };
            let mut commands = WgpuCommands::new(encoder, (&self.shared.memory, &self.shared.backend));
            let views = isard_graphic_engine::renderer::encode::NodeViews {
                view: encode.view_uniforms,
                picks: &[],
                copies: &[],
            };

            commands.time_next(parts.as_deref_mut().and_then(|parts| parts.next(Part::Viewshed)));
            // A target freed this frame: nothing drawn into it
            let _drawn = commands.pass(&target.pass(), |pass| {
                crate::render::draw::encode_node(pass, drawn, views, &self.shared);
            });
        }
    }

    /// Records the lists of a depth node of the walk (the sun's map, the camera's depth, a projector's) seen with
    /// `encode`'s view: each a placeholder of the backend's (a layer's solid surfaces: `Layer::encode_depth`) or a list
    /// of the scene's drawn from its draws (the relief's)
    pub(super) fn encode_depth_lists(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        drawn: &isard_graphic_engine::renderer::graph::Drawn<'_, View>,
        encode: &Encode,
    ) {
        let mut stencil = StencilUse::default();
        // One sample a pixel, its depth packed in a color, as its materials' pipelines (`Pass::Depth`)
        let clear = self.depth_stencil_clear.get_or_init(|| {
            crate::render::stencil_clear(&self.gpu.device, (isard_rhi::wgpu::memory::SCENE_DEPTH_FORMAT, 1))
        });

        for part in &drawn.parts {
            for &isard_graphic_engine::renderer::graph::Listed { list, resources, .. } in &part.lists {
                if let Some(i) = resources.backend() {
                    if let Some((_, layer)) = self.map.map.layers.get(i as usize) {
                        layer.encode_depth(pass, encode);
                    }
                } else {
                    let into = crate::render::draw::Encoder {
                        pass: &mut *pass,
                        stencil: &mut stencil,
                        clear: Some(clear),
                        size: encode.size,
                    };

                    crate::render::draw::encode(into, (list, resources), part.pass, encode);
                }
            }
        }
    }

    /// Records the solid scene's depth seen with `encode`'s view into a scene's depth (the sun's map, the camera's, a
    /// probe's, a viewshed's cube): of the relief and the layers' solid surfaces (`Layer::encode_depth`), what `solid`
    /// says
    pub(super) fn encode_solid_depth(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode, solid: Solid) {
        if !matches!(solid, Solid::Floor | Solid::Layers) && self.map.map.terrain.is_some() {
            let around = solid == Solid::Relief;

            // The ground is not cut by a clipping volume (it cuts the 3D layers): its depth neither, a hill seen hiding what
            // lies behind it
            let uncut = Encode {
                clipped: false,
                ..*encode
            };
            let relief = self.map.map.ground.relief_list(around);
            let into = crate::render::draw::Encoder {
                pass: &mut *pass,
                stencil: &mut isard_graphic_engine::renderer::encode::StencilUse::default(),
                clear: None,
                size: encode.size,
            };

            crate::render::draw::encode(
                into,
                (&relief, &self.map.map.ground),
                isard_graphic_engine::renderer::draw::Pass::Depth,
                &uncut,
            );
        }
        for (_, layer) in &self.map.map.layers {
            if match solid {
                Solid::All | Solid::Layers => true,
                Solid::Floor => layer.carries_ground(),
                Solid::Relief => false,
            } {
                layer.encode_depth(pass, encode);
            }
        }
    }
}

/// What of the solid scene a depth is drawn of (`Engine::encode_solid_depth`): the engine's
pub(super) use isard_analysis::visibility::probe::Solid;

/// The frame's render pass and what its layers did with its stencil (`StencilUse`, kept between them). A layer
/// counting in the stencil (a shadow volume) gets it cleared by a triangle over the screen (`clear`) if a layer before
/// left values there: the pass is not begun again, its samples are not kept
pub struct FramePass<'a> {
    /// The pass under way; None before the first or between two timed parts
    pass: Option<wgpu::RenderPass<'static>>,
    encoder: &'a mut wgpu::CommandEncoder,
    /// Begins a pass: the first clearing the frame, the next loading it; with its timestamps
    begin: &'a dyn Fn(
        &mut wgpu::CommandEncoder,
        bool,
        Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) -> wgpu::RenderPass<'static>,
    first: bool,
    /// Timed: the parts drawn, a pass each (`part`)
    parts: Option<timing::FrameParts<'a>>,
    /// Draws 0 into the stencil over the screen (`render::stencil_clear`)
    clear: &'a wgpu::RenderPipeline,
    stencil: StencilUse,
}

impl<'a> FramePass<'a> {
    /// The pass to record into
    pub fn render(&mut self) -> &mut wgpu::RenderPass<'static> {
        let first = std::mem::replace(&mut self.first, false);

        self.pass.get_or_insert_with(|| (self.begin)(self.encoder, first, None))
    }

    /// The draws of a new part of the frame: timed, in a pass of its own (its stencil clear)
    pub(super) fn part(&mut self, part: Part) {
        let Some(parts) = &mut self.parts else {
            return;
        };

        self.pass = None;
        self.stencil = StencilUse::default();

        let first = std::mem::replace(&mut self.first, false);

        self.pass = Some((self.begin)(self.encoder, first, parts.next(part)));
    }

    /// Ends the frame's pass for passes of its own after it (`part`, timed if the frame is): its encoder and timestamps
    pub(super) fn standalone(
        &mut self,
        part: Part,
    ) -> (&mut wgpu::CommandEncoder, Option<wgpu::RenderPassTimestampWrites<'a>>) {
        self.pass = None;

        (self.encoder, self.parts.as_mut().and_then(|p| p.next(part)))
    }

    /// Ends the frame's pass: the parts timed, if timed
    pub(super) fn finish(mut self) -> Option<Vec<Part>> {
        self.pass = None;

        self.parts.take().map(|p| p.parts)
    }

    /// The pass to record a layer's list into, the frame's stencil and the pipeline clearing it
    pub fn parts(
        &mut self,
    ) -> (
        &mut wgpu::RenderPass<'static>,
        &mut StencilUse,
        &'a wgpu::RenderPipeline,
    ) {
        let clear = self.clear;
        let first = std::mem::replace(&mut self.first, false);
        let pass = self.pass.get_or_insert_with(|| (self.begin)(self.encoder, first, None));

        (pass, &mut self.stencil, clear)
    }
}

/// The columns of the canvas layer `id` shows in if it is a layer of the swipe (device pixels from the left), None
/// for the others
fn swipe_columns(swipe: Option<&super::Swipe>, id: u32, pixel_ratio: f64) -> Option<[f32; 2]> {
    let swipe = swipe?;
    let x = (swipe.x * pixel_ratio) as f32;
    let right = if swipe.layers.contains(&id) {
        swipe.right
    } else if swipe.others.contains(&id) {
        !swipe.right
    } else {
        return None;
    };

    Some(if right { [x, 1e9] } else { [-1e9, x] })
}

/// The draw in the raster pass whose list `list` is, among the walked (`Walked::Ground`)
fn ground_of_list(walked: &[Walked], list: &isard_graphic_engine::renderer::draw::DrawList) -> Option<usize> {
    walked.iter().find_map(|w| match w {
        Walked::Ground(draw, own) if std::ptr::eq(own, list) => Some(*draw),
        _ => None,
    })
}

/// The list of draw `draw` in the raster pass, among the walked
fn ground_list(walked: &[Walked], draw: usize) -> Option<&isard_graphic_engine::renderer::draw::DrawList> {
    walked.iter().find_map(|w| match w {
        Walked::Ground(k, list) if *k == draw => Some(list),
        _ => None,
    })
}

/// The map of this frame (`isard_map::map::Map`), its relief a raster layer of the page
type Map = isard_map::map::Map<dyn Layer, crate::render::layers::raster::RasterLayer>;

/// What the map's preparation asks of the engine (`isard_map::map::update::FrameHooks`): the labels placed, a layer prepared
/// with the engine's frame, a raster source's polar caps, the columns of the swipe, the atmosphere's fog
struct Hooks<'a, 'b> {
    engine: &'a mut Engine,
    inputs: &'a FrameInputs<'b>,
    placing: Placing,
}

impl isard_map::map::update::FrameHooks<dyn Layer, RasterLayer> for Hooks<'_, '_> {
    fn redraw(&self) {
        (self.engine.redraw)();
    }

    fn place_labels(&mut self, map: &Map, layers: &mut isard_layers::layered_map::Layers<dyn Layer>) {
        self.engine.place_labels(map, layers, (self.inputs, self.placing));
    }

    fn prepare_layer(&mut self, map: &Map, layer: &mut dyn Layer, drape: Option<SourcePages<'_>>) -> bool {
        layer.prepare(&Frame {
            drape,
            ..self.engine.frame_state(map, self.inputs)
        })
    }

    fn prepare_source(&mut self, source: &mut dyn Layer) {
        if let Some(source) = isard_layers::xyz::layer::as_raster_mut(source) {
            let source: &mut RasterLayer = source;

            source.prepare_caps(&self.engine.shared.memory, self.inputs.frame.view, &self.engine.redraw);
        }
    }

    fn columns(&self, id: u32) -> [f32; 2] {
        swipe_columns(self.engine.swipe.as_ref(), id, self.engine.pixel_ratio).unwrap_or(UNCLIPPED)
    }

    fn fog(&self, view: &View) -> Option<([f32; 3], [f32; 2])> {
        self.engine.backdrop.atmosphere.map(|a| a.fog(view))
    }
}

/// The name of the frame graph's node `id` (`isard_graphic_engine::renderer::graph::FRAME`), as its parts carry it
fn node_name(id: Id) -> Option<&'static str> {
    isard_graphic_engine::renderer::graph::FRAME
        .iter()
        .find(|node| node.id == id)
        .map(|node| node.name)
}

impl Engine {
    /// The camera's depth copied this frame (`isard_graphic_engine::renderer::depth_copy`) while the frame draws it (its targets
    /// prepared): its list and its read back made when due, a frame asked for when the camera may stop meanwhile;
    /// without the camera's depth, the last copy forgotten
    fn prepare_depth_copy(&mut self, view: &View, (now, moving): (f64, bool)) {
        use isard_graphic_engine::renderer::depth_copy::{DepthCopy, Due};

        let Some(depth) = self.targets.camera_depth() else {
            if let Some(copy) = self.depth_copy.get_mut() {
                copy.forget();
            }
            return;
        };
        let memory = &self.shared.memory;
        let copy = self.depth_copy.get_mut().get_or_insert_with(|| DepthCopy::new(memory));

        match copy.prepare(
            memory,
            (depth, self.gpu.size()),
            (view, self.pixel_ratio),
            (now, moving),
        ) {
            Ok(Due::Later(ms)) => {
                let redraw = self.redraw.clone();

                isard_system::platform::spawn(async move {
                    isard_system::platform::sleep(ms).await;
                    redraw();
                });
            }
            // A copy's pipelines made as it is first drawn (`render::draw`)
            Ok(Due::Copy | Due::No) | Err(_) => {}
        }
    }
}
