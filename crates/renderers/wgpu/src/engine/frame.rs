//! The frame loop: the backdrop, the ground (consecutive raster layers composited over the relief) and the layers
//! over it, bottom to top.
//! Prepared first (the tiles loaded and uploaded, the draws recorded), then the buffers written, then encoded in one
//! pass.

use super::picking::surface;
use super::timing::{self, Part};
use super::{Engine, Slot, scene};
use crate::host::DecodedImage;
use crate::layer::{Encode, Frame, Layer};
use crate::render::layers::raster::SourceCaps;
use crate::render::layers::raster::{DrawContext, RasterSource, UNCLIPPED};
use isard_core::cartography::symbols::FADE_MS;
use isard_core::draw::graph::{Id, ORDER};
use isard_engine::loading::{Memory, over_budget};

/// An entry of the frame's scene (`Engine::placeholders`): the backend's part in its place, a layer drawing from its
/// own list (`Layer::scene_draws`) by its index, or the ground's list
enum Walked {
    Part(isard_core::draw::Placeholder),
    Layer(usize),
    /// A stack of rasters (or the relief's ground alone), its draw in the raster pass and its list (`Ground::list`):
    /// in the frame, its relief in the depths
    Ground(usize, isard_core::draw::DrawList),
}
use isard_core::raster::STACK;
use isard_core::view::camera::View;
use isard_scene::ground::Clock;
use wasm_bindgen::prelude::*;

/// What the layers' tiles may hold at least, the rasters' pools taking the map's budget (bytes): a 3D Tiles layer
/// shows its coarsest levels
const MIN_TILES_BUDGET: usize = 64 << 20;

/// How a view's labels are placed before it is drawn
#[cfg_attr(
    not(target_arch = "wasm32"),
    expect(dead_code, reason = "an immersive session's eyes: WebXR's, in WebAssembly only")
)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::engine) enum Placing {
    /// The camera's view: in full each frame the camera is still, every `FADE_MS` at most while it moves
    Camera,
    /// An immersive session's first eye: in full every `FADE_MS` at most, the head never quite still (its frames drawn
    /// whether it moves or not), the labels shown following it in between
    Eye,
    /// An immersive session's second eye: as placed for the first, both eyes showing the same labels (two placements
    /// would fade them back and forth)
    Kept,
}

/// The main thread's time a frame gives a placement of the labels worked out over several frames while the camera
/// moves (ms): a city's thousands of candidates take 3 to 14 ms at once (`vector-3d`), a frame's worth on a phone
const PLACE_STEP_MS: f64 = 2.0;

/// A placement of the labels worked out over several frames while the camera moves (`Engine::step_labels`): for the
/// camera and view of the frame it started in, its grid, the layers it places (by id, from the top), those whole
pub(super) struct Stepping {
    camera: isard_core::view::camera::Camera,
    view: View,
    grid: isard_core::cartography::symbols::collision::Grid,
    layers: Vec<u32>,
    whole: usize,
}

/// What the frame's pass draws after the backdrop, in order
enum Step {
    /// A stack of raster layers (or the ground alone), by its draw in the raster pass
    Rasters(usize),
    /// A layer, by its place in the layers
    Layer(usize),
}

#[wasm_bindgen]
impl Engine {
    /// Draws a frame: the backdrop, the ground; returns true while tiles are still loading (a new frame will be asked
    /// through `redraw`)
    pub fn render(&mut self) -> bool {
        self.frame += 1;
        self.begin_frame();
        self.release_held();
        self.follow_relief();
        if let Some(timing) = &mut self.timing {
            timing.poll(self.gpu.queue.get_timestamp_period());
        }
        if let Some(copy) = self.depth_copy.get_mut() {
            copy.poll(&self.shared.memory);
        }
        self.poll_probe();
        // After the probes' answers: the top round the eye as fresh as it is
        self.keep_eye_clear();

        let view = self.nav.camera.view();
        let size = (
            (self.nav.camera.width * self.pixel_ratio).round() as u32,
            (self.nav.camera.height * self.pixel_ratio).round() as u32,
        );

        self.tiles_loading = self.render_view(&view, size, None, Placing::Camera);
        // The floor under the center last measured while tiles loaded: measured again in a frame once all are there
        if !self.tiles_loading
            && self
                .probe
                .as_ref()
                .is_some_and(super::picking::surface::Probe::floor_measured_loading)
        {
            (self.redraw)();
        }

        self.tiles_loading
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
        let (preload, redraw) = (self.preload_view(), self.redraw.clone());
        let ctx = DrawContext {
            view,
            frame: self.frame,
            redraw: &redraw,
            moving,
            preload: preload.as_ref().map(|(generation, v)| (*generation, v)),
            loading: self.loading,
            relief_tops: self.nav.relief_tops.clone(),
            now,
        };

        self.nav.drawn = Some(view.clone());
        self.sun_view = self.scene.as_ref().map(|scene| scene.sun_view(view));

        // With the shadows, for the labels hidden behind the buildings, and for what is under a screen point
        // (`surface`) once something solid stands on the ground
        let wants_depth = self.scene.is_some()
            || self.effects.wants_depth()
            || self.wants_viewshed()
            || self.wants_panorama()
            || self.wants_projectors()
            || self
                .layers
                .iter()
                .any(|(_, slot)| matches!(slot, Slot::Layer(layer) if layer.wants_scene_depth() || layer.solid()));

        // The relief's ground alone, for the fills' patterns over it
        let wants_ground = self.terrain.is_some()
            && self
                .layers
                .iter()
                .any(|(_, slot)| matches!(slot, Slot::Layer(layer) if layer.wants_ground_depth(self.nav.camera.zoom)));

        if !wants_depth && let Some(copy) = self.depth_copy.get_mut() {
            copy.forget();
        }

        self.prepare_targets((w, h), (wants_depth, wants_ground));

        // The sky and the globe base, under everything; both lie as deep as the lowest ground under relief (a canyon
        // at the horizon shows the halo beyond, not the base)
        let depth = isard_scene::backdrop::depth(view, self.terrain.as_ref().map(|(_, e)| *e));

        self.backdrop.prepare(&self.shared.memory, view, depth);

        let clip = self.clip_in(view);

        self.view_binding.write(&self.gpu.queue, view, &clip);
        for ((buffer, _), copy) in self.copy_views.iter().zip(view.copies()) {
            crate::render::shared::view::write_as(&self.gpu.queue, buffer, &view.copy(copy), (0, false), &clip);
        }

        let (steps, loading) = self.prepare_slots(&ctx, placing);

        self.apply_masks();
        self.keep_to_budget();
        self.keep_cache_to_budget();

        self.raster_pass.upload(&self.shared);
        self.redraw_if_relief_arrived();
        if let (Some(scene), Some(sun), Some(depth), Some(map)) = (
            &mut self.scene,
            &self.sun_view,
            &self.scene_depth,
            self.targets.sun_map(),
        ) {
            let flat = self.terrain.is_none() && view.globe.factor <= 0.0;

            scene.prepare(
                (&self.shared.memory, &self.gpu.queue),
                (view, sun, &clip),
                (depth.image, map, (w, h)),
                flat,
            );
        }
        // What reads the camera's depth of the solid scene
        if let Some(depth) = self.scene_depth.as_ref().map(|d| d.color.clone()) {
            if self.wants_viewshed() {
                self.prepare_viewshed(view, (w, h), &depth);
            }
            if self.wants_panorama() {
                self.prepare_panorama(view, (w, h), &depth);
            }
            if self.wants_projectors() {
                self.prepare_projectors(view, (w, h), &depth);
            }
        }
        self.prepare_quads(view);
        self.prepare_sights(view, (w, h));
        self.prepare_effects(view);
        self.encode(view, &steps, (now, moving), into);
        for image in self.copied_images.drain(..) {
            DecodedImage::close(&image);
        }
        self.run_probe();
        // The images the frame copied into the pools, read now
        for (_, slot) in &mut self.layers {
            if let Slot::Raster(source) = slot {
                source.release_all();
            }
        }
        if let Some((terrain, _)) = &mut self.terrain {
            terrain.release_all();
        }

        loading
    }
}

