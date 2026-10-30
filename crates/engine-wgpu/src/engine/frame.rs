//! The frame loop: the backdrop, the ground (consecutive raster layers composited over the relief) and the layers
//! over it, bottom to top.
//! Prepared first (the tiles loaded and uploaded, the draws recorded), then the buffers written, then encoded in one
//! pass.

use super::{Engine, Slot};
use crate::layer::{Encode, Frame, Layer};
use crate::render::backdrop::globe;
use crate::render::raster::{Clock, DrawContext, RasterSource, STACK, UNCLIPPED};
use geo::symbols::FADE_MS;
use geo::view::camera::View;
use wasm_bindgen::prelude::*;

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
        for (_, slot) in &mut self.layers {
            if let Slot::Raster(source) = slot {
                source.release();
            }
        }
        if let Some((terrain, _)) = &mut self.terrain {
            terrain.release();
        }

        loading
    }
}

impl Engine {
    /// Prepares the slots bottom to top: each layer over the ground on its own, consecutive raster layers in one
    /// composited draw over the relief, which is prepared before them and finished after. The steps to encode, and
    /// whether tiles are still loading
    fn prepare_slots(&mut self, ctx: &DrawContext) -> (Vec<Step>, bool) {
        let mut loading = false;
        let mut steps = Vec::new();

        self.raster_pass.begin_frame();
        if let Some((terrain, _)) = &mut self.terrain {
            loading |= terrain.prepare(&self.gpu.queue, ctx);
        }

        // Taken out while they draw: the rasters get the relief to drape on
        let mut layers = std::mem::take(&mut self.layers);

        self.place_labels(&mut layers, ctx);
        // The relief's ground under everything even when no raster layer draws it first: the ground layers draw its
        // tiles again
        let on_ground = layers
            .iter()
            .any(|(_, slot)| matches!(slot, Slot::Layer(layer) if layer.draws_on_ground()));

        if (self.terrain.is_some() || on_ground) && !first_rasters_on_ground(&layers) {
            let clock = self.clock(ctx);
            let terrain = self.terrain.as_mut().map(|(source, e)| (source, *e));

            steps.push(Step::Rasters(self.raster_pass.draw_ground(ctx.view, terrain, clock)));
        }

        let mut i = 0;

        while i < layers.len() {
            if let Some((layer, drape)) = layer_and_drape(&mut layers, i) {
                loading |= layer.prepare(&Frame {
                    drape,
                    ..self.frame_state(ctx.view)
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
        if let Some((terrain, _)) = &self.terrain {
            terrain.finish(&self.redraw);
        }

        (steps, loading)
    }

    /// Places the labels before the layers are prepared, from the top layer down: a label shows only where none
    /// placed before it does. In full every `FADE_MS` at most while the camera moves (a frame asked for while a layer
    /// waits for it)
    fn place_labels(&mut self, layers: &mut [(u32, Slot)], ctx: &DrawContext) {
        let (width, height) = (self.camera.width, self.camera.height);
        let mut grid = self
            .label_grid
            .take()
            .unwrap_or_else(|| geo::collision::Grid::new(width, height));
        let full = !ctx.moving || ctx.now - self.placed_at >= FADE_MS;
        let mut waiting = false;

        grid.reset(width, height);
        {
            let frame = self.frame_state(ctx.view);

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

    /// What a layer gets to prepare this frame
    fn frame_state<'a>(&'a self, view: &'a View) -> Frame<'a> {
        Frame {
            device: &self.gpu.device,
            queue: &self.gpu.queue,
            format: self.gpu.config.format,
            view_layout: &self.view_binding.layout,
            camera: &self.camera,
            pixel_ratio: self.pixel_ratio,
            ground: &self.raster_pass,
            view,
            relief: self.terrain.as_ref().map(|(source, e)| (source, *e)),
            shared: &self.shared,
            glyphs: self.glyphs.as_ref(),
            icons: self.icons.as_ref(),
            fog: self.sky.atmosphere.map(|a| a.fog(view)),
            number: self.frame,
            loading: self.loading,
            drape: None,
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

    /// Prepares consecutive raster layers for one composited draw over the relief, each in its columns of the canvas;
    /// the draw recorded (none without tiles), and whether tiles are still loading
    fn prepare_rasters(&mut self, slots: &mut [(u32, Slot)], ctx: &DrawContext) -> (Option<usize>, bool) {
        let mut loading = false;
        let mut stack: Vec<&mut RasterSource> = slots
            .iter_mut()
            .filter_map(|(_, slot)| match slot {
                Slot::Raster(source) => {
                    source.clip = UNCLIPPED;

                    Some(source.as_mut())
                }
                Slot::Layer(_) => None,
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

    /// Encodes the frame: what the layers draw off it first (`Layer::offscreen`), then cleared to the background, the
    /// backdrop, the steps; presented. In one pass, begun again when a layer needs a clear stencil after another used
    /// it (`FramePass`)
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
        // The depth kept from one pass to the next when a layer may begin another
        let store = if steps
            .iter()
            .any(|step| matches!(step, Step::Layer(i) if matches!(self.layers.get(*i), Some((_, Slot::Layer(layer))) if layer.stencil())))
        {
            wgpu::StoreOp::Store
        } else {
            wgpu::StoreOp::Discard
        };
        let [r, g, b] = self.background.map(f64::from);
        let begin = |encoder: &mut wgpu::CommandEncoder, first: bool| {
            let load = |clear| {
                if first {
                    wgpu::LoadOp::Clear(clear)
                } else {
                    wgpu::LoadOp::Load
                }
            };

            encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("frame"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: if first {
                                wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 })
                            } else {
                                wgpu::LoadOp::Load
                            },
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.gpu.depth,
                        depth_ops: Some(wgpu::Operations { load: load(1.0), store }),
                        stencil_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(0),
                            store: wgpu::StoreOp::Discard,
                        }),
                    }),
                    ..Default::default()
                })
                .forget_lifetime()
        };
        let encode = Encode {
            view,
            view_group: &self.view_binding.group,
            ground: &self.raster_pass,
            grid: &self.grid,
        };

        // What the layers draw off the frame, before its pass
        for step in steps {
            if let Step::Layer(i) = step
                && let Some((_, Slot::Layer(layer))) = self.layers.get(*i)
            {
                layer.offscreen(&mut encoder, &encode);
            }
        }

        let mut pass = FramePass {
            pass: None,
            encoder: &mut encoder,
            begin: &begin,
            dirty: false,
            next: 1,
            first: true,
        };

        self.sky.draw(pass.render());
        self.globe.draw(pass.render(), &self.grid);

        for step in steps {
            match step {
                Step::Rasters(draw) => {
                    self.raster_pass
                        .encode(pass.render(), *draw, view, &self.view_binding.group, &self.grid);
                }
                Step::Layer(i) => {
                    if let Some((_, Slot::Layer(layer))) = self.layers.get(*i) {
                        layer.encode(&mut pass, &encode);
                    }
                }
            }
        }
        drop(pass);
        self.gpu.queue.submit([encoder.finish()]);
        self.gpu.queue.present(frame);
    }
}

/// The frame's render pass. A layer drawing each pixel once through the stencil (a translucent line) takes a reference
/// of its own (`stencil_reference`: no clear needed between such layers), a layer counting in the stencil (a shadow
/// volume) asks for it clear (`clear_stencil`): the pass is then begun again, its stencil cleared, if a layer before
/// left values there
pub struct FramePass<'a> {
    /// The pass under way; None once ended, begun again by `render`
    pass: Option<wgpu::RenderPass<'static>>,
    encoder: &'a mut wgpu::CommandEncoder,
    /// Begins a pass: the first clearing the frame, the next loading it
    begin: &'a dyn Fn(&mut wgpu::CommandEncoder, bool) -> wgpu::RenderPass<'static>,
    /// The stencil holds a reference a layer left
    dirty: bool,
    /// The next reference handed out (1 to 255)
    next: u32,
    /// No pass was begun yet
    first: bool,
}

impl FramePass<'_> {
    /// The pass to record into
    pub fn render(&mut self) -> &mut wgpu::RenderPass<'static> {
        let first = std::mem::replace(&mut self.first, false);

        self.pass.get_or_insert_with(|| (self.begin)(self.encoder, first))
    }

