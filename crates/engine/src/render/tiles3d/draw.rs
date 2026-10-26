//! The drawing half of a 3D Tiles layer: its meshes (the finest tiles, their stand-in parents sorted by the
//! stencil), their points, their picking pass

use super::shaders::{MeshUniforms, PickUniforms};
use super::state::State;
use super::{Tiles3dLayer, gpu};
use crate::layer::Frame;
use crate::render::gl;
use crate::render::overlay::PICK_ID_MAX;
use crate::render::points::{ColorBy, Draw, Look};
use geo::view::camera::View;
use glow::HasContext;

/// Toward the light at an ECEF point, ECEF axes: from the north-west and above, as the shading of maps
fn light_at(anchor: glam::DVec3) -> glam::DVec3 {
    let g = geo::body::geodesy::from_ecef(anchor);
    let [east, north, up] = geo::body::geodesy::enu(g.x, g.y);

    (-0.35 * east + 0.35 * north + 0.87 * up).normalize()
}

impl Tiles3dLayer {
    /// Draws the selected tiles, then the stand-in parents where no finer tile was drawn. The stencil holds the finest
    /// level drawn at each pixel: 255 for the selected tiles, depth + 1 for a parent, which passes only over coarser
    /// values (its own fragments included, so its surface still sorts by depth)
    pub(super) fn draw_meshes(&self, gl: &glow::Context, view: &View, tiles: &[usize], backfill: &[usize]) {
        let MeshUniforms {
            matrix,
            texture,
            textured,
            opacity,
            color,
            light,
        } = &self.uniforms;
        let _depth = gl::DepthState::solid(gl);

        // SAFETY: draws with objects owned by this layer
        unsafe {
            gl.use_program(Some(self.program));
            gl.uniform_1_i32(texture.as_ref(), 0);
            gl.uniform_1_f32(opacity.as_ref(), self.opacity);

            let [r, g, b] = self.color.unwrap_or([1.0; 3]);

            gl.uniform_4_f32(color.as_ref(), r, g, b, if self.color.is_some() { 1.0 } else { 0.0 });
            gl.active_texture(glow::TEXTURE0);
            // Layers drawn before may have left counts in the stencil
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

                let l = light_at(mesh.anchor);

                gl.uniform_3_f32(light.as_ref(), l.x as f32, l.y as f32, l.z as f32);

                for p in &mesh.primitives {
                    gl.uniform_1_f32(textured.as_ref(), if p.texture.is_some() { 1.0 } else { 0.0 });
                    gl.bind_texture(glow::TEXTURE_2D, p.texture);
                    gl.bind_vertex_array(Some(p.vao));
                    gl.draw_elements(glow::TRIANGLES, p.count, glow::UNSIGNED_INT, 0);
                }
            }
            gl.bind_vertex_array(None);
            gl.disable(glow::STENCIL_TEST);
        }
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