impl Engine {
    /// What every way of drawing a frame does first (the page's `render`, an immersive session's eyes): the objects
    /// the layers gave back since the last frame freed, as no list names them once the layers make their lists again
    pub(super) fn begin_frame(&self) {
        isard_core::draw::gpu::Gpu::release(&self.shared.memory);
    }

    /// Prepares the slots bottom to top: each layer over the ground on its own, consecutive raster layers in one
    /// composited draw over the relief, which is prepared before them and finished after. The steps to encode, and
    /// whether tiles are still loading
    fn prepare_slots(&mut self, ctx: &DrawContext, placing: Placing) -> (Vec<Step>, bool) {
        let mut loading = false;
        let mut steps = Vec::new();

        self.raster_pass.begin_frame();

        // The relief round a viewshed's observers and the projectors loaded, off the view too
        let (around, heights) = self.observed_relief(ctx.view);

        if let Some((terrain, _)) = &mut self.terrain {
            terrain.set_around(heights);
            loading |= terrain.prepare(&self.shared.memory, ctx);
        }

        // Taken out while they draw: the rasters get the relief to drape on
        let mut layers = std::mem::take(&mut self.layers);

        self.place_labels(&mut layers, ctx, placing);
        // The relief's ground under everything even when no raster layer draws it first: the ground layers draw its
        // tiles again
        let on_ground = layers
            .iter()
            .any(|(_, slot)| matches!(slot, Slot::Layer(layer) if layer.draws_on_ground()));

        if (self.terrain.is_some() || on_ground) && !first_rasters_on_ground(&layers) {
            let clock = self.clock(ctx);
            let terrain = self.terrain.as_mut().map(|(source, e)| (source, *e));

            steps.push(Step::Rasters(self.raster_pass.draw_ground(
                (ctx.view, &ctx.relief_tops),
                terrain,
                clock,
            )));
        }

        let mut i = 0;

        while i < layers.len() {
            if let Some((layer, drape)) = layer_and_drape(&mut layers, i) {
                loading |= layer.prepare(&Frame {
                    drape,
                    ..self.frame_state(ctx)
                });
                steps.push(Step::Layer(i));
                i += 1;
                continue;
            }

            // Consecutive raster layers: one composited draw (up to STACK layers)
            let mut j = i;

            while j < layers.len() && j - i < STACK && matches!(layers[j].1, Slot::Raster(_)) {
                j += 1;
            }

            let (draw, more) = self.prepare_rasters(&mut layers[i..j], ctx);

            loading |= more;
            steps.extend(draw.map(Step::Rasters));
            i = j;
        }
        self.layers = layers;
        // Drawn in the observers' cubes and the projectors' depths alone
        if !around.is_empty() {
            let clock = self.clock(ctx);

            if let Some((terrain, exaggeration)) = &mut self.terrain {
                self.raster_pass
                    .draw_around(ctx.view, &around, (terrain, *exaggeration), clock);
            }
        }
        if let Some((terrain, _)) = &self.terrain {
            terrain.finish(&self.redraw);
        }

        (steps, loading)
    }

