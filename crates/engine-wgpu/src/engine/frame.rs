//! The frame loop: the backdrop, the ground (consecutive raster layers composited over the relief), bottom to top.
//! Prepared first (the tiles loaded and uploaded, the draws recorded), then the buffers written, then encoded in one
//! pass.

use super::{Engine, Slot};
use crate::render::backdrop::globe;
use crate::render::raster::{Clock, DrawContext, RasterSource, STACK, UNCLIPPED};
use geo::view::camera::View;
use wasm_bindgen::prelude::*;

/// What the frame's pass draws after the backdrop, in order
enum Step {
    /// A stack of raster layers, by its draw in the raster pass
    Rasters(usize),
}

#[wasm_bindgen]
impl Engine {
    /// Draws a frame: the backdrop, the ground; returns true while tiles are still loading (a new frame will be asked
    /// through `redraw`)
    pub fn render(&mut self) -> bool {
        self.frame += 1;
        self.follow_relief();

        let view = self.camera.view();
        let (w, h) = (
            (self.camera.width * self.pixel_ratio).round() as u32,
            (self.camera.height * self.pixel_ratio).round() as u32,
        );

        self.gpu.resize(w, h);

        let (now, moving) = self.camera_motion();
        let preload = self.preload_view();
        let redraw = self.redraw.clone();
        let ctx = DrawContext {
            view: &view,
            frame: self.frame,
            redraw: &redraw,
            moving,
            preload: preload.as_ref().map(|(generation, v)| (*generation, v)),
            loading: self.loading,
            now,
        };

        self.drawn = Some(view.clone());

        // The sky and the globe base, under everything; both lie as deep as the lowest ground under relief (a canyon
        // at the horizon shows the halo beyond, not the base)
        let depth = globe::depth(&view, self.terrain.as_ref().map(|(_, e)| *e));

        self.sky.prepare(&self.gpu.queue, &view, depth);
        self.globe.prepare(&self.gpu.queue, &view, depth);
        self.view_binding.write(&self.gpu.queue, &view);

        let (steps, loading) = self.prepare_slots(&ctx);

        self.raster_pass.upload(&self.gpu.device, &self.gpu.queue);
        self.redraw_if_relief_arrived();
        self.encode(&view, &steps);
        // The images the frame copied into the pools, read now
        for (_, Slot::Raster(source)) in &mut self.layers {
            source.release();
        }
        if let Some((terrain, _)) = &mut self.terrain {
            terrain.release();
        }

        loading
    }
}

impl Engine {
    /// Prepares the slots bottom to top: consecutive raster layers in one composited draw over the relief, which is
    /// prepared before them and finished after. The steps to encode, and whether tiles are still loading
    fn prepare_slots(&mut self, ctx: &DrawContext) -> (Vec<Step>, bool) {
        let mut loading = false;
        let mut steps = Vec::new();

        self.raster_pass.begin_frame();
        if let Some((terrain, _)) = &mut self.terrain {
            loading |= terrain.prepare(&self.gpu.queue, ctx);
        }

        // Taken out while they draw: the rasters get the relief to drape on
        let mut layers = std::mem::take(&mut self.layers);

        // Consecutive raster layers: one composited draw (up to STACK layers)
        for run in layers.chunks_mut(STACK) {
            let (draw, more) = self.prepare_rasters(run, ctx);

            loading |= more;
            steps.extend(draw.map(Step::Rasters));
        }
        self.layers = layers;
        if let Some((terrain, _)) = &self.terrain {
            terrain.finish(&self.redraw);
        }

        (steps, loading)
    }

    /// Prepares consecutive raster layers for one composited draw over the relief, each in its columns of the canvas;
    /// the draw recorded (none without tiles), and whether tiles are still loading
    fn prepare_rasters(&mut self, slots: &mut [(u32, Slot)], ctx: &DrawContext) -> (Option<usize>, bool) {
        let mut loading = false;
        let mut stack: Vec<&mut RasterSource> = slots
            .iter_mut()
            .map(|(_, Slot::Raster(source))| {
                source.clip = UNCLIPPED;

                source.as_mut()
            })
            .collect();

        for source in &mut stack {
            loading |= source.prepare(&self.gpu.queue, ctx);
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

        let terrain = self
            .terrain
            .as_mut()
            .map(|(source, exaggeration)| (source, *exaggeration));
        let fog = self.sky.atmosphere.map(|a| a.fog(ctx.view));
        let clock = Clock {
            frame: self.frame,
            now: ctx.now,
            fade_ms: self.loading.fade_ms,
        };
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
            .is_some_and(|(source, _)| source.generation() != self.relief_followed)
        {
            (self.redraw)();
        }
    }

    /// Encodes the frame in one pass: cleared to the background, the backdrop, then the steps; presented
    fn encode(&self, view: &View, steps: &[Step]) {
        let (wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame)) =
            self.gpu.surface.get_current_texture()
        else {
            return;
        };
        let target = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let [r, g, b] = self.background.map(f64::from);

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("frame"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.gpu.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0),
                        store: wgpu::StoreOp::Discard,
                    }),
                }),
                ..Default::default()
            });

            self.sky.draw(&mut pass);
            self.globe.draw(&mut pass, &self.grid);
            for step in steps {
                match step {
                    Step::Rasters(draw) => {
                        self.raster_pass
                            .encode(&mut pass, *draw, view, &self.view_binding.group, &self.grid);
                    }
                }
            }
        }
        self.gpu.queue.submit([encoder.finish()]);
        self.gpu.queue.present(frame);
    }
}
