//! The drawing half of a 3D Tiles layer: its meshes (the finest tiles, their stand-in parents sorted by the
//! stencil), their points, their picking pass

use super::shaders::{DepthUniforms, LightUniforms, MeshUniforms, PickUniforms};
use super::state::State;
use super::{Tiles3dLayer, gpu};
use crate::layer::Frame;
use crate::render::drape::{self, Drape};
use crate::render::gl;
use crate::render::overlay::PICK_ID_MAX;
use crate::render::points::{ColorBy, Draw, Look};
use crate::render::raster::RasterSource;
use geo::view::camera::{self, View};
use glam::{DVec2, DVec3};
use glow::HasContext;

/// The tile's frame to the program in use (`shaders::FACE`), in one call: its anchor's up and height over the
/// ellipsoid, a number of the tile's own (`tile`: its index in the tree, the same from frame to frame), its drape
/// (`table`: its table, once built; `drape_rows`). A tile is drawn by a few calls (hundreds a frame over a city): each
/// uniform set costs as much as a draw
fn set_anchor(
    gl: &glow::Context,
    frame: Option<&glow::UniformLocation>,
    anchor: DVec3,
    tile: usize,
    table: Option<&Drape>,
) {
    let g = geo::body::geodesy::from_ecef(anchor);
    let [_, _, up] = geo::body::geodesy::enu(g.x, g.y);
    let drape = table.and_then(|t| Some((t.table()?, t)));
    let ((first, level), rows) = drape.map_or((((0, 0), 0.0), [0.0; 8]), |(((x, y), level), t)| {
        (((x, y), f32::from(level) + 1.0), drape_rows(|m| t.cells(m), anchor))
    });
    let mut values = [0.0; 16];

    values[..8].copy_from_slice(&[
        up.x as f32,
        up.y as f32,
        up.z as f32,
        g.z as f32,
        (tile % 4096) as f32,
        level,
        first.0 as f32,
        first.1 as f32,
    ]);
    values[8..].copy_from_slice(&rows);

    // SAFETY: a uniform of the program in use
    unsafe { gl.uniform_4_f32_slice(frame, &values) };
}

/// The drape's rows of a tile's frame (`shaders::VERTEX`'s `v_drape`): the anchor's cells in the table (`cells` of a
/// Mercator point) and their change by metre along the ECEF axes (central differences over a metre), x then y, the
/// mesh's offsets added in f32 as small numbers. Linear over the tile: Mercator's curvature puts a point 500 m from
/// the anchor some 2 cm off, 1 km away 9 cm
fn drape_rows(cells: impl Fn(DVec2) -> DVec2, anchor: DVec3) -> [f32; 8] {
    let at = |p: DVec3| {
        let g = geo::body::geodesy::from_ecef(p);

        cells(camera::mercator(g.x, g.y))
    };
    let d = |axis: DVec3| (at(anchor + axis) - at(anchor - axis)) / 2.0;
    let (dx, dy, dz) = (d(DVec3::X), d(DVec3::Y), d(DVec3::Z));
    let a = at(anchor);

    [dx.x, dy.x, dz.x, a.x, dx.y, dy.y, dz.y, a.y].map(|v| v as f32)
}

/// The state the last tile set in `draw_meshes`: whether it read its features' colors, its last primitive's texture
/// (`Unset` before the first), the active texture unit (0, `glow::TEXTURE0` + it)
#[derive(Default)]
struct Last {
    by_feature: Option<bool>,
    texture: Bound,
    unit: u32,
}

impl Last {
    /// Makes texture unit `unit` the active one, if it is not already
    fn activate(&mut self, gl: &glow::Context, unit: u32) {
        if self.unit != unit {
            // SAFETY: a state change on the live context
            unsafe { gl.active_texture(glow::TEXTURE0 + unit) };
            self.unit = unit;
        }
    }
}

/// A texture bound by the last primitive drawn: none yet, or this one (a primitive's may be none)
#[derive(Default, PartialEq)]
enum Bound {
    #[default]
    Unset,
    Texture(Option<glow::Texture>),
}