    /// Places the labels before the layers are prepared, from the top layer down: a label shows only where none
    /// placed before it does. In full as `placing` says (a frame asked for while a layer waits for it)
    fn place_labels(&mut self, layers: &mut [(u32, Slot)], ctx: &DrawContext, placing: Placing) {
        let due = ctx.now - self.placed_at >= FADE_MS;
        let full = match placing {
            Placing::Camera => !ctx.moving || due,
            Placing::Eye => due,
            Placing::Kept => return,
        };
        // While the camera moves, a placement worked out anew over several frames, the last one following the camera
        // meanwhile; at once when it stops
        let stepped = ctx.moving && placing == Placing::Camera;

        if stepped && (full || self.stepping.is_some()) {
            self.step_labels(layers, ctx);
        }
        if !stepped {
            self.stepping = None;
        }

        let full = full && !stepped;
        let (width, height) = (self.nav.camera.width, self.nav.camera.height);
        let mut grid = self
            .label_grid
            .take()
            .unwrap_or_else(|| isard_core::cartography::symbols::collision::Grid::new(width, height));
        let mut waiting = false;

        grid.reset(width, height);
        {
            let frame = self.frame_state(ctx);

            for (_, slot) in layers.iter_mut().rev() {
                if let Slot::Layer(layer) = slot {
                    waiting |= layer.place(&frame, &mut grid, full);
                }
            }
        }
        if full {
            self.placed_at = ctx.now;
        }
        if waiting {
            (self.redraw)();
        }
        self.label_grid = Some(grid);
    }

    /// Goes on with the placement worked out over several frames, `PLACE_STEP_MS` of it, from the top layer down:
    /// started for this frame's camera if none is under way (or the layers changed), shown once every layer's is whole
    fn step_labels(&mut self, layers: &mut [(u32, Slot)], ctx: &DrawContext) {
        let ids: Vec<u32> = layers
            .iter()
            .rev()
            .filter_map(|(id, slot)| matches!(slot, Slot::Layer(_)).then_some(*id))
            .collect();
        let mut stepping = match self.stepping.take() {
            Some(stepping) if stepping.layers == ids => stepping,
            _ => {
                for (_, slot) in layers.iter_mut() {
                    if let Slot::Layer(layer) = slot {
                        layer.forget_placement();
                    }
                }
                self.placed_at = ctx.now;

                Stepping {
                    camera: self.nav.camera.clone(),
                    view: ctx.view.clone(),
                    grid: isard_core::cartography::symbols::collision::Grid::new(
                        self.nav.camera.width,
                        self.nav.camera.height,
                    ),
                    layers: ids,
                    whole: 0,
                }
            }
        };
        let deadline = crate::host::now() + PLACE_STEP_MS;
        let mut stop = || crate::host::now() > deadline;
        let mut whole = true;

        {
            let frame = self.frame_state(ctx);
            let Stepping {
                camera,
                view,
                grid,
                whole: done,
                ..
            } = &mut stepping;

            for layer in layers
                .iter_mut()
                .rev()
                .filter_map(|(_, slot)| match slot {
                    Slot::Layer(layer) => Some(layer),
                    Slot::Raster(_) => None,
                })
                .skip(*done)
            {
                if !layer.place_step(&frame, (camera, view), grid, &mut stop) {
                    whole = false;
                    break;
                }
                *done += 1;
            }
        }
        if whole {
            for (_, slot) in layers.iter_mut() {
                if let Slot::Layer(layer) = slot {
                    layer.commit_placement();
                }
            }
        } else {
            self.stepping = Some(stepping);
        }
        // The next step, or the placement shown
        (self.redraw)();
    }

    /// What the layers' tiles may hold: the map's budget less the rasters' pools (held from their creation), never
    /// under `MIN_TILES_BUDGET`
    fn tiles_budget(&self) -> usize {
        let pools: usize = self
            .layers
            .iter()
            .filter_map(|(_, slot)| match slot {
                Slot::Raster(source) => Some(source.pool_bytes()),
                Slot::Layer(_) => None,
            })
            .chain(self.terrain.as_ref().map(|(source, _)| source.pool_bytes()))
            .sum();

        self.memory_budget.saturating_sub(pools).max(MIN_TILES_BUDGET)
    }

    /// Past their budget, unloads the tiles drawn least recently (never this frame's), whichever their layer: the
    /// 3D Tiles' meshes, the point clouds' nodes; the vector tiles, those of the view, counted and kept
    fn keep_to_budget(&mut self) {
        let held = self
            .layers
            .iter()
            .map(|(_, slot)| match slot {
                Slot::Layer(layer) => layer.held(),
                Slot::Raster(_) => 0,
            })
            .sum();
        let memory = Memory {
            held,
            budget: self.tiles_budget(),
        };
        let mut candidates = Vec::new();

        if held > memory.budget {
            for (index, (_, slot)) in self.layers.iter().enumerate() {
                if let Slot::Layer(layer) = slot {
                    layer.unloadable(self.frame, index, &mut candidates);
                }
            }
        }

        let unload = over_budget(memory, candidates);

        self.tiles_held = held - unload.iter().map(|(_, bytes, _)| bytes).sum::<usize>();
        for (_, _, (index, tile)) in unload {
            if let Slot::Layer(layer) = &mut self.layers[index].1 {
                layer.unload(tile);
            }
        }
    }

    /// Past the cache budget, gives back the tiles kept on the CPU drawn least recently, whichever their layer (after
    /// `keep_to_budget`: a tile it unloaded counts its last frame on the GPU)
    fn keep_cache_to_budget(&mut self) {
        let held = self
            .layers
            .iter()
            .map(|(_, slot)| match slot {
                Slot::Layer(layer) => layer.cached(),
                Slot::Raster(_) => 0,
            })
            .sum();
        let memory = Memory {
            held,
            budget: self.cache_budget,
        };
        let mut candidates = Vec::new();

        if held > memory.budget {
            for (index, (_, slot)) in self.layers.iter().enumerate() {
                if let Slot::Layer(layer) = slot {
                    layer.cache_candidates(index, &mut candidates);
                }
            }
        }
        for (_, _, (index, tile)) in over_budget(memory, candidates) {
            if let Slot::Layer(layer) = &mut self.layers[index].1 {
                layer.uncache(tile);
            }
        }
    }

