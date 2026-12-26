//! The frame loop: the backdrop, the ground (consecutive raster layers composited over the relief) and the layers
//! over it, bottom to top.
//! Prepared first (the tiles loaded and uploaded, the draws recorded), then the buffers written, then encoded in one
//! pass.

use super::{Engine, as_raster, as_raster_mut, scene};
use crate::layer::{Encode, Frame, OwnLayer, own, own_mut};
use crate::render::layers::raster::RasterLayer;
use isard_graphic_engine::renderer::draw::Pass;
use isard_graphic_engine::renderer::effects::EffectFrame;
use isard_graphic_engine::renderer::encode::{HostParts, takes_ordinal};
use isard_graphic_engine::renderer::frame::{LayerFrame, takes_part_in};
use isard_graphic_engine::renderer::graph::{Counted, Drawn, Id, Listed};
use isard_graphic_engine::renderer::pages::SourcePages;
use isard_graphic_engine::streaming::budgets::Memory;
use isard_layers::layered_map::frame_scene::{Listing, page_nodes};
use isard_layers::lidar::layer::{PointCloudLayer as Cloud, upload_next_node};
use isard_layers::vector_tiles::loading::labels::LabelImages;
use isard_layers::xyz::host::DecodedImage;
use isard_layers::xyz::layer::UNCLIPPED;
use isard_map::map::layer::Layer;
use isard_map::map::update::FrameInputs;
use isard_rhi::memory::Buffer;
use isard_rhi::wgpu::encode::WgpuPass;
use isard_rhi::wgpu::frame::Output;

use isard_map::camera::View;
use wasm_bindgen::prelude::*;

pub(in crate::engine) use isard_layers::labels::placing::Placing;

use isard_map::map::update::Step;

/// The page's frame in the renderer's order (`isard_graphic_engine::renderer::frame`), the camera's view drawn into the
/// canvas
impl isard_graphic_engine::renderer::frame::FrameSource for Engine {
    type Into<'a> = ();

    fn take_results(&mut self) {
        if let Some(copy) = self.map_view.depth_copy.get_mut() {
            copy.poll(&*self.shared.memory);
        }
        self.poll_probe();
        // The vector tiles and model files the native threads finished (the page hands its workers' over itself)
        let host = self.layer_host();

        self.map_view.map.vector_tiles.take_results(
            &mut self.map_view.map.map.layers,
            isard_system::platform::now(),
            &host,
        );
        // What the point clouds' tasks gave, taken in by their layers (the page hands its workers' over itself)
        isard_layers::lidar::layer::receive_all(&mut self.map_view.map.map.layers);
        #[cfg(not(target_arch = "wasm32"))]
        self.take_model_files();
    }

    fn apply_changes(&mut self) {
        self.map_view.map.map.frame += 1;
        // The flight under way at the frame's time: a frame asked for while it goes on
        if self.map_view.map.map.nav.advance_flight(isard_system::platform::now()) {
            (self.redraw)();
        }
        // The user's controls that go on by themselves: the wheel's eased zoom, the inertia, the street-level flight
        self.step_controls(isard_system::platform::now());
        // After the probes' answers: the top round the eye as fresh as it is
        self.follow_camera();
        self.map_view.map.map.nav.update_views();
    }

    fn stream(&mut self) -> Option<f64> {
        let view = self.map_view.map.map.nav.view.clone();
        let (now, moving) = self.camera_motion();

        self.place_things();

        self.stream_vector_tiles(&view, moving, now)
    }

    fn now(&self) -> f64 {
        isard_system::platform::now()
    }

    fn start_uploads(&mut self) -> f64 {
        self.map_view.map.map.start_uploads(isard_system::platform::now());
        self.map_view.map.map.uploads_until
    }