impl Tiles3dLayer {
    /// Draws the selected tiles, then the stand-in parents where no finer tile was drawn. The stencil holds the finest
    /// level drawn at each pixel: 255 for the selected tiles, depth + 1 for a parent, which passes only over coarser
    /// values (its own fragments included, so its surface still sorts by depth)
    pub(super) fn draw_meshes(
        &self,
        gl: &glow::Context,
        view: &View,
        tiles: &[usize],
        backfill: &[usize],
        drape: Option<(&RasterSource, super::DrapeStyle)>,
    ) {
        let MeshUniforms {
            matrix,
            texture,
            textured,
            opacity,
            color,
            feature_colors,
            by_feature,
            facades,
            drape_all,
            frame,
        } = &self.uniforms;
        let _depth = gl::DepthState::solid(gl);

        // SAFETY: draws with objects owned by this layer
        unsafe {
            gl.use_program(Some(self.program));
            gl.uniform_1_i32(texture.as_ref(), 0);
            gl.uniform_1_i32(feature_colors.as_ref(), 1);
            gl.uniform_1_f32(opacity.as_ref(), self.opacity);
            gl.uniform_1_i32(facades.as_ref(), i32::from(self.facades));
            if let Some((source, style)) = drape {
                gl.uniform_1_i32(drape_all.as_ref(), i32::from(style.all_faces));
                drape::bind_colors(gl, &self.color_uniforms, source, style.opacity * self.opacity);
            }

            let [r, g, b] = self.color.unwrap_or([1.0; 3]);

            gl.uniform_4_f32(color.as_ref(), r, g, b, if self.color.is_some() { 1.0 } else { 0.0 });
            gl.active_texture(glow::TEXTURE0);
            // Layers drawn before may have left counts in the stencil
            gl.clear_stencil(0);
            gl.clear(glow::STENCIL_BUFFER_BIT);
            gl.enable(glow::STENCIL_TEST);
            gl.stencil_op(glow::KEEP, glow::KEEP, glow::REPLACE);
            gl.stencil_func(glow::ALWAYS, 255, 0xff);

            // What the last tile set, not sent again while it stays the same
            let mut last = Last::default();
            let levels = backfill
                .iter()
                .map(|&i| (i, Some((self.tree.nodes[i].depth + 1).min(254) as i32)));

            for (i, level) in tiles.iter().map(|&i| (i, None)).chain(levels) {
                let Some(State::Ready(mesh)) = self.states.get(i) else {
                    continue;
                };

                if let Some(level) = level {
                    gl.stencil_func(glow::GEQUAL, level, 0xff);
                }

                let m = view.view_proj * view.ecef_matrix(mesh.anchor);

                gl.uniform_matrix_4_f32_slice(matrix.as_ref(), false, &gl::mat4(&m));

                let table = drape.and_then(|_| self.tables.get(i)?.as_ref());

                if let Some(table) = table {
                    last.activate(gl, gl::unit::COLOR_PAGE);
                    table.bind_color_table(gl);
                }
                set_anchor(gl, frame.as_ref(), mesh.anchor, i, table);

                // The tile's features' colors, once it has them (until then, the layer's color)
                let colors = mesh
                    .colors
                    .filter(|_| self.feature_colors.is_some() && mesh.colors_version > 0);

                if last.by_feature != Some(colors.is_some()) {
                    gl.uniform_1_i32(by_feature.as_ref(), i32::from(colors.is_some()));
                    last.by_feature = Some(colors.is_some());
                }
                if colors.is_some() {
                    last.activate(gl, 1);
                    gl.bind_texture(glow::TEXTURE_2D, colors);
                }

                // A primitive's texture and flag sent only when they change (none at all over untextured meshes)
                for p in &mesh.primitives {
                    if last.texture != Bound::Texture(p.texture) {
                        gl.uniform_1_f32(textured.as_ref(), if p.texture.is_some() { 1.0 } else { 0.0 });
                        last.activate(gl, 0);
                        gl.bind_texture(glow::TEXTURE_2D, p.texture);
                        last.texture = Bound::Texture(p.texture);
                    }
                    gl.bind_vertex_array(Some(p.vao));
                    gl.draw_elements(glow::TRIANGLES, p.count, glow::UNSIGNED_INT, 0);
                }
            }
            last.activate(gl, 0);
            gl.bind_vertex_array(None);
            gl.disable(glow::STENCIL_TEST);
        }
    }