    /// What a layer gets to prepare this frame
    fn frame_state<'a>(&'a self, ctx: &DrawContext<'a>) -> Frame<'a> {
        let view = ctx.view;

        Frame {
            device: &self.gpu.device,
            queue: &self.gpu.queue,
            view_layout: &self.view_binding.layout,
            camera: &self.nav.camera,
            pixel_ratio: self.pixel_ratio,
            ground: &self.raster_pass,
            view,
            sun: self.sun_view.as_ref(),
            relief: self.terrain.as_ref().map(|(source, e)| (source, *e)),
            shared: &self.shared,
            glyphs: self.glyphs.as_ref(),
            icons: self.icons.as_ref(),
            fog: self.backdrop.atmosphere.map(|a| a.fog(view)),
            number: self.frame,
            moving: ctx.moving,
            flight: ctx.preload.filter(|_| ctx.moving).map(|(_, destination)| destination),
            loading: self.loading,
            memory: Memory {
                held: self.tiles_held,
                budget: self.tiles_budget(),
            },
            tiles_cache: self.cache_budget,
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

    /// The frame and the time of the raster draws
    fn clock(&self, ctx: &DrawContext) -> Clock {
        Clock {
            frame: self.frame,
            now: ctx.now,
            fade_ms: self.loading.fade_ms,
        }
    }

    /// The raster layers' masks in the slots their tiles were just copied into
    fn apply_masks(&mut self) {
        for (_, slot) in &mut self.layers {
            if let Slot::Raster(source) = slot {
                source.prepare_mask(&self.shared.memory);
            }
        }
    }

    /// The raster layers' masks of the frame drawn into their pools (`isard_scene::raster::mask`), a slot at a time,
    /// before anything reads them
    fn encode_masks(&self, encoder: &mut wgpu::CommandEncoder, encode: &Encode) {
        const MATERIALS: [isard_core::draw::Material; 3] = [
            isard_core::draw::Material::RasterMask {
                part: isard_core::draw::material::MaskPart::Rings,
            },
            isard_core::draw::Material::RasterMask {
                part: isard_core::draw::material::MaskPart::Box,
            },
            isard_core::draw::Material::RasterMask {
                part: isard_core::draw::material::MaskPart::Cover,
            },
        ];

        for (_, slot) in &self.layers {
            let Slot::Raster(source) = slot else {
                continue;
            };
            let masking = source.masking();

            for list in masking.jobs.stages() {
                // Their pipelines made with the first mask: no group
                self.shared.materials.raster_mask.get_or_init(|| {
                    let device = self.shared.memory.device();
                    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("raster mask"),
                        bind_group_layouts: &[],
                        immediate_size: 0,
                    });

                    crate::render::draw::steps::Steps::new(device, &self.shared, layout, ("raster mask", &MATERIALS))
                });

                let Some(target) = isard_core::draw::Resources::offscreen(&masking, list) else {
                    continue;
                };
                let drawn = isard_core::draw::graph::Drawn {
                    view: encode.view,
                    off_camera: false,
                    clip: isard_core::draw::view::NO_CLIP,
                    target: Some(target),
                    parts: vec![isard_core::draw::graph::Part {
                        node: "raster mask",
                        pass: isard_core::draw::Pass::Offscreen,
                        lists: vec![(list, &masking as &dyn isard_core::draw::Resources).into()],
                        copies: &[],
                    }],
                };

                self.encode_off_frame_node(encoder, encode, None, &drawn);
            }
        }
    }

    /// Prepares consecutive raster layers for one composited draw over the relief, each in its columns of the canvas;
    /// the draw recorded (none without tiles), and whether tiles are still loading
    fn prepare_rasters(&mut self, slots: &mut [(u32, Slot)], ctx: &DrawContext) -> (Option<usize>, bool) {
        let mut loading = false;
        let mut stack: Vec<&mut RasterSource> = slots
            .iter_mut()
            .filter_map(|(id, slot)| match slot {
                Slot::Raster(source) => {
                    source.look_mut().clip =
                        swipe_columns(self.swipe.as_ref(), *id, self.pixel_ratio).unwrap_or(UNCLIPPED);

                    Some(source.as_mut())
                }
                Slot::Layer(_) => None,
            })
            .collect();

        for source in &mut stack {
            source.prepare_caps(self.shared.memory.queue(), ctx);
            loading |= source.prepare(&self.shared.memory, ctx);
        }
        // The rasters off the ground load their tiles as the ground's (for the 3D layers they are draped on), drawn
        // by no pass
        let (mut stack, off): (Vec<_>, Vec<_>) = stack.into_iter().partition(|source| source.options.ground);

        for source in &off {
            source.finish(&self.redraw);
        }
        if stack.is_empty() {
            return (None, loading);
        }

        let clock = self.clock(ctx);
        let fog = self.backdrop.atmosphere.map(|a| a.fog(ctx.view));
        let terrain = self
            .terrain
            .as_mut()
            .map(|(source, exaggeration)| (source, *exaggeration));
        let draw = self.raster_pass.draw(ctx.view, &mut stack, terrain, clock, fog);

        for source in &stack {
            source.finish(&self.redraw);
        }

        (draw, loading)
    }

    /// Asks one more frame when relief came in during this one: the camera followed the relief before this frame's
    /// uploads, else that frame would stay, drawn from the former altitude. By the relief's generation, not by the
    /// altitude under the center: a settle moves the center (`Camera::settle_elevation`), the ground there differs on
    /// a slope, and a frame asked on that difference asked the next forever
    fn redraw_if_relief_arrived(&self) {
        if self
            .terrain
            .as_ref()
            .is_some_and(|(source, _)| source.generation() != self.nav.relief_followed)
        {
            (self.redraw)();
        }
    }

