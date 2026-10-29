//! The frame loop: the backdrop, the ground (consecutive raster layers composited over the relief) and the layers
//! over it, bottom to top, with the labels placed first and the swipe's columns.

use super::gpu_timing::Part;
use super::{Engine, Slot, shadows};
use crate::layer::{Frame, Layer};
use crate::render::backdrop::globe;
use crate::render::gl;
use crate::render::raster::{DrawContext, RasterSource, STACK};
use crate::render::symbols;
use geo::view::camera::View;
use glow::HasContext;
use wasm_bindgen::prelude::*;

/// The labels' collisions are worked out again at most this often while the camera moves (ms): `MapLibre`'s placement,
/// as long as a label's fade (`symbols::FADE_MS`); in between the labels shown follow the map, their boxes as they
/// were. A camera that stops is placed at once
const PLACE_MS: f64 = symbols::FADE_MS;

#[wasm_bindgen]
impl Engine {
    /// Draws a frame: the backdrop, the ground and the layers over it bottom to top, then the panorama and the
    /// viewshed; returns true while tiles are still loading (a new frame will be asked through `redraw`)
    pub fn render(&mut self) -> bool {
        self.frame += 1;
        self.follow_relief();

        let view = self.camera.view();
        let (w, h) = (
            self.camera.width * self.pixel_ratio,
            self.camera.height * self.pixel_ratio,
        );

        self.gpu_poll();
        self.begin_frame(w, h);

        let (now, moving) = self.camera_motion();
        let preload = self.preload_view();

        self.drawn = Some(view.clone());
        self.gpu_begin(Part::Backdrop);
        self.draw_backdrop(&view);
        self.gpu_end();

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
        let loading = self.draw_slots(&ctx);

        self.redraw_if_relief_arrived();
        #[cfg(feature = "tiles3d")]
        {
            self.gpu_begin(Part::Panorama);
            self.draw_panorama(&view);
            self.gpu_end();
        }
        self.gpu_begin(Part::Viewshed);
        self.draw_viewshed(&view);
        self.gpu_end();

        loading
    }
}

impl Engine {
    /// The sky and the globe base, under everything; both lie as deep as the lowest ground under relief (a canyon at
    /// the horizon shows the halo beyond, not the base)
    fn draw_backdrop(&self, view: &View) {
        let depth = globe::depth(view, self.terrain.as_ref().map(|(_, e)| *e));

        self.sky.draw(&self.gl, view, depth);
        self.globe.draw(&self.gl, view, depth);
    }

    /// Draws the slots bottom to top: each layer over the ground on its own, consecutive raster layers in one
    /// composited pass over the relief, which is prepared before them and finished after; whether tiles are still
    /// loading
    fn draw_slots(&mut self, ctx: &DrawContext) -> bool {
        let mut loading = false;

        self.raster_pass.begin_frame();
        if let Some((terrain, _)) = &mut self.terrain {
            loading |= terrain.prepare(&self.gl, ctx);
        }

        // Taken out while they draw: each layer gets the engine's state, the rasters the relief to drape on
        let mut layers = std::mem::take(&mut self.layers);

        self.place_labels(&mut layers, ctx.view, ctx.now, ctx.moving);

        // The relief's ground under everything even when no raster layer draws it first: the fills lying on it count
        // the ground's depth; the ground's tiles also when a ground layer draws on them (a heat map over vector tiles)
        let on_ground = layers
            .iter()
            .any(|(_, slot)| matches!(slot, Slot::Layer(layer) if layer.draws_on_ground()));

        if (self.terrain.is_some() || on_ground) && !first_rasters_on_ground(&layers) {
            self.gpu_begin(Part::Ground);
            loading |= self.draw_rasters(&mut [], ctx);
            self.gpu_end();
        }

        let mut i = 0;
        // With a sun, the labels wait for the end: the shadows and the night darken all the rest, under them, and the
        // lights go over it (the solid scene drawn again for the shadows needs the layers back)
        let sun = self.shadows.is_some();
        let mut above = Vec::new();

        while i < layers.len() {
            let id = layers[i].0;

            if let Slot::Layer(layer) = &layers[i].1 {
                if sun && layer.above_shadows() {
                    above.push(i);
                } else {
                    self.gpu_begin(Part::Layer(id));

                    let scene = self.scene_depth_for(&mut layers, i, ctx.view);

                    if let Some((layer, drape)) = layer_and_drape(&mut layers, i) {
                        loading |= self.draw_layer(layer, id, ctx.view, scene, drape);
                    }
                    self.gpu_end();
                }
                i += 1;
                continue;
            }

            // Consecutive raster layers: one composited pass (up to STACK layers)
            let mut j = i;

            while j < layers.len() && j - i < STACK && matches!(layers[j].1, Slot::Raster(_)) {
                j += 1;
            }

            self.gpu_begin(Part::Ground);
            loading |= self.draw_rasters(&mut layers[i..j], ctx);
            self.gpu_end();
            i = j;
        }
        if sun {
            self.layers = layers;
            self.gpu_begin(Part::Shadows);
            self.draw_shadows(ctx.view);
            self.gpu_end();
            layers = std::mem::take(&mut self.layers);
            for k in above {
                let id = layers[k].0;

                self.gpu_begin(Part::Layer(id));

                let scene = self.scene_depth_for(&mut layers, k, ctx.view);

                if let Some((layer, drape)) = layer_and_drape(&mut layers, k) {
                    loading |= self.draw_layer(layer, id, ctx.view, scene, drape);
                }
                self.gpu_end();
            }
        }
        self.layers = layers;
        if let Some((terrain, _)) = &self.terrain {
            terrain.finish(&self.redraw);
        }

        loading
    }

