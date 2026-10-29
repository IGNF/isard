//! The drawing half of a vector tiles layer: each sublayer over every tile in view, its fills, lines, circles or
//! blocks (and their windows at night), as `Layer::draw`, `draw_pick` and `draw_lights` ask

use super::programs::{
    FILL_PATTERN_UNIT, FillPatternUniforms, GROUND_DEPTH_UNIT, LINE_PATTERN_UNIT, bind_atlas, pattern_origin,
    set_pattern_zoom,
};
use super::tile::Tile;
use super::{STREET_GLOW_PX, Sublayer, TILE_PIECE_ATTRIBUTES, TILE_PIECE_STRIDE, VectorLayer};
use crate::layer::Frame;
use crate::render::extrusions::{self, BlockProgram, PatternUniforms};
use crate::render::features::circles::{self, CircleUniforms};
use crate::render::features::fills::{self, FillUniforms};
use crate::render::features::lines::{self, LineUniforms};
use crate::render::features::{Features, LayerStyle};
use crate::render::gl::{self, DepthState};
use crate::render::overlay::{self, LINE_DEPTH_BIAS, RELIEF_SEGMENTS};
use glow::HasContext;

impl VectorLayer {
    /// Draws the fills of sublayer `s` over every tile in view
    pub(super) fn draw_fills(&self, frame: &Frame, s: usize, sublayer: &Sublayer) {
        let style = &sublayer.style;
        let &Frame {
            gl,
            camera,
            view,
            pixel_ratio,
            relief,
            ..
        } = frame;
        let volume = relief.is_some();
        let fill = &self.fill;
        let FillUniforms {
            matrix,
            center_hi,
            center_lo,
            heights,
            volume: volume_u,
        } = &fill.uniforms;
        let FillPatternUniforms {
            atlas_size,
            pattern_zoom,
            pattern_center,
            zoom_fraction,
            translate,
            ground,
            inverse,
            screen,
            world_size,
            ..
        } = &fill.patterns;
        let ((xh, xl), (yh, yl)) = (overlay::split(camera.center.x), overlay::split(camera.center.y));

        let ranges = |t: &Tile| Some(t.fill_ranges(s, volume)).filter(|r| t.shown.0 && r[0].1 > r[0].0);

        if !self.tiles.values().any(|t| ranges(t).is_some()) {
            return;
        }
        // SAFETY: uniforms on the program in use
        unsafe {
            gl.use_program(Some(fill.program));
            gl.uniform_matrix_4_f32_slice(matrix.as_ref(), false, &gl::mat4(&view.view_proj));
            gl.uniform_2_f32(center_hi.as_ref(), xh, yh);
            gl.uniform_2_f32(center_lo.as_ref(), xl, yl);
            gl.uniform_1_i32(volume_u.as_ref(), i32::from(volume));
            // The patterns, and the camera center in pixels of the world at the whole zoom under the camera's and at the
            // next, worked out in f64 (modulo 65536: exact in the shader)
            bind_atlas(frame, FILL_PATTERN_UNIT, atlas_size.as_ref());
            let whole = set_pattern_zoom(frame, pattern_zoom.as_ref(), zoom_fraction.as_ref());
            gl.uniform_4_f32_slice(pattern_center.as_ref(), &pattern_origin(camera.center, whole));
            let [tx, ty] = sublayer.clip_translation(frame.camera.bearing, (frame.camera.width, frame.camera.height));

            gl.uniform_2_f32(translate.as_ref(), tx, ty);
            // Over the relief on a flat view, the ground under each pixel from its depth (`Frame::ground_depth`)
            let ground_depth = frame.ground_depth.filter(|_| view.globe.factor <= 0.0);

            gl.uniform_1_i32(ground.as_ref(), i32::from(ground_depth.is_some()));
            gl.active_texture(glow::TEXTURE0 + GROUND_DEPTH_UNIT);
            gl.bind_texture(glow::TEXTURE_2D, ground_depth);
            gl.active_texture(glow::TEXTURE0);
            gl.uniform_matrix_4_f32_slice(inverse.as_ref(), false, &gl::mat4(&view.inverse));
            gl.uniform_2_f32(
                screen.as_ref(),
                (camera.width * pixel_ratio) as f32,
                (camera.height * pixel_ratio) as f32,
            );
            gl.uniform_1_f32(world_size.as_ref(), view.world_size as f32);
            fill.projection.set(gl, view);
            gl.disable(glow::CULL_FACE);
        }
        // The sublayer's style, once for all its tiles; each tile then gives its prisms' heights and binds its features'
        // textures
        Features::set_uniforms(gl, &fill.features, camera.zoom, pixel_ratio, style, None);
        fill.features.zoom_colors(gl, true);

        let draw = || {
            for (tile, ranges) in self.tiles.values().filter_map(|t| Some((t, ranges(t)?))) {
                tile.features.bind_textures(gl, false);
                // SAFETY: a uniform of the program in use, a vertex array owned by the tile
                unsafe {
                    gl.uniform_2_f32(heights.as_ref(), tile.heights.0 as f32, tile.heights.1 as f32);
                    gl.bind_vertex_array(Some(tile.fill_vao));
                }
                fills::draw_ranges(gl, &[&ranges]);
            }
        };

        if volume {
            fills::draw_volume(gl, draw);
        } else {
            draw();
        }
        // SAFETY: state set back on the live context
        unsafe {
            gl.bind_vertex_array(None);
            gl.enable(glow::CULL_FACE);
        }
    }