    /// The depth of the tiles as `draw_meshes` draws them (the stand-in parents sorted by the stencil the same way),
    /// for the depth passes: no light, no texture, the matrix alone a tile
    pub(super) fn draw_depth_meshes(&self, gl: &glow::Context, view: &View, tiles: &[usize], backfill: &[usize]) {
        let DepthUniforms { matrix } = &self.depth_uniforms;
        let _depth = gl::DepthState::solid(gl);

        // SAFETY: draws with objects owned by this layer
        unsafe {
            gl.use_program(Some(self.depth_program));
            gl.clear_stencil(0);
            gl.clear(glow::STENCIL_BUFFER_BIT);
            gl.enable(glow::STENCIL_TEST);
            gl.stencil_op(glow::KEEP, glow::KEEP, glow::REPLACE);
            gl.stencil_func(glow::ALWAYS, 255, 0xff);

            let levels = backfill
                .iter()
                .map(|&i| (i, Some((self.tree.nodes[i].depth + 1).min(254) as i32)));

            for (i, level) in tiles.iter().map(|&i| (i, None)).chain(levels) {
                let Some(State::Ready(mesh)) = self.states.get(i) else {
                    continue;
                };

                if let Some(level) = level {
                    gl.stencil_func(glow::GEQUAL, level, 0xff);
                }

                let m = view.view_proj * view.ecef_matrix(mesh.anchor);

                gl.uniform_matrix_4_f32_slice(matrix.as_ref(), false, &gl::mat4(&m));
                for p in &mesh.primitives {
                    gl.bind_vertex_array(Some(p.vao));
                    gl.draw_elements(glow::TRIANGLES, p.count, glow::UNSIGNED_INT, 0);
                }
            }
            gl.bind_vertex_array(None);
            gl.disable(glow::STENCIL_TEST);
        }
    }

    /// The lit windows of the untextured meshes' walls at night (`night`: how dark, 0 to 1), added on the very faces the
    /// frame drew (the tiles selected and their stand-ins: the same matrices, the same depths)
    pub(super) fn draw_lit_windows(&self, frame: &Frame, night: f32) {
        let gl = frame.gl;
        let LightUniforms {
            matrix,
            night: night_u,
            frame: frame_u,
        } = &self.light_uniforms;

        gl::begin_lights(gl);
        gl::lights_on_drawn(gl);
        // SAFETY: draws with objects owned by this layer; the state set back by `end_lights`
        unsafe {
            gl.use_program(Some(self.lights_program));
            gl.uniform_1_f32(night_u.as_ref(), night);
            for &i in self.selection.draw.iter().chain(&self.selection.backfill) {
                let Some(State::Ready(mesh)) = self.states.get(i) else {
                    continue;
                };
                let m = frame.view.view_proj * frame.view.ecef_matrix(mesh.anchor);

                gl.uniform_matrix_4_f32_slice(matrix.as_ref(), false, &gl::mat4(&m));
                set_anchor(gl, frame_u.as_ref(), mesh.anchor, i, None);
                for p in mesh.primitives.iter().filter(|p| p.texture.is_none()) {
                    gl.bind_vertex_array(Some(p.vao));
                    gl.draw_elements(glow::TRIANGLES, p.count, glow::UNSIGNED_INT, 0);
                }
            }
            gl.bind_vertex_array(None);
        }
        gl::end_lights(gl);
    }