    fn upload_next(&mut self) -> bool {
        let host = self.layer_host();
        let map = &mut self.map_view.map;
        let gpu = &*self.shared.memory;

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

        self.map_view.map.map.atlases.upload(&*shared.memory)?;
        // The vector tiles' labels, joined again when their tiles drawn changed
        // The style layers' zoom ranges are judged by the map's zoom, not by their tiles'
        let zoom = self.map_view.map.map.nav.camera.zoom;
        let shown = self.map_view.map.vector_tiles.show_labels(
            &*shared.memory,
            &mut self.map_view.map.map.layers,
            (zoom, isard_system::platform::now()),
        );

        if let Err(error) = shown {
            isard_system::platform::warn(&format!("isard: the vector tiles' labels not shown: {error}"));
        }

        let view = self.map_view.map.map.nav.view.clone();
        let size = (
            (self.map_view.map.map.nav.camera.width * self.pixel_ratio).round() as u32,
            (self.map_view.map.map.nav.camera.height * self.pixel_ratio).round() as u32,
        );

        self.map_view.map.map.tiles_loading = self.render_view(&view, size, None, Placing::Camera);

        // The floor under the center not settled (asked, on its way back, measured while tiles loaded): the map not
        // idle until it is, the camera's height following it; a frame asked for once the tiles are all there (while
        // they load, those that arrive ask for theirs, a probe on its way back for its own)
        let floor_settled = self
            .map_view
            .probe
            .as_ref()
            .is_none_or(isard_analysis::visibility::probe::Probe::floor_settled);

        if !floor_settled && !self.map_view.map.map.tiles_loading {
            (self.redraw)();
        }

        Ok(self.map_view.map.map.tiles_loading || !floor_settled)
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
        let map = &mut self.map_view.map;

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
            self.wgpu.device.resize_frame((w, h));
        } else {
            self.wgpu.device.resize(w, h);
        }

        let (now, moving) = self.camera_motion();

        self.draw_compiled_effects();

        let (preload, relief_tops) = (
            self.map_view.map.map.nav.preload_view.clone(),
            self.map_view.map.map.nav.relief_tops.clone(),
        );

        // The vector tiles left past the frame's upload step (`FrameSource::upload_next`): a frame asked for them, as
        // the page draws a frame only when asked
        let tiles_waiting = self.map_view.map.vector_tiles.waiting();

        if tiles_waiting {
            (self.redraw)();
        }

        let flight = preload
            .as_ref()
            .map(|(generation, destination)| (*generation, destination));
        let loading = self.map_view.map.map.frame_loading(moving, flight, &relief_tops);
        // The frame the relief and the raster layers update in: the GPU's memory kept apart from the engine, which
        // changes while they do
        let shared = self.shared.clone();
        let inputs = FrameInputs {
            frame: &LayerFrame::of_view(&*shared.memory, view, now),
            loading: &loading,
        };

        self.map_view.map.map.nav.drawn = Some(view.clone());
        self.sun_view = self.scene.as_ref().map(|scene| scene.sun_camera(view));

        // With the shadows, for the labels hidden behind the buildings, and for what is under a screen point
        // (`surface`) once something solid stands on the ground
        let wants_depth = self.scene.is_some()
            || self.effects.wants_depth()
            || self.wants_viewshed()
            || self.imagery_wants_scene_depth()
            || self
                .map_view
                .map
                .map
                .layers
                .iter()
                .any(|(_, slot)| slot.wants_scene_depth() || slot.solid());

        // The relief's ground alone, for the fills' patterns over it
        let wants_ground = self.map_view.map.map.terrain.is_some()
            && self
                .map_view
                .map
                .map
                .layers
                .iter()
                .any(|(_, slot)| slot.wants_ground_depth(self.map_view.map.map.nav.camera.zoom));

        self.prepare_targets((w, h), (wants_depth, wants_ground));
        self.prepare_depth_copy(view, (now, moving));

        // The sky and the globe base, under everything; both lie as deep as the lowest ground under relief (a canyon
        // at the horizon shows the halo beyond, not the base)
        let depth = isard_layers::backdrop::depth(view, self.map_view.map.map.terrain.as_ref().map(|(_, e)| *e));