    /// A stencil reference no layer of the pass used yet, for a layer drawing each pixel once (`NotEqual` to it, then
    /// `Replace`d by it); the pass begun again once the 255 are used
    pub fn stencil_reference(&mut self) -> u32 {
        if self.next > 255 {
            self.restart();
        }
        self.dirty = true;
        self.next += 1;

        self.next - 1
    }

    /// A clear stencil, for a layer counting in it and leaving it clear (a shadow volume)
    pub fn clear_stencil(&mut self) {
        if self.dirty {
            self.restart();
        }
    }

    /// A clear stencil for a layer leaving its own values in it (the finest level of 3D Tiles drawn at each pixel): the
    /// next layer asking for the stencil gets a new pass
    pub fn own_stencil(&mut self) {
        self.clear_stencil();
        self.dirty = true;
        self.next = 256;
    }

    /// Ends the pass: the next `render` begins another, its stencil cleared
    fn restart(&mut self) {
        self.pass = None;
        self.dirty = false;
        self.next = 1;
    }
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

/// Layer `k` of `layers` (None for a raster layer) and the raster layer draped on it (`Layer::drape`), when that one is
/// on the map
fn layer_and_drape(layers: &mut [(u32, Slot)], k: usize) -> Option<(&mut dyn Layer, Option<&RasterSource>)> {
    let (before, rest) = layers.split_at_mut(k);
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