    /// Encodes the frame: what the layers draw off it first (`Layer::offscreen`), then in one pass cleared to the
    /// background, the backdrop, the steps; presented. The pass's samples and depth are not kept past it: multisampled,
    /// only what it resolves into the canvas is (a store and a load of every sample, on a GPU drawing by tiles, would
    /// cost more than the frame). Timed (`setGpuTiming`), a pass a part, the samples and depth kept between them.
    /// `motion`: the time (ms) and whether the camera moves, for the copy of the scene's depth (`DepthCopy`)
    #[expect(clippy::too_many_lines, reason = "the frame's passes in their order, timed or not")]
    fn encode(&self, view: &View, steps: &[Step], (now, moving): (f64, bool), into: Option<&wgpu::TextureView>) {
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
            view_group: &self.view_binding.group,
            ground: &self.raster_pass,
            grid: &self.grid,
            clipped: self.clip_volume.is_some(),
            shared: &self.shared,
        };

        // The frame walked from its graph (`isard_core::draw::graph::FRAME`): the nodes before the frame's pass on the
        // encoder, then those of the frame's pass (the frame, the shadows, the lights, the labels above them, the
        // overlays) and after it (the effects, which draw the ids they read)
        let at = ORDER
            .iter()
            .position(|&id| id == Id::Frame)
            .unwrap_or_else(|| unreachable!("the frame is a node of its graph"));
        // The frame walked by the scene (`isard_scene::graph::walk`) for the nodes it describes: each of its lists the
        // backend's part in its place for now (`Placeholder`: the relief, then each layer, its hooks drawing it)
        let placeholders = self.placeholders(steps, view);
        // The view, then the copies of the world it reaches besides (`View::copies`): the ground and the layers drawn
        // again a world over, but those laying over the frame what they drew off it (`Layering::repeats`)
        let worlds: Vec<View> = view.copies().into_iter().map(|k| view.copy(k)).collect();
        let walked = isard_scene::graph::walk(
            &isard_scene::graph::Scene {
                view,
                backdrop: Some(&*self.backdrop),
                layers: self.scene_lists(&placeholders),
                copies: &worlds,
                // The relief's ground: its stacks' lists
                ground: placeholders
                    .iter()
                    .filter_map(|w| match w {
                        Walked::Ground(_, list) => {
                            Some((list, &*self.raster_pass as &dyn isard_core::draw::Resources).into())
                        }
                        _ => None,
                    })
                    .collect(),
                shadows: self
                    .scene
                    .as_ref()
                    .map(scene::Scene::shadows)
                    .zip(self.sun_view.as_ref()),
                clip: isard_core::draw::view::NO_CLIP,
            },
            &self.targets,
        );
        let node = |id: Id| {
            let name = isard_core::draw::graph::FRAME
                .iter()
                .find(|node| node.id == id)
                .map(|node| node.name);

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
                    #[cfg(not(feature = "webgl"))]
                    self.encode_dispatches(&mut encoder, &encode, parts.as_mut());
                    for step in steps {
                        if let Step::Layer(i) = step
                            && let Some((id, Slot::Layer(layer))) = self.layers.get(*i)
                        {
                            layer.offscreen(&mut encoder, &encode, &mut timing::PassTimes::new(parts.as_mut(), *id));
                        }
                    }
                    let off_frame = walked.iter().filter(|drawn| {
                        drawn.target.is_some()
                            && drawn
                                .parts
                                .iter()
                                .any(|part| part.pass == isard_core::draw::Pass::Offscreen)
                    });

                    for drawn in off_frame {
                        self.encode_off_frame_node(&mut encoder, &encode, parts.as_mut(), drawn);
                    }
                }
                Id::ViewshedDepths => self.encode_viewshed(&mut encoder, &encode, parts.as_mut()),
                Id::ProjectorDepths => self.encode_projectors(&mut encoder, &encode, parts.as_mut()),
                // What the engine encoded so far submitted (the scene's depth they test against), then the page draws
                // its custom layers and submits its own work, laid over the frame at their places in the frame's pass
                Id::PageLayers => {
                    if self
                        .layers
                        .iter()
                        .any(|(_, slot)| matches!(slot, Slot::Layer(layer) if layer.draws_page()))
                    {
                        let done = std::mem::replace(
                            &mut encoder,
                            self.gpu
                                .device
                                .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") }),
                        );

                        self.gpu.queue.submit([done.finish()]);
                        for (_, slot) in &self.layers {
                            if let Slot::Layer(layer) = slot {
                                layer.draw_page((&self.gpu.device, &self.gpu.queue), view);
                            }
                        }
                    }
                }
                // Copied for what is under a screen point (`surface`), read back a frame or two later
                Id::DepthCopy => {
                    if let Some(depth) = &self.scene_depth {
                        self.depth_copy
                            .borrow_mut()
                            .get_or_insert_with(|| surface::DepthCopy::new(&self.gpu.device))
                            .encode(
                                (&self.shared.memory, &self.gpu.queue),
                                &mut encoder,
                                (&depth.color, self.gpu.size()),
                                (view, self.pixel_ratio),
                                (now, moving, &self.redraw),
                            );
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
            dirty: false,
            next: 1,
        };
        let views = std::iter::once((view, &self.view_binding.group))
            .chain(worlds.iter().zip(self.copy_views.iter().map(|(_, group)| group)))
            .collect::<Vec<_>>();
        let per_world = views
            .iter()
            .map(|&(view, view_group)| Encode {
                view,
                view_group,
                ..encode
            })
            .collect::<Vec<_>>();

        // The steps of the frame's pass's part `id` in the walk's order (the steps': `placeholders`), each laid as the
        // walk says (its copies, its columns); a layer once, whatever its lists (its stages off the frame before its
        // own: `Layer::scene_stages`)
        let steps_in = |id: Id| -> Vec<(Step, isard_core::draw::graph::Layering)> {
            let name = isard_core::draw::graph::FRAME
                .iter()
                .find(|node| node.id == id)
                .map(|node| node.name);
            let mut steps: Vec<_> = walked
                .iter()
                .flat_map(|drawn| &drawn.parts)
                .filter(|part| Some(part.node) == name && part.pass == isard_core::draw::Pass::Color)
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
                            .find(|l| std::ptr::eq(l.list, self.backdrop.list()));

                        if let Some(&isard_core::draw::graph::Listed { list, resources, .. }) = backdrop {
                            let walked = crate::render::draw::Walked(resources);

                            crate::render::draw::encode(
                                pass.render(),
                                (list, &walked),
                                isard_core::draw::Pass::Color,
                                &encode,
                            );
                        }
                    }
                    self.backdrop.draw_caps(
                        pass.render(),
                        (&self.shared, &self.grid),
                        self.layers.iter().filter_map(|(_, slot)| match slot {
                            Slot::Raster(source) => source.caps(),
                            Slot::Layer(_) => None,
                        }),
                    );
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
                                    let ground = crate::render::draw::Walked(&*self.raster_pass);

                                    pass.part(Part::Ground);
                                    crate::render::draw::encode(
                                        pass.render(),
                                        (list, &ground),
                                        isard_core::draw::Pass::Color,
                                        encode,
                                    );
                                }
                                Step::Layer(i) => {
                                    let Some((id, Slot::Layer(layer))) = self.layers.get(*i) else {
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
                        crate::render::draw::encode(
                            pass.render(),
                            (shadows.list(), &crate::render::draw::Walked(shadows)),
                            isard_core::draw::Pass::Color,
                            &encode,
                        );
                    }
                }
                // Each in its columns of the swipe, as the layer itself
                Id::Lights => {
                    // The walk's part of the lights (the layers' placeholders in their order), at night
                    let lights = node(Id::Lights)
                        .into_iter()
                        .flat_map(|drawn| &drawn.parts)
                        .filter(|part| part.pass == isard_core::draw::Pass::Lights)
                        .flat_map(|part| &part.lists);

                    if let Some(scene) = self.scene.as_ref().filter(|scene| scene.night() > 0.0) {
                        for l in lights {
                            let index = l
                                .resources
                                .backend()
                                .map(|i| i as usize)
                                .or_else(|| self.layer_of_list(l.list));

                            if let Some((_, Slot::Layer(layer))) = index.and_then(|i| self.layers.get(i)) {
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
                        let Some((id, Slot::Layer(layer))) = self.layers.get(*i) else {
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
                // The quads' images, behind what stands before them; a panorama's images over the scene, the
                // projectors' images, then what can be seen from the viewshed's observers, over everything
                Id::Overlays => {
                    if self.wants_quads() {
                        pass.part(Part::Projectors);
                        self.draw_quads(pass.render());
                    }
                    if self.wants_sights() {
                        pass.part(Part::Viewshed);
                        self.draw_sights(pass.render());
                    }
                    if self.wants_panorama() {
                        pass.part(Part::Panorama);
                        self.draw_panorama(pass.render());
                    }
                    if self.wants_projectors() {
                        pass.part(Part::Projectors);
                        self.draw_projectors(pass.render());
                    }
                    if self.wants_viewshed() {
                        pass.part(Part::Viewshed);
                        self.draw_viewshed(pass.render());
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
                            (view, &self.view_binding.group),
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
            .and_then(|(timing, parts)| timing.finish(&self.gpu.device, &mut encoder, (self.frame, parts)));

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
            self.pick_slots(None, true).unwrap_or_default()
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

        self.write_pick_views(&views, ids.len(), size);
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

    /// The frame graph's targets at the canvas's `size` (`isard_scene::graph::Targets`): the sun's map with a sun, the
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

    /// The frame's `steps` as the frame graph walks them, in their order: a stack of rasters by its list (`Ground::list`,
    /// `view` choosing its indices: in the frame, its relief in the depths), a layer by its index in the scene's place
    /// (`Placeholder`), its hooks drawing it (its solid surfaces' depth, the frame, its lights at night); a layer
    /// drawing from its scene list alone (`Layer::scene_draws`) has its list there instead (`Walked::Layer`)
    fn placeholders(&self, steps: &[Step], view: &View) -> Vec<Walked> {
        use isard_core::draw::{Pass, Passes, Placeholder};

        let layer = Passes::NONE.with(Pass::Depth).with(Pass::Color).with(Pass::Lights);

        steps
            .iter()
            .filter_map(|step| match *step {
                Step::Rasters(draw) => Some(Walked::Ground(draw, self.raster_pass.list(draw, view))),
                Step::Layer(i) => match self.layers.get(i) {
                    Some((_, Slot::Layer(l))) if l.scene_draws().is_some() => Some(Walked::Layer(i)),
                    Some((_, Slot::Layer(_))) => Some(Walked::Part(Placeholder::new(i as u32, layer))),
                    _ => None,
                },
            })
            .collect()
    }

    /// The scene's lists of `walked` (`placeholders`): a placeholder's, the ground's, or a layer's own
    /// (`Layer::scene_draws`) after its stages off the frame (`Layer::scene_stages`)
    fn scene_lists<'a>(&'a self, walked: &'a [Walked]) -> isard_scene::graph::Lists<'a> {
        use isard_core::draw::graph::{Layering, Listed};

        // How a layer is laid in the frame: on the copies of the world, above the shadows, in its columns of the swipe
        let layering = |i: usize| match self.layers.get(i) {
            Some((id, Slot::Layer(layer))) => Layering {
                repeats: layer.repeats(),
                above_shadows: layer.above_shadows(),
                columns: swipe_columns(self.swipe.as_ref(), *id, self.pixel_ratio),
            },
            _ => Layering::PLAIN,
        };
        let laid = |lists: Vec<(&'a isard_core::draw::DrawList, &'a dyn isard_core::draw::Resources)>, i: usize| {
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
                    let i = isard_core::draw::Resources::backend(p).map_or(usize::MAX, |i| i as usize);
                    let mut lists = match self.layers.get(i) {
                        Some((_, Slot::Layer(layer))) => layer.scene_stages(),
                        _ => Vec::new(),
                    };

                    lists.push((&p.list, p as &dyn isard_core::draw::Resources));
                    laid(lists, i)
                }
                Walked::Ground(_, list) => vec![(list, &*self.raster_pass as &dyn isard_core::draw::Resources).into()],
                Walked::Layer(i) => match self.layers.get(*i) {
                    Some((_, Slot::Layer(layer))) => {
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
    fn layer_of_list(&self, list: &isard_core::draw::DrawList) -> Option<usize> {
        self.layers.iter().position(|(_, slot)| match slot {
            Slot::Layer(layer) => {
                layer.scene_draws().is_some_and(|(own, _)| std::ptr::eq(own, list))
                    || layer.scene_stages().iter().any(|(own, _)| std::ptr::eq(*own, list))
            }
            Slot::Raster(_) => false,
        })
    }

    /// The layers' dispatches of the frame (`Layer::scene_dispatches`) in one compute pass, timed as the first's part
    #[cfg(not(feature = "webgl"))]
    fn encode_dispatches(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        encode: &Encode,
        parts: Option<&mut timing::FrameParts>,
    ) {
        let lists: Vec<(u32, _)> = self
            .layers
            .iter()
            .filter_map(|(id, slot)| match slot {
                Slot::Layer(layer) => layer.scene_dispatches().map(|list| (*id, list)),
                Slot::Raster(_) => None,
            })
            .filter(|(_, (list, _))| !list.is_empty())
            .collect();
        let Some(&(first, _)) = lists.first() else {
            return;
        };
        let mut times = timing::PassTimes::new(parts, first);
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("dispatches"),
            timestamp_writes: times.compute(),
        });

        for (_, list) in lists {
            crate::render::layers::tiles3d::kernels::encode(&mut pass, list, encode);
        }
    }

    /// An off-frame node of the frame graph (`isard_scene::graph::walk`): a layer's own list drawn into its targets
    /// (`Resources::offscreen`: a point cloud's lit points), cleared, kept for the frame's pass to lay over
    fn encode_off_frame_node(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        encode: &Encode,
        parts: Option<&mut timing::FrameParts>,
        drawn: &isard_core::draw::graph::Drawn<'_>,
    ) {
        let Some(target) = &drawn.target else {
            return;
        };
        let objects = self.shared.memory.objects();
        // Its layer of each color, an array's (`Gpu::target_layers`)
        let views: Option<Vec<wgpu::TextureView>> = target
            .colors
            .iter()
            .map(|&image| objects.layer_attachment(image, target.layer))
            .collect();
        let Some(colors) = views else {
            return;
        };
        // Its depth, and its stencil when it has one (cleared: a vector layer's boxes mark it again)
        let depth = match target.depth {
            Some(image) => match (objects.attachment(image), objects.array(image)) {
                (Some(view), Some(texture)) => Some((view, texture.format().has_stencil_aspect())),
                _ => return,
            },
            None => None,
        };
        let ops = target.depth_ops;

        drop(objects);

        let attachments: Vec<Option<wgpu::RenderPassColorAttachment>> = colors
            .iter()
            .map(|view| {
                Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        // Kept from before (a raster mask's pool), else cleared
                        load: if target.load_colors {
                            wgpu::LoadOp::Load
                        } else {
                            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                        },
                        store: wgpu::StoreOp::Store,
                    },
                })
            })
            .collect();
        // Timed as its layer's part
        let id = drawn
            .parts
            .iter()
            .flat_map(|part| &part.lists)
            .find_map(|l| self.layer_of_list(l.list))
            .and_then(|i| self.layers.get(i))
            .map(|(id, _)| *id);
        let mut times = timing::PassTimes::new(parts, id.unwrap_or(u32::MAX));
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("offscreen"),
            color_attachments: &attachments,
            depth_stencil_attachment: depth
                .as_ref()
                .map(|(view, stencil)| wgpu::RenderPassDepthStencilAttachment {
                    view,
                    // Tested in the pass alone (what a later pass reads is in the colors), or kept for the next to load
                    depth_ops: Some(wgpu::Operations {
                        load: if ops.load {
                            wgpu::LoadOp::Load
                        } else {
                            wgpu::LoadOp::Clear(1.0)
                        },
                        store: if ops.keep {
                            wgpu::StoreOp::Store
                        } else {
                            wgpu::StoreOp::Discard
                        },
                    }),
                    stencil_ops: stencil.then_some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0),
                        store: wgpu::StoreOp::Discard,
                    }),
                }),
            timestamp_writes: times.render(),
            ..Default::default()
        });

        for part in &drawn.parts {
            for &isard_core::draw::graph::Listed { list, resources, .. } in &part.lists {
                let walked = crate::render::draw::Walked(resources);

                crate::render::draw::encode(&mut pass, (list, &walked), part.pass, encode);
            }
        }
    }