        self.map_view.backdrop.prepare(&*self.shared.memory, view, depth);

        // An immersive session's first eye selects the vector tiles its view wants (its second draws what the first
        // chose); the camera's view selected them in the frame's own step (`FrameSource::stream`)
        if placing == Placing::Eye {
            let wake = self.stream_vector_tiles(view, moving, now);

            self.wake_at(wake);
        }

        let models_loading = self.receive_models();
        let (steps, loading) = self.update_map(&inputs, placing);

        self.apply_masks();
        self.map_view.map.map.keep_to_budgets();

        self.raster_pass.upload(&mut self.map_view.map.map.ground, &self.shared);
        self.redraw_if_relief_arrived();
        if let (Some(scene), Some(sun), Some(depth), Some(map)) = (
            &mut self.scene,
            &self.sun_view,
            &self.scene_depth,
            self.map_view.targets.sun_map(),
        ) {
            let flat = self.map_view.map.map.terrain.is_none() && view.globe.factor <= 0.0;

            scene.prepare(&self.shared.memory, (view, sun), (depth.image, map, (w, h)), flat);
        }
        // What reads the camera's depth of the solid scene
        self.prepare_viewshed(view, (w, h), self.scene_depth.as_ref().map(|d| d.image));
        self.prepare_imagery(view, (w, h), self.scene_depth.as_ref().map(|d| d.image));
        self.prepare_sights(view, (w, h));
        self.draw_frame(view, &steps, now, into);
        for image in self.copied_images.drain(..) {
            DecodedImage::close(&image);
        }
        self.run_probe();
        // The images the frame copied into the pools, read now
        for (_, slot) in self.map_view.map.map.layers.iter_mut() {
            if let Some(source) = as_raster_mut(&mut **slot) {
                source.release_all();
            }
        }
        if let Some((terrain, _)) = &mut self.map_view.map.map.terrain {
            terrain.release_all();
        }
        // After the draw, the vector tiles' tasks started (as Cesium sends its requests)
        self.map_view
            .map
            .vector_tiles
            .dispatch_tasks(&self.map_view.map.map.layers);

