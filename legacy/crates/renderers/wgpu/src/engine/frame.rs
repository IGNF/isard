//! The page's part of the frame. The frame itself is the map's view's (`isard_layers::layered_map::frame::ViewFrame`),
//! the same on every host: here what the page alone knows (`ViewHost for Engine`): the canvas or an eye's texture
//! it is drawn into, the page's effects over it, and the layers the engine still draws through wgpu itself (the
//! page's own WebGPU layers laid over the frame, a ground layer's WGSL over the ground's tiles).

use super::{Engine, scene};
use crate::layer::{Encode, Frame, OwnLayer, own, own_mut};
use isard_analysis::visibility::viewshed::Reach;
use isard_graphic_engine::renderer::draw::{DrawList, Pass, Passes};
use isard_graphic_engine::renderer::effects::EffectFrame;
use isard_graphic_engine::renderer::encode::HostParts;
use isard_graphic_engine::renderer::frame::{SceneImages, numbered_in_ids};
use isard_graphic_engine::renderer::graph::{Counted, Listed};
use isard_graphic_engine::renderer::picking::LAYERS_PICKED;
use isard_layers::layered_map::frame::{FrameNodes, HostReads, ViewFrame, ViewHost};
use isard_layers::layered_map::view::{MapView, OwnLayers, OwnUpdate};
use isard_layers::xyz::host::DecodedImage;
use isard_map::camera::View;
use isard_map::map::layer::Layer;
use isard_rhi::memory::Buffer;
use isard_rhi::wgpu::encode::WgpuPass;
use isard_rhi::wgpu::frame::{Output, Wgpu};
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// What the page adds to its map's frame
impl ViewHost for Engine {
    type Backend = Wgpu;
    type Raster = crate::host::Platform;
    /// A texture's view (an eye of an immersive session), or the canvas, presented
    type Into<'a> = Option<&'a wgpu::TextureView>;
    type Own<'a> = OwnPreparation<'a>;

    fn map_view(&self) -> &MapView<Wgpu, crate::host::Platform> {
        &self.map_view
    }

    fn backend(&self) -> &Wgpu {
        &self.wgpu
    }

    fn parts(&mut self) -> (&mut MapView<Wgpu, crate::host::Platform>, &Wgpu, OwnPreparation<'_>) {
        let own = OwnPreparation {
            wgpu: &self.wgpu,
            view_layout: &self.view_binding.layout,
            raster_pass: &self.raster_pass,
            shared: &self.shared,
            #[cfg(target_arch = "wasm32")]
            scene_depth: self.scene_depth.as_ref(),
        };

        (&mut self.map_view, &self.wgpu, own)
    }

    fn redraw(&self) -> &Rc<dyn Fn()> {
        &self.redraw
    }

    fn pixel_ratio(&self) -> f64 {
        self.pixel_ratio
    }

    fn now(&self) -> f64 {
        isard_system::platform::now()
    }

    fn size(&self) -> (u32, u32) {
        let camera = &self.map_view.layered.map.nav.camera;

        (
            (camera.width * self.pixel_ratio).round() as u32,
            (camera.height * self.pixel_ratio).round() as u32,
        )
    }

    fn begin_frame(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        self.take_model_files();
    }

    fn place_things(&mut self) {
        Engine::place_things(self);
    }

    fn begin_view(&mut self, (w, h): (u32, u32), into: &Self::Into<'_>) -> (u32, u32) {
        // Into the canvas, at its size; into a texture, the canvas left as it is
        if into.is_some() {
            self.wgpu.device.resize_frame((w, h));
        } else {
            self.wgpu.device.resize(w, h);
        }
        self.draw_compiled_effects();

        self.wgpu.device.size()
    }

    fn reads(&self) -> HostReads {
        HostReads {
            depth: self.effects.wants_depth() || self.imagery_wants_scene_depth(),
            ids: self.effects.wants_ids(),
            float_targets: self.shared.float_targets,
        }
    }

    fn targets_prepared(&mut self) {
        let (memory, targets) = (&self.shared.memory, &self.map_view.targets);

        self.scene_depth = targets.camera().map(|images| scene::SceneDepth::of(memory, images));
        self.ground_depth = targets.ground().map(|images| scene::SceneDepth::of(memory, images));
    }

    fn wake_in(&mut self, ms: f64) {
        let redraw = self.redraw.clone();

        isard_system::platform::spawn(async move {
            isard_system::platform::sleep(ms).await;
            redraw();
        });
    }

    fn wake_at(&mut self, at: Option<f64>) {
        Engine::wake_at(self, at);
    }

    fn receive(&mut self) -> bool {
        self.receive_models()
    }

    fn projectors(&self) -> impl Iterator<Item = Reach> {
        self.projector_observers().map(Reach::from)
    }

    fn ground_uploaded(&mut self) {
        self.raster_pass
            .make_groups(&self.map_view.layered.map.ground, &self.shared);
    }

    fn prepare_images(&mut self, view: &View, size: (u32, u32)) -> Result<(), String> {
        self.prepare_imagery(view, size, self.scene_depth.as_ref().map(|depth| depth.image));

        Ok(())
    }

    fn scene_images<'a>(&'a self, observed_relief: Option<&'a DrawList>) -> SceneImages<'a, View> {
        Engine::scene_images(self, observed_relief)
    }