    /// Draws the points of the tiles drawn (and of their stand-ins): their colors, lit by their normals, at
    /// `point_size`
    pub(super) fn draw_points(
        &self,
        gl: &glow::Context,
        view: &View,
        pixel_ratio: f64,
        tiles: &[usize],
        backfill: &[usize],
    ) {
        let Some(program) = &self.points else {
            return;
        };
        let draws: Vec<Draw> = tiles
            .iter()
            .chain(backfill)
            .filter_map(|&i| match self.states.get(i) {
                Some(State::Ready(mesh)) => Some(mesh),
                _ => None,
            })
            .flat_map(|mesh| {
                let g = geo::body::geodesy::from_ecef(mesh.anchor);
                let up = geo::body::geodesy::enu(g.x, g.y)[2];
                let matrix = view.view_proj * view.ecef_matrix(mesh.anchor);

                mesh.points.iter().map(move |points| Draw {
                    points,
                    matrix,
                    up,
                    base: g.z,
                    spacing: 0.0,
                })
            })
            .collect();

        if draws.is_empty() {
            return;
        }

        let look = Look {
            color_by: ColorBy::Rgb,
            size: self.point_size,
            max_size: self.point_size,
            adaptive: false,
            round: true,
            range: [0.0, 1.0],
            classes: false,
            lit: true,
        };

        program.draw(gl, pixel_ratio, &look, &draws, None);
    }

    /// The picking pass: each feature of the tiles drawn its handle, after the handles of the tiles before (24 bits in
    /// all); the tiles and their first handles kept for `pick_feature`
    pub(super) fn draw_pick_meshes(&self, frame: &Frame, layer: u8) {
        let gl = frame.gl;
        let PickUniforms {
            matrix,
            base: base_u,
            count: count_u,
            layer: layer_u,
        } = &self.pick_uniforms;
        let _depth = gl::DepthState::solid(gl);
        let mut picked = self.picked.borrow_mut();

        picked.clear();

        let mut base = 0u32;

        // SAFETY: draws with objects owned by this layer; the state set back after
        unsafe {
            gl.use_program(Some(self.pick_program));
            gl.uniform_1_f32(layer_u.as_ref(), f32::from(layer));
            // Primitives without features: all of their vertices the tile's first handle
            gl.vertex_attrib_1_f32(gpu::FEATURE_ATTRIBUTE, 0.0);
            for &i in self.selection.draw.iter().chain(&self.selection.backfill) {
                let Some(State::Ready(mesh)) = self.states.get(i) else {
                    continue;
                };
                let count = mesh.feature_count.max(1);

                // 24 bits of handles in all
                if base.saturating_add(count) >= PICK_ID_MAX {
                    break;
                }
                picked.push((base, i));

                let m = frame.view.view_proj * frame.view.ecef_matrix(mesh.anchor);

                gl.uniform_matrix_4_f32_slice(matrix.as_ref(), false, &gl::mat4(&m));
                gl.uniform_1_f32(base_u.as_ref(), base as f32);
                gl.uniform_1_f32(count_u.as_ref(), count as f32);
                for p in &mesh.primitives {
                    gl.bind_vertex_array(Some(p.vao));
                    gl.draw_elements(glow::TRIANGLES, p.count, glow::UNSIGNED_INT, 0);
                }
                base += count;
            }
            gl.bind_vertex_array(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_drape_rows_follow_mercator_within_centimetres_over_a_tile() {
        // A table at level 20 over Paris; points 500 m from the anchor (30 m up: a roof) and 1 km
        let n = f64::from(1u32 << 20);
        let anchor_m = camera::mercator(2.3522, 48.8566);
        let first = (anchor_m * n).floor() - DVec2::splat(8.0);
        let cells = |m: DVec2| m * n - first;
        let anchor = geo::body::geodesy::to_ecef(2.3522, 48.8566, 35.0);
        let rows = drape_rows(cells, anchor);
        let [east, north, up] = geo::body::geodesy::enu(2.3522, 48.8566);
        // Metres of a cell there
        let metres = 40_075_016.686 * 48.8566_f64.to_radians().cos() / n;
        let off = |offset: DVec3| {
            let p = offset.as_vec3();
            let linear = DVec2::new(
                f64::from(rows[0] * p.x + rows[1] * p.y + rows[2] * p.z + rows[3]),
                f64::from(rows[4] * p.x + rows[5] * p.y + rows[6] * p.z + rows[7]),
            );
            let g = geo::body::geodesy::from_ecef(anchor + offset);

            (linear - cells(camera::mercator(g.x, g.y))).length() * metres
        };

        assert!(off(north * 500.0 + up * 30.0) < 0.03);
        assert!(off(east * 500.0) < 0.03);
        assert!(off(north * 1000.0) < 0.1);
        assert!(off(DVec3::ZERO) < 1e-3);
    }
}