        loading || tiles_waiting || models_loading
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
        isard_rhi::memory::Gpu::release(&*self.shared.memory);
    }

    /// Prepares the slots bottom to top: each layer over the ground on its own, consecutive raster layers in one
    /// composited draw over the relief, which is prepared before them and finished after. The steps to encode, and
    /// whether tiles are still loading
    fn update_map(&mut self, inputs: &FrameInputs<'_>, placing: Placing) -> (Vec<Step>, bool) {
        // The relief round a viewshed's observers and the projectors loaded, off the view too
        let (around, heights) = self.observed_relief(inputs.frame.view);
        // Out of the engine while it prepares: the hooks read it as given (`isard_map::map::update::FrameHooks`)
        let mut map = std::mem::take(&mut self.map_view.map);
        let prepared = map.map.update(
            inputs,
            (&around, heights),
            &mut Hooks {
                engine: self,
                inputs,
                placing,
            },
        );

        self.map_view.map = map;
        prepared
    }

    /// What a layer gets to prepare this frame
    fn frame_state<'a>(&'a self, map: &'a Map, inputs: &FrameInputs<'a>) -> Frame<'a> {
        let view = inputs.frame.view;

        Frame {
            device: &self.wgpu.device.device,
            queue: &self.wgpu.device.queue,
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
            fog: self.map_view.backdrop.atmosphere.map(|a| a.fog(view)),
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
            ground_image: self.ground_depth.as_ref().map(|d| d.image),
            scene_image: self.scene_depth.as_ref().map(|d| d.image),
            canvas: self.wgpu.device.size(),
            effect_ids: self.effects.wants_ids(),
        }
    }

    /// The raster layers' masks in the slots their tiles were just copied into
    fn apply_masks(&mut self) {
        for (_, slot) in self.map_view.map.map.layers.iter_mut() {
            if let Some(source) = as_raster_mut(&mut **slot) {
                source.prepare_mask(&*self.shared.memory);
            }
        }
    }

    /// Asks one more frame when relief came in during this one: the camera followed the relief before this frame's
    /// uploads, else that frame would stay, drawn from the former altitude. By the relief's generation, not by the
    /// altitude under the center: a settle moves the center (`Camera::settle_elevation`), the ground there differs on
    /// a slope, and a frame asked on that difference asked the next forever
    fn redraw_if_relief_arrived(&self) {
        if self
            .map_view
            .map
            .map
            .terrain
            .as_ref()
            .is_some_and(|(source, _)| self.map_view.map.map.nav.relief_changed(source.generation()))
        {
            (self.redraw)();
        }
    }

    /// Draws the frame with the renderer (`Renderer::draw`): its scene walked from its graph
    /// (`isard_graphic_engine::renderer::frame::walk`) after the raster layers' slots, which its passes read, into
    /// `into` or the canvas, then the page's effects over it. The pass's samples and depth are not kept past it
    /// (`isard_rhi::wgpu::frame`). The layers the page draws itself are drawn by it before the frame's pass, once what
    /// they read is sent (the scene's depth), then laid over the frame at their places (`OwnDraws`).
    /// `now`: the frame's time (ms), as the effects read it
    fn draw_frame(&self, view: &View, steps: &[Step], now: f64, into: Option<&wgpu::TextureView>) {
        let listings = self.listings(steps, view);
        // The view, then the copies of the world it reaches besides (`View::copies`): the ground and the layers drawn
        // again a world over, but those laying over the frame what they drew off it (`Layering::repeats`)
        let worlds: Vec<View> = view.copies().into_iter().map(|k| view.copy(k)).collect();
        let depth_copy = self.map_view.depth_copy.borrow();
        let observing = self.wants_viewshed() || self.projector_observers().next().is_some();
        let observed_relief = self.map_view.map.map.observed_relief(observing);
        let caps = self.caps_over();
        // The raster layers' polar caps over the sphere, after the backdrop, in the layers' order
        let layers = caps
            .iter()
            .map(|(list, over)| Listed {
                list,
                resources: over,
                // Laid as the backdrop: once, counted to it
                layering: self.map_view.backdrop.draws.listed().layering,
            })
            .collect();

        let mut scene = isard_graphic_engine::renderer::frame::Scene {
            view,
            backdrop: Some(self.map_view.backdrop.draws.listed()),
            layers,
            copies: &worlds,
            // The relief's ground: its groups' lists
            ground: listings
                .iter()
                .filter_map(|listing| match listing {
                    Listing::Ground(_, list) => Some(
                        (
                            list,
                            &self.map_view.map.map.ground as &dyn isard_graphic_engine::renderer::draw::Resources,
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
            analyses: self.map_view.map.analyses(),
            depth_copy: depth_copy
                .as_ref()
                .map(isard_graphic_engine::renderer::depth_copy::DepthCopy::listed),
            clip: self.map_view.map.clip_in(view),
            images: self.scene_images(observed_relief.as_ref()),
        };

        self.map_view.map.write_lists(
            &listings,
            |id| swipe_columns(self.swipe.as_ref(), id, self.pixel_ratio),
            &mut scene,
        );

        let effects = self.effect_draws(&scene.layers, view, now);
        let maskings = self.map_view.map.maskings();
        let mut nodes = page_nodes(&maskings, view);

        nodes.extend(isard_graphic_engine::renderer::frame::walk(
            &scene,
            &self.map_view.targets,
        ));

        // A pipeline wgpu does not make is the engine's own fault: its errors on the device are reported by wgpu
        if let Err(error) = self.draw_nodes((&nodes, &effects), (view, &worlds, &scene.clip), into) {
            panic!("a node of the frame: {error}");
        }
    }

    /// The page's effects drawn this frame, their uniforms written for `view` at `now` (ms); with one reading the
    /// features' ids, the layers' ids by their ordinal there: the lists of `layers` drawing colors in the picking pass,
    /// in the walk's order
    fn effect_draws(
        &self,
        layers: &[Listed<'_>],
        view: &View,
        now: f64,
    ) -> Vec<isard_graphic_engine::renderer::effects::EffectDraw<'_>> {
        let memory = &*self.shared.memory;

        if self.effects.wants_ids() {
            let ids: Vec<u32> = layers
                .iter()
                .filter(|listed| takes_part_in(listed, Pass::Pick) && takes_ordinal(listed))
                // A layer's list and the placeholder of one the engine draws itself are counted to their layer
                .filter_map(|listed| match listed.layering.counted {
                    Counted::Layer(id) => Some(id),
                    Counted::Backdrop | Counted::Ground => None,
                })
                .collect();

            self.effects.set_layers(memory, &ids);
        }

        let read = (self.map_view.targets.camera_depth(), self.map_view.targets.ids());

        self.effects.prepare(
            memory,
            &EffectFrame {
                inverse: &view.inverse,
                vertical: view.vertical,
                size: self.wgpu.device.size(),
                time: now / 1000.0,
                pixel_ratio: self.pixel_ratio,
            },
            read,
        );

        self.effects.draws(read)
    }

    /// Draws `nodes` then `effects` with the renderer into `into` or the canvas, after the layers' dispatches (the
    /// splats' sort and projection, which their drawing off the frame reads). With a layer the page draws itself, what
    /// it reads (the scene's depth it tests against) is sent first, the nodes before the graph's `Id::PageLayers`;
    /// the page then draws its layers and submits its own work, and the rest of the frame follows. Nothing is drawn
    /// while the canvas is hidden
    ///
    /// # Errors
    ///
    /// A module, a pipeline or a kernel wgpu does not make
    fn draw_nodes(
        &self,
        (nodes, effects): (
            &[Drawn<'_, View>],
            &[isard_graphic_engine::renderer::effects::EffectDraw<'_>],
        ),
        (view, worlds, clip): (&View, &[View], &isard_graphic_engine::renderer::view::Clip),
        into: Option<&wgpu::TextureView>,
    ) -> Result<(), String> {
        let mut renderer = self.map_view.renderer.borrow_mut();
        let dispatches = self.map_view.map.dispatches();

        renderer.dispatch(&self.wgpu, (view, clip), &dispatches)?;

        let page_draws = self.map_view.map.map.layers.iter().any(|(_, slot)| slot.draws_page());
        let sent = if page_draws {
            let after_page = node_name(Id::DepthCopy);
            let at = nodes
                .iter()
                .position(|node| node.target.is_none() || node.parts.iter().any(|part| Some(part.node) == after_page))
                .unwrap_or(nodes.len());

            renderer.draw_off_frame(&self.wgpu, &nodes[..at])?;
            for (_, layer) in &self.map_view.map.map.layers {
                if let Some(own) = own(&**layer) {
                    own.draw_page((&self.wgpu.device.device, &self.wgpu.device.queue), view);
                }
            }
            at
        } else {
            0
        };
        let [r, g, b] = self.background.map(f64::from);
        let own = OwnDraws {
            engine: self,
            view,
            worlds,
        };

        renderer
            .draw_with(
                &self.wgpu,
                (&nodes[sent..], effects),
                [r, g, b, 1.0],
                into.map_or(Output::Target, Output::View),
                &own,
            )
            .map(|_| ())
    }

    /// The raster layers' polar caps drawn this frame over the globe's sphere, in the layers' order: each list and what
    /// its handles name; none while the sphere is not drawn
    fn caps_over(
        &self,
    ) -> Vec<(
        &isard_graphic_engine::renderer::draw::DrawList,
        isard_graphic_engine::renderer::polar_caps::CapsOver<'_>,
    )> {
        if !self.map_view.backdrop.draws.draws_sphere() {
            return Vec::new();
        }

        self.map_view
            .map
            .map
            .layers
            .iter()
            .filter_map(|(_, slot)| as_raster(&**slot)?.caps())
            .map(|caps| {
                (
                    caps.drawn.list(),
                    caps.drawn.over(self.map_view.backdrop.draws.globe_uniforms()),
                )
            })
            .collect()
    }

    /// The group of the view (0) whose uniforms are `uniforms`, for a layer the engine draws through wgpu itself
    /// (`OwnDraws`): made the first time, the renderer keeping its views' buffers from one frame to the next
    fn own_view_group(&self, uniforms: &Buffer) -> wgpu::BindGroup {
        let mut groups = self.own_view_groups.borrow_mut();

        if let Some((_, group)) = groups.iter().find(|(of, _)| *of == uniforms.object()) {
            return group.clone();
        }

        let group = self.wgpu.device.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("view"),
            layout: &self.view_binding.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: self.shared.memory.objects().buffer(uniforms).as_entire_binding(),
            }],
        });

        groups.push((uniforms.object(), group.clone()));
        group
    }
}

/// The layers the engine still draws through wgpu itself (the page's own WebGPU layers laid over the frame, a ground
/// layer's WGSL over the ground's tiles), each at its place in the frame's pass: the renderer calls it where the scene
/// has a host's part for the layer (`Engine::listings`)
pub(in crate::engine) struct OwnDraws<'a> {
    pub engine: &'a Engine,
    /// The camera's view, then the copies of the world's
    pub view: &'a View,
    pub worlds: &'a [View],
}