    /// A depth node of the frame graph (`isard_scene::graph::walk`: the sun's map when `from_sun`, the camera's
    /// depth) drawn into its targets: each of its lists a placeholder of the backend's (the relief's ground, a layer's
    /// solid surfaces: `Layer::encode_depth`), or a list of the scene's drawn from its draws
    fn encode_depth_node(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        encode: &Encode,
        mut parts: Option<&mut timing::FrameParts>,
        (drawn, from_sun): (&isard_core::draw::graph::Drawn<'_>, bool),
    ) {
        let Some((colour, depth)) = drawn
            .target
            .as_ref()
            .and_then(|target| Some((*target.colors.first()?, target.depth?)))
        else {
            return;
        };
        let into = scene::SceneDepth::of(&self.shared.memory, (colour, depth));
        let writes = parts.as_mut().and_then(|p| p.next(Part::Shadows));
        // The sun's map read compared by its depth, its color not kept; the camera's color read by the frame
        let mut pass = into.pass(encoder, !from_sun, writes);
        let (view, view_group) = match (from_sun, &self.scene) {
            (true, Some(scene)) => (drawn.view, scene.sun_group()),
            _ => (encode.view, encode.view_group),
        };
        let encode = Encode {
            view,
            view_group,
            ..*encode
        };

        for part in &drawn.parts {
            for &isard_core::draw::graph::Listed { list, resources, .. } in &part.lists {
                if let Some(i) = resources.backend() {
                    if let Some((_, Slot::Layer(layer))) = self.layers.get(i as usize) {
                        layer.encode_depth(&mut pass, &encode);
                    }
                } else {
                    let walked = crate::render::draw::Walked(resources);

                    crate::render::draw::encode(&mut pass, (list, &walked), part.pass, &encode);
                }
            }
        }
    }

    /// Records the solid scene's depth seen with `encode`'s view into a scene's depth (the sun's map, the camera's, a
    /// probe's, a viewshed's cube): of the relief and the layers' solid surfaces (`Layer::encode_depth`), what `solid`
    /// says
    pub(super) fn encode_solid_depth(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode, solid: Solid) {
        if !matches!(solid, Solid::Floor | Solid::Layers) && self.terrain.is_some() {
            let around = matches!(solid, Solid::Relief | Solid::Observed);

            self.raster_pass
                .encode_depth(pass, encode.view, encode.view_group, &self.grid, around);
        }
        for (_, slot) in &self.layers {
            if let Slot::Layer(layer) = slot
                && match solid {
                    Solid::All | Solid::Observed | Solid::Layers => true,
                    Solid::Floor => layer.carries_ground(),
                    Solid::Relief => false,
                }
            {
                layer.encode_depth(pass, encode);
            }
        }
    }
}

/// What of the solid scene a depth is drawn of (`Engine::encode_solid_depth`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Solid {
    /// The relief and every layer's solid surfaces
    All,
    /// The layers carrying their own ground alone (`Layer::carries_ground`: a mesh's streets), the relief left out
    Floor,
    /// The relief alone, as drawn: round a viewshed's observers and the projectors, the relief drawn there for them
    /// (`draw_around`)
    Relief,
    /// The relief round a viewshed's observers and the projectors (`draw_around`, else the frame's) and every layer's
    /// solid surfaces: their cubes and depths
    Observed,
    /// Every layer's solid surfaces, the relief left out: what stands on the camera's arm (`arm_hit`)
    Layers,
}