    /// A layer the engine draws itself through wgpu (`OwnLayer`) is a host's part in the frame's pass (`OwnDraws`),
    /// nothing of it in the depths; one the page picks is also in the features' ids while an effect reads them
    fn own_passes(&self, layer: &(dyn Layer + 'static)) -> Option<Passes> {
        own(layer)?;

        let over_frame = Passes::NONE.with(Pass::Color);

        Some(if self.effects.wants_ids() && layer.has_ids() {
            over_frame.with(Pass::Pick)
        } else {
            over_frame
        })
    }

    fn draw_page_layers(&self, view: &View) {
        for (_, layer) in &self.map_view.layered.map.layers {
            if let Some(own) = own(&**layer) {
                own.draw_page((&self.wgpu.device.device, &self.wgpu.device.queue), view);
            }
        }
    }

    /// The nodes then the page's effects over them, into the texture or the canvas; the pass's samples and depth are
    /// not kept past it (`isard_rhi::wgpu::frame`). Nothing is drawn while the canvas is hidden
    fn draw(&self, frame: &FrameNodes<'_, '_>, into: Option<&wgpu::TextureView>) -> Result<(), String> {
        let effects = self.effect_draws(frame.layers, frame.view, frame.now);
        let [r, g, b] = self.background.map(f64::from);
        let own = OwnDraws {
            engine: self,
            view: frame.view,
            worlds: frame.worlds,
        };

        self.map_view
            .renderer
            .borrow_mut()
            .draw_with(
                &self.wgpu,
                (frame.nodes, &effects),
                [r, g, b, 1.0],
                into.map_or(Output::Target, Output::View),
                &own,
            )
            .map(|_| ())
    }

    fn view_drawn(&mut self, _view: &View) {
        // The images copied into textures while the frame was prepared: its commands read them, now sent
        for image in self.copied_images.drain(..) {
            DecodedImage::close(&image);
        }
    }
}

#[wasm_bindgen]
impl Engine {
    /// Draws a frame: the backdrop, the ground; returns true while tiles are still loading (a new frame will be asked
    /// through `redraw`)
    pub fn render(&mut self) -> bool {
        self.advance_flows(isard_system::platform::now());

        // A target or a pipeline wgpu does not make is the engine's own fault: its errors on the device are reported
        // by wgpu
        let next = isard_graphic_engine::renderer::frame::frame(&mut ViewFrame(self), None)
            .unwrap_or_else(|e| unreachable!("wgpu reports its errors itself: {e}"));

        Engine::wake_at(self, next.wake_at);
        next.again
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

        // Past the ordinals there are, the walk draws no ids: the effects are drawn without them, told once
        let numbered = self.effects.wants_ids().then(|| numbered_in_ids(layers)).flatten();

        if self.effects.wants_ids() && numbered.is_none() && !self.told_effects_without_ids.replace(true) {
            isard_system::platform::warn(&format!(
                "isard: more than {LAYERS_PICKED} layers have features' ids: the effects are drawn without them"
            ));
        }
        if let Some(numbered) = &numbered {
            let ids: Vec<u32> = numbered
                .iter()
                // A layer's list and the placeholder of one the engine draws itself are counted to their layer
                .filter_map(|listed| match listed.layering.counted {
                    Counted::Layer(id) => Some(id),
                    Counted::Backdrop | Counted::Ground => None,
                })
                .collect();

            self.effects.set_layers(memory, &ids);
        }

        let read = (
            self.map_view.targets.camera_depth(),
            self.map_view.targets.ids().filter(|_| numbered.is_some()),
        );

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
/// has a host's part for the layer (`MapView::frame_parts`)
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
            .layered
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
                ground_drawn: &engine.map_view.layered.map.ground,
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
}

/// What wgpu gives a layer the engine draws itself to prepare a frame (`OwnLayer::prepare`), beside what the map's
/// update hands over: the engine's port to its map's update (`isard_layers::layered_map::view::OwnLayers`)
pub struct OwnPreparation<'a> {
    wgpu: &'a isard_rhi::wgpu::frame::Wgpu,
    /// The layout of the view's group (0)
    view_layout: &'a wgpu::BindGroupLayout,
    raster_pass: &'a crate::render::layers::raster::RasterPass,
    shared: &'a crate::render::Shared,
    /// The solid scene's depth from the camera, as a layer of the page binds it
    #[cfg(target_arch = "wasm32")]
    scene_depth: Option<&'a scene::SceneDepth>,
}

impl OwnLayers<crate::host::Platform> for OwnPreparation<'_> {
    fn update(&mut self, layer: &mut dyn Layer, own: &OwnUpdate<'_, crate::host::Platform>) -> Option<bool> {
        let layer = own_mut(layer)?;
        let (map, frame) = (own.map, own.frame);

        Some(layer.prepare(&Frame {
            device: &self.wgpu.device.device,
            queue: &self.wgpu.device.queue,
            view_layout: self.view_layout,
            camera: &map.nav.camera,
            pixel_ratio: frame.pixel_ratio,
            ground: self.raster_pass,
            ground_drawn: &map.ground,
            shared: self.shared,
            fog: own.fog,
            #[cfg(target_arch = "wasm32")]
            scene_depth: self.scene_depth.map(|depth| &depth.color),
        }))
    }
}