impl HostParts<WgpuPass<'_, '_>> for OwnDraws<'_> {
    fn draw(&self, pass: &mut WgpuPass<'_, '_>, part: u32, kind: Pass, (uniforms, copy): (&Buffer, usize)) {
        let engine = self.engine;
        let view = match copy.checked_sub(1) {
            None => Some(self.view),
            Some(world) => self.worlds.get(world),
        };
        let layer = engine
            .map_view
            .map
            .map
            .layers
            .get(part as usize)
            .and_then(|(_, layer)| own(&**layer));
        let (Some(layer), Some(view)) = (layer, view) else {
            return;
        };
        // Over the frame, or into the features' ids an effect reads (the view's uniforms then carry its ordinal)
        let draw = match kind {
            Pass::Color => OwnLayer::encode,
            Pass::Pick => OwnLayer::encode_pick,
            _ => return,
        };

        draw(
            layer,
            pass.raw(),
            &Encode {
                view,
                view_group: &engine.own_view_group(uniforms),
                ground: &engine.raster_pass,
                ground_drawn: &engine.map_view.map.map.ground,
                grid: &engine.grid,
            },
        );
    }
}

impl Engine {
    /// The effects that compiled since the last frame, drawn from this one on (`addEffect`)
    fn draw_compiled_effects(&mut self) {
        for (id, compiled) in &self.effects_compiled {
            if compiled.get() {
                self.effects.set_compiled(*id);
            }
        }
    }