    /// Draws consecutive raster layers in one composited pass over the relief, each in its columns of the canvas (all
    /// of it, or its side of the swipe); whether tiles are still loading
    fn draw_rasters(&mut self, slots: &mut [(u32, Slot)], ctx: &DrawContext) -> bool {
        let mut loading = false;
        let mut stack: Vec<&mut RasterSource> = slots
            .iter_mut()
            .filter_map(|(id, slot)| match slot {
                Slot::Raster(source) => {
                    source.clip = self.swipe_columns(*id).unwrap_or(crate::render::raster::UNCLIPPED);

                    Some(source.as_mut())
                }
                Slot::Layer(_) => None,
            })
            .collect();

        for source in &mut stack {
            loading |= source.prepare(&self.gl, ctx);
        }
        // The rasters off the ground load their tiles as the ground's (for the 3D layers they are draped on), drawn
        // by no pass; a stack of them alone draws nothing (the ground under it is drawn before, if it needs one)
        let (mut stack, off): (Vec<_>, Vec<_>) = stack.into_iter().partition(|source| source.options.ground);

        for source in &off {
            source.finish(&self.redraw);
        }
        if stack.is_empty() {
            return loading;
        }

        let terrain = self
            .terrain
            .as_mut()
            .map(|(source, exaggeration)| (source, *exaggeration));
        let fog = self.sky.atmosphere.map(|a| a.fog(ctx.view));
        let (frame, fade) = (self.frame, self.loading.fade_ms);

        self.raster_pass
            .draw(&self.gl, ctx.view, &mut stack, terrain, frame, ctx.now, fade, fog);
        for source in &stack {
            source.finish(&self.redraw);
        }

        loading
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

    /// Draws a layer over the ground, in its columns of the canvas only if it is a layer of the swipe; whether it is
    /// still loading
    fn draw_layer(
        &self,
        layer: &mut dyn Layer,
        id: u32,
        view: &View,
        scene_depth: Option<glow::Texture>,
        drape: Option<&RasterSource>,
    ) -> bool {
        let ground_depth = layer
            .wants_ground_depth(self.camera.zoom)
            .then(|| self.ground_depth(view))
            .flatten();

        self.in_columns(id, || {
            layer.draw(&Frame {
                ground_depth,
                scene_depth,
                drape,
                ..self.frame_state(view)
            })
        })
    }

    /// The solid scene's depth for layer `k` of the frame's `layers` if it asks for it (`Layer::wants_scene_depth`):
    /// the shadows' if they drew it this frame, else drawn once a frame, the layers given back to the engine meanwhile
    /// (out of it, the solid scene would be the ground alone)
    fn scene_depth_for(&mut self, layers: &mut Vec<(u32, Slot)>, k: usize, view: &View) -> Option<glow::Texture> {
        if !matches!(&layers[k].1, Slot::Layer(layer) if layer.wants_scene_depth()) {
            return None;
        }
        self.layers = std::mem::take(layers);

        let depth = self.camera_depth(view);

        *layers = std::mem::take(&mut self.layers);

        depth
    }

    /// Runs `draw` in the columns of the canvas of layer `id` if it is a layer of the swipe (a scissor), else over all
    /// of it
    pub(crate) fn in_columns<R>(&self, id: u32, draw: impl FnOnce() -> R) -> R {
        let columns = self.swipe_columns(id);

        if let Some([from, to]) = columns {
            let height = (self.camera.height * self.pixel_ratio).ceil() as i32;
            let from = from.max(0.0) as i32;
            let to = to.min((self.camera.width * self.pixel_ratio).ceil() as f32) as i32;

            // SAFETY: state change on the live context, set back below
            unsafe {
                self.gl.enable(glow::SCISSOR_TEST);
                self.gl.scissor(from, 0, (to - from).max(0), height);
            }
        }

        let result = draw();

        if columns.is_some() {
            // SAFETY: state change on the live context
            unsafe { self.gl.disable(glow::SCISSOR_TEST) };
        }

        result
    }

    /// The columns of the canvas a layer of the swipe shows in (device pixels from the left), None for the others
    fn swipe_columns(&self, id: u32) -> Option<[f32; 2]> {
        let swipe = self.swipe.as_ref()?;
        let x = (swipe.x * self.pixel_ratio) as f32;
        let right = if swipe.layers.contains(&id) {
            swipe.right
        } else if swipe.others.contains(&id) {
            !swipe.right
        } else {
            return None;
        };

        Some(if right { [x, 1e9] } else { [-1e9, x] })
    }

    /// Sets the state every layer starts from, whatever the last frame or a picking pass left (`gl::reset_state`: the
    /// far side of the globe faces away and is culled), then clears the canvas (the depth written, no scissor: all of
    /// it is cleared)
    fn begin_frame(&self, w: f64, h: f64) {
        let gl = &self.gl;

        gl::reset_state(gl);

        // SAFETY: frame setup on the live context
        unsafe {
            gl.viewport(0, 0, w.round() as i32, h.round() as i32);

            let [r, g, b] = self.background;

            gl.clear_color(r, g, b, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT | glow::STENCIL_BUFFER_BIT);
        }
    }

    /// Places the labels before drawing, from the top layer down: a label shows only where none placed before it does.
    /// In full every `PLACE_MS` at most while the camera is `moving` (a frame asked for while a layer waits for it),
    /// at `now`
    fn place_labels(&mut self, layers: &mut [(u32, Slot)], view: &View, now: f64, moving: bool) {
        let (width, height) = (self.camera.width, self.camera.height);
        let mut grid = self
            .label_grid
            .take()
            .unwrap_or_else(|| geo::collision::Grid::new(width, height));

        let full = !moving || now - self.placed_at >= PLACE_MS;
        let mut waiting = false;

        grid.reset(width, height);
        {
            let frame = self.frame_state(view);

            for (_, slot) in layers.iter_mut().rev() {
                if let Slot::Layer(layer) = slot {
                    waiting |= layer.place(&frame, &mut grid, full);
                }
            }
        }
        if full {
            self.placed_at = now;
        }
        if waiting {
            (self.redraw)();
        }
        self.label_grid = Some(grid);
    }

    /// What a layer gets to draw a frame of this view (`Layer::draw`, `Layer::draw_pick`)
    pub(super) fn frame_state<'a>(&'a self, view: &'a View) -> Frame<'a> {
        Frame {
            gl: &self.gl,
            raw: &self.raw,
            camera: &self.camera,
            view,
            pixel_ratio: self.pixel_ratio,
            number: self.frame,
            loading: self.loading,
            relief: self.terrain.as_ref().map(|(source, e)| (source, *e)),
            ground: &self.raster_pass,
            fog: self.sky.atmosphere.map(|a| a.fog(view)),
            night: self.shadows.as_ref().map_or(0.0, shadows::Shadows::night),
            glyphs: self.glyphs.as_ref().map(|g| (g.texture, g.size)),
            icons: self.icons.as_ref().map(|i| (i.texture, i.size)),
            ground_depth: None,
            scene_depth: None,
            drape: None,
        }
    }

    /// The solid scene's depth from the camera this frame (the layers in the engine): the shadows' if they drew it, else
    /// drawn on the first call of the frame; none if its target cannot be made. The labels hidden by the buildings, the
    /// panorama and the viewshed share it: each drew its own before
    pub(super) fn camera_depth(&self, view: &View) -> Option<glow::Texture> {
        self.shadows
            .as_ref()
            .and_then(|s| s.screen_depth(self.frame))
            .or_else(|| self.depth_once(&self.scene_depth, view))
    }

    /// The depth of the relief's ground this frame, drawn on the first call of the frame (the layers out while they
    /// draw: the ground alone); none without relief or if its target cannot be made
    fn ground_depth(&self, view: &View) -> Option<glow::Texture> {
        self.terrain.as_ref()?;
        self.depth_once(&self.ground_depth, view)
    }

    /// The solid scene's depth into `held`'s target, drawn once a frame (`draw_solid_depth`)
    fn depth_once(&self, held: &std::cell::RefCell<(gl::DepthTarget, u64)>, view: &View) -> Option<glow::Texture> {
        let mut held = held.borrow_mut();
        let size = (
            (self.camera.width * self.pixel_ratio).round() as i32,
            (self.camera.height * self.pixel_ratio).round() as i32,
        );
        let (framebuffer, texture) = held.0.at(&self.gl, size).ok()?;

        if held.1 != self.frame {
            held.1 = self.frame;
            // SAFETY: an offscreen pass on the live context, the default framebuffer and the frame's state set back
            unsafe {
                self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
                self.gl.viewport(0, 0, size.0, size.1);
                self.draw_solid_depth(view);
                self.gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            }
            gl::reset_state(&self.gl);
        }

        Some(texture)
    }
}

/// Whether the first slots, consecutive raster layers drawn in one pass (`draw_rasters`), put anything on the ground:
/// else the ground is drawn alone under them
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