    /// Draws the lines of sublayer `s` over every tile in view; `pick`: the picking pass, with this layer number;
    /// `glow`: as light at night, this color and strength, wider than the lines (the caller adds it to the frame)
    pub(super) fn draw_lines(
        &self,
        frame: &Frame,
        s: usize,
        sublayer: &Sublayer,
        pick: Option<u8>,
        glow: Option<[f32; 4]>,
    ) {
        let &Frame {
            gl,
            camera,
            pixel_ratio,
            relief,
            ..
        } = frame;
        let line = &self.line;
        let LineUniforms {
            segments,
            dash,
            layer,
            pick: pick_u,
            slop,
            pick_base,
            cap,
            glow: glow_u,
            ..
        } = &line.uniforms;
        let parts = if relief.is_some() { RELIEF_SEGMENTS } else { 1 };
        let ranges = |t: &Tile| t.line_ranges.get(s).copied().filter(|r| r.1 > r.0);

        if !self.tiles.values().any(|t| t.shown.1 && ranges(t).is_some()) {
            return;
        }

        // Translucent: each pixel blended once, across the tiles (the joins overlap, and the lines cut at a tile's
        // edge meet there)
        let translucent = pick.is_none()
            && glow.is_none()
            && (sublayer.style.translucent() || self.tiles.values().any(|t| t.translucent(s)));

        // SAFETY: state changes on the live context, set back below
        unsafe {
            if translucent {
                gl.clear_stencil(0);
                gl.clear(glow::STENCIL_BUFFER_BIT);
                gl.enable(glow::STENCIL_TEST);
                gl.stencil_func(glow::EQUAL, 0, 0xff);
                gl.stencil_op(glow::KEEP, glow::KEEP, glow::INCR);
            }
        }

        // The view and the sublayer's style, once for all its tiles; each tile then gives its origin, drape, first
        // picking id and textures
        line.overlay.begin_view(frame, LINE_DEPTH_BIAS);
        // SAFETY: uniforms on the program in use (`begin_view`)
        unsafe {
            gl.uniform_1_i32(segments.as_ref(), parts);
            gl.uniform_4_f32_slice(dash.as_ref(), &sublayer.dash);
            gl.uniform_1_i32(cap.as_ref(), i32::from(sublayer.cap.min(2)));
            gl.uniform_1_i32(line.joins.join.as_ref(), i32::from(sublayer.join.min(2)));
            gl.uniform_1_f32(line.joins.miter_limit.as_ref(), sublayer.miter_limit);
            let [tx, ty] = sublayer.clip_translation(frame.camera.bearing, (frame.camera.width, frame.camera.height));

            gl.uniform_2_f32(line.joins.translate.as_ref(), tx, ty);
            bind_atlas(frame, LINE_PATTERN_UNIT, line.joins.atlas_size.as_ref());
            gl.uniform_1_f32(layer.as_ref(), f32::from(pick.unwrap_or(0)));
            gl.uniform_1_i32(pick_u.as_ref(), i32::from(pick.is_some()));
            let extra = if glow.is_some() {
                (STREET_GLOW_PX * pixel_ratio) as f32
            } else if pick.is_some() {
                lines::PICK_SLOP
            } else {
                0.0
            };

            gl.uniform_1_f32(slop.as_ref(), extra);
            gl.uniform_4_f32_slice(glow_u.as_ref(), &glow.unwrap_or([0.0; 4]));
        }
        Features::set_uniforms(gl, &line.features, camera.zoom, pixel_ratio, &sublayer.style, None);
        line.features.zoom_colors(gl, true);

        // Tiles out of view are skipped (their features still count for the picking ids)
        for (tile, first) in self.tiles_with_ids() {
            let Some(range) = ranges(tile).filter(|_| tile.shown.1) else {
                continue;
            };

            line.overlay.begin_batch(frame, tile.origin, &tile.drape);

            // SAFETY: draw with objects owned by this layer and its tile
            unsafe {
                gl.uniform_1_u32(pick_base.as_ref(), first);
                gl.active_texture(glow::TEXTURE0 + lines::LINES_UNIT);
                gl.bind_texture(glow::TEXTURE_2D, Some(tile.line_table));
                // Leaves the first unit active
                tile.features.bind_textures(gl, false);
                gl.bind_vertex_array(Some(tile.line_vao));
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(tile.line_buffer));
                gl::draw_instances(gl, &TILE_PIECE_ATTRIBUTES, TILE_PIECE_STRIDE, 2 * (parts + 1), &[range]);
            }
        }
        // SAFETY: state set back on the live context
        unsafe {
            gl.bind_vertex_array(None);
            gl.disable(glow::STENCIL_TEST);
        }
    }

    /// The tiles in their order, each with the first picking id of its features (those of the tiles before it count,
    /// in view or not)
    pub(super) fn tiles_with_ids(&self) -> impl Iterator<Item = (&Tile, u32)> {
        self.tiles.values().scan(0u32, |base, tile| {
            let first = *base;

            *base = base.wrapping_add(tile.features.count as u32);

            Some((tile, first))
        })
    }

    /// Draws the circles of sublayer `s` over every tile in view, facing the screen; `pick`: the picking pass, with
    /// this layer number
    pub(super) fn draw_circles(&self, frame: &Frame, s: usize, sublayer: &Sublayer, pick: Option<u8>) {
        let &Frame {
            gl,
            camera,
            pixel_ratio,
            ..
        } = frame;
        let circle = &self.circle;
        let CircleUniforms {
            on_ground,
            layer,
            pick: pick_u,
            slop,
            pick_base,
        } = &circle.uniforms;
        let ranges = |t: &Tile| t.circle_ranges.get(s).copied().filter(|r| r.1 > r.0);

        if !self.tiles.values().any(|t| t.shown.1 && ranges(t).is_some()) {
            return;
        }

        circle.overlay.begin_view(frame, circles::DEPTH_BIAS);
        // SAFETY: uniforms on the program in use (`begin_view`)
        unsafe {
            gl.uniform_1_f32(on_ground.as_ref(), 0.0);
            gl.uniform_1_f32(layer.as_ref(), f32::from(pick.unwrap_or(0)));
            gl.uniform_1_i32(pick_u.as_ref(), i32::from(pick.is_some()));
            gl.uniform_1_f32(slop.as_ref(), if pick.is_some() { circles::PICK_SLOP } else { 0.0 });
        }
        Features::set_uniforms(gl, &circle.features, camera.zoom, pixel_ratio, &sublayer.style, None);
        // The second color is the stroke's, not the color at the end of the tile's zooms
        circle.features.zoom_colors(gl, false);

        for (tile, first) in self.tiles_with_ids() {
            let Some(range) = ranges(tile).filter(|_| tile.shown.1) else {
                continue;
            };

            circle.overlay.begin_batch(frame, tile.origin, &tile.drape);
            // SAFETY: draw with objects owned by this layer and its tile
            unsafe {
                gl.uniform_1_u32(pick_base.as_ref(), first);
                tile.features.bind_textures(gl, false);
                gl.bind_vertex_array(Some(tile.circle_vao));
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(tile.circle_buffer));
                gl::draw_instances(gl, &circles::ATTRIBUTES, circles::STRIDE, 4, &[range]);
            }
        }
        // SAFETY: state set back on the live context
        unsafe { gl.bind_vertex_array(None) };
    }

    /// Draws the blocks of sublayer `s` over every tile in view (depth tested and written); `pick`: the picking pass,
    /// with this layer number
    pub(super) fn draw_blocks(&self, frame: &Frame, s: usize, style: &LayerStyle, pick: Option<u8>) {
        self.draw_blocks_with(&self.block, frame, s, style, pick);
    }

    /// Draws the blocks of sublayer `s` with `block` (the blocks' program, or their windows')
    pub(super) fn draw_blocks_with(
        &self,
        block: &BlockProgram,
        frame: &Frame,
        s: usize,
        style: &LayerStyle,
        pick: Option<u8>,
    ) {
        let &Frame {
            gl,
            camera,
            view,
            pixel_ratio,
            relief,
            ..
        } = frame;
        let pick_base = &block.uniforms.pick_base;

        block.begin(frame, pick, 0.0, self.facades);
        // SAFETY: a uniform of the program in use (no network colors the vector tiles' blocks)
        unsafe { gl.uniform_1_i32(block.uniforms.linked.as_ref(), 0) };
        Features::set_uniforms(gl, &block.features, camera.zoom, pixel_ratio, style, None);
        block.features.zoom_colors(gl, true);

        let PatternUniforms {
            atlas_size,
            pattern_zoom,
            pattern_origin: origin_at,
            zoom_fraction,
        } = &block.patterns;

        bind_atlas(frame, extrusions::BLOCK_PATTERN_UNIT, atlas_size.as_ref());
        let whole = set_pattern_zoom(frame, pattern_zoom.as_ref(), zoom_fraction.as_ref());

        // Tiles out of view are skipped (their features still count for the picking ids)
        for (tile, first) in self.tiles_with_ids() {
            let Some((start, end)) = tile.block_ranges.get(s).copied().filter(|r| tile.shown.2 && r.1 > r.0) else {
                continue;
            };

            block.anchor.set_origin(gl, view, tile.origin);
            // SAFETY: a uniform of the program in use
            unsafe { gl.uniform_4_f32_slice(origin_at.as_ref(), &pattern_origin(tile.origin, whole)) };
            tile.drape.bind(gl, &block.drape, relief);
            // Leaves the first unit active: the values and the ramp bound too (the shader reads them, uncolored)
            tile.features.bind_textures(gl, true);
            // SAFETY: draw with objects owned by this layer and its tile
            unsafe {
                gl.uniform_1_u32(pick_base.as_ref(), first);
                gl.bind_vertex_array(Some(tile.block_vao));
                gl.draw_elements(
                    glow::TRIANGLES,
                    (end - start) as i32,
                    glow::UNSIGNED_INT,
                    start as i32 * 4,
                );
            }
        }
        // SAFETY: state set back on the live context
        unsafe { gl.bind_vertex_array(None) };
    }

    /// Draws a raised sublayer: its blocks hide one another and what is drawn after them; translucent, the depth first,
    /// so that each pixel shows its nearest face only
    pub(super) fn draw_raised(&self, frame: &Frame, s: usize, style: &LayerStyle) {
        let gl = frame.gl;
        let translucent = style.translucent() || self.tiles.values().any(|t| t.translucent(s));
        let depth = DepthState::solid(gl);

        if translucent {
            // SAFETY: state changes on the live context, set back below and by the guard
            unsafe { gl.color_mask(false, false, false, false) };
            self.draw_blocks(frame, s, style, None);
            // SAFETY: state changes on the live context (the colors written again, only where the depth just drawn is),
            // set back by the guard
            unsafe {
                gl.color_mask(true, true, true, true);
                gl.depth_func(glow::EQUAL);
                gl.depth_mask(false);
            }
        }
        self.draw_blocks(frame, s, style, None);
        drop(depth);
    }
}