    /// The frame graph's targets at the canvas's `size` (`isard_graphic_engine::renderer::frame::Targets`): the sun's map with a sun, the
    /// camera's depth when `camera` (its readers: the shadows, the layers hidden behind the buildings, the analyses),
    /// the features' ids while an effect reads them
    fn prepare_targets(&mut self, size: (u32, u32), (camera, ground): (bool, bool)) {
        self.map_view
            .targets
            .prepare(
                &*self.shared.memory,
                size,
                (self.sun_view.is_some(), camera, self.effects.wants_ids()),
            )
            .and_then(|()| self.map_view.targets.prepare_ground(&*self.shared.memory, size, ground))
            .unwrap_or_else(|e| unreachable!("the frame's targets within the device's textures: {e}"));
        self.scene_depth = self
            .map_view
            .targets
            .camera()
            .map(|images| scene::SceneDepth::of(&self.shared.memory, images));
        self.ground_depth = self
            .map_view
            .targets
            .ground()
            .map(|images| scene::SceneDepth::of(&self.shared.memory, images));
    }

    /// What each of the frame's `steps` lists seen from `view` (`LayeredMap::listings`): a layer the engine draws
    /// itself through wgpu (`OwnLayer`) is a host's part in the frame's pass (`OwnDraws`), nothing of it in the depths;
    /// one the page picks is also in the features' ids while an effect reads them
    fn listings(&self, steps: &[Step], view: &View) -> Vec<Listing> {
        use isard_graphic_engine::renderer::draw::Passes;

        let over_frame = Passes::NONE.with(Pass::Color);
        let with_ids = self.effects.wants_ids();

        self.map_view.map.listings(steps, view, |_, layer| {
            own(layer)?;

            Some(if with_ids && layer.has_ids() {
                over_frame.with(Pass::Pick)
            } else {
                over_frame
            })
        })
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
        let engine = &mut *self.engine;

        if isard_layers::layered_map::frame_scene::place_labels(
            &mut engine.map_view.placement,
            map,
            layers,
            self.inputs,
            self.placing,
        ) {
            (engine.redraw)();
        }
    }