/// The frame's render pass. A layer drawing each pixel once through the stencil (a translucent line) takes a reference
/// of its own (`stencil_reference`: no clear needed between such layers), a layer counting in the stencil (a shadow
/// volume) asks for it clear (`clear_stencil`): it is cleared by a triangle over the screen if a layer before left
/// values there (the pass is not begun again: its samples are not kept)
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
    /// The stencil holds a reference a layer left
    dirty: bool,
    /// The next reference handed out (1 to 255)
    next: u32,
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
        self.dirty = false;
        self.next = 1;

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

    /// A stencil reference no layer used since the stencil was last cleared, for a layer drawing each pixel once
    /// (`NotEqual` to it, then `Replace`d by it); the stencil cleared once the 255 are used
    pub fn stencil_reference(&mut self) -> u32 {
        if self.next > 255 {
            self.clear();
        }
        self.dirty = true;
        self.next += 1;

        self.next - 1
    }

    /// A clear stencil, for a layer counting in it and leaving it clear (a shadow volume)
    pub fn clear_stencil(&mut self) {
        if self.dirty {
            self.clear();
        }
    }

    /// A clear stencil for a layer leaving its own values in it (the finest level of 3D Tiles drawn at each pixel): the
    /// next layer asking for the stencil gets it cleared
    pub fn own_stencil(&mut self) {
        self.clear_stencil();
        self.dirty = true;
        self.next = 256;
    }

    /// Clears the stencil by drawing 0 over the screen
    fn clear(&mut self) {
        let clear = self.clear;
        let pass = self.render();

        pass.set_pipeline(clear);
        pass.set_stencil_reference(0);
        pass.draw(0..3, 0..1);
        self.dirty = false;
        self.next = 1;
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

/// Whether the first slots (up to `STACK`) are raster layers of which one draws on the ground: the ground is then drawn
/// by their pass
fn first_rasters_on_ground(layers: &[(u32, Slot)]) -> bool {
    layers
        .iter()
        .take(STACK)
        .map_while(|(_, slot)| match slot {
            Slot::Raster(source) => Some(source.options.ground),
            Slot::Layer(_) => None,
        })
        .any(|ground| ground)
}

/// Layer `index` of `layers` (None for a raster layer) and the raster layer draped on it (`Layer::drape`), when that
/// one is on the map
fn layer_and_drape(layers: &mut [(u32, Slot)], index: usize) -> Option<(&mut dyn Layer, Option<&RasterSource>)> {
    let (before, rest) = layers.split_at_mut(index);
    let ((_, Slot::Layer(layer)), after) = rest.split_first_mut()? else {
        return None;
    };
    let drape = layer.drape().and_then(|raster| {
        before.iter().chain(after.iter()).find_map(|(id, slot)| match slot {
            Slot::Raster(source) if *id == raster => Some(source.as_ref()),
            _ => None,
        })
    });

    Some((layer.as_mut(), drape))
}

/// The draw in the raster pass whose list `list` is, among the walked (`Walked::Ground`)
fn ground_of_list(walked: &[Walked], list: &isard_core::draw::DrawList) -> Option<usize> {
    walked.iter().find_map(|w| match w {
        Walked::Ground(draw, own) if std::ptr::eq(own, list) => Some(*draw),
        _ => None,
    })
}

/// The list of draw `draw` in the raster pass, among the walked
fn ground_list(walked: &[Walked], draw: usize) -> Option<&isard_core::draw::DrawList> {
    walked.iter().find_map(|w| match w {
        Walked::Ground(k, list) if *k == draw => Some(list),
        _ => None,
    })
}