    fn prepare_layer(&mut self, map: &Map, layer: &mut (dyn Layer + 'static), drape: Option<SourcePages<'_>>) -> bool {
        let frame = Frame {
            drape,
            ..self.engine.frame_state(map, self.inputs)
        };

        if let Some(own) = own_mut(layer) {
            return own.prepare(&frame);
        }

        // A point cloud's nodes are received and uploaded by the frame's own steps (`FrameSource::upload_next`)
        if let Some(cloud) = layer.as_any_mut().and_then(|scene| scene.downcast_mut::<Cloud>()) {
            return cloud.prepare(
                &frame.scene(),
                &isard_layers::lidar::layer::Loading::of(&frame.loading()),
            );
        }

        let again = layer.update(&frame.scene(), &frame.loading());

        // A symbol layer's labels fading: a frame asked for through the page, the map not loading for it
        if again
            && layer
                .as_any()
                .is_some_and(<dyn std::any::Any>::is::<isard_layers::labels::layer::SymbolLayer>)
        {
            (self.engine.redraw)();

            return false;
        }

        again
    }

    fn prepare_source(&mut self, source: &mut (dyn Layer + 'static)) {
        if let Some(source) = isard_layers::xyz::layer::as_raster_mut(source) {
            let source: &mut RasterLayer = source;

            source.prepare_caps(&*self.engine.shared.memory, self.inputs.frame.view, &self.engine.redraw);
        }
    }

    fn columns(&self, id: u32) -> [f32; 2] {
        swipe_columns(self.engine.swipe.as_ref(), id, self.engine.pixel_ratio).unwrap_or(UNCLIPPED)
    }

    fn fog(&self, view: &View) -> Option<([f32; 3], [f32; 2])> {
        self.engine.map_view.backdrop.atmosphere.map(|a| a.fog(view))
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

        let Some(depth) = self.map_view.targets.camera_depth() else {
            if let Some(copy) = self.map_view.depth_copy.get_mut() {
                copy.forget();
            }
            return;
        };
        let memory = &*self.shared.memory;
        let copy = self
            .map_view
            .depth_copy
            .get_mut()
            .get_or_insert_with(|| DepthCopy::new(memory));

        match copy.prepare(
            memory,
            (depth, self.wgpu.device.size()),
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
            // A copy's pipelines made as it is first drawn (by the renderer)
            Ok(Due::Copy | Due::No) | Err(_) => {}
        }
    }
}
