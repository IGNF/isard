//! What is drawn under a screen point, or at a position: the relief, or a surface standing on it (extrusions, 3D
//! Tiles, models). The solid scene of the last frame is drawn again into a depth texture, as for the viewshed; a pass
//! reads that depth at a pixel and packs it in the color of the picking target, read back. Under a screen point, the
//! position is then on the camera's ray at that depth; at a position, the scene is drawn from above into a single
//! pixel, looking straight down, and the depth there is the top of what stands at that position.

use super::Engine;
use crate::js;
use crate::render::gl::{self, Objects};
use crate::render::raster::unpack_depth;
use geo::view::camera::{self, Camera, View};
use geo::view::cube::{DOWN, face_view};
use glam::DVec3;
use glow::HasContext;
use wasm_bindgen::prelude::*;

/// The depth at the pixel, packed as `DEPTH_FRAGMENT` packs the ground's; alpha 0 where nothing was drawn
const FRAGMENT: &str = r"#version 300 es
precision highp float;
uniform highp sampler2D u_depth;
out vec4 color;
void main() {
  float z = texelFetch(u_depth, ivec2(gl_FragCoord.xy), 0).r;
  if (z >= 1.0) {
    color = vec4(0.0);
    return;
  }
  vec3 e = fract(z * vec3(1.0, 255.0, 65025.0));
  e -= e.yzz * vec3(1.0 / 255.0, 1.0 / 255.0, 0.0);
  color = vec4(e, 1.0);
}";

/// The depth texture at the canvas size and the pass reading it
pub(super) struct Probe {
    program: glow::Program,
    depth_u: Option<glow::UniformLocation>,
    vao: glow::VertexArray,
    target: gl::DepthTarget,
}

impl Probe {
    fn new(gl: &glow::Context) -> Result<Self, String> {
        let mut objects = Objects::new(gl);
        let program = objects.program(gl::FULL_SCREEN_VERTEX, FRAGMENT)?;
        let vao = objects.vertex_array()?;

        objects.keep();

        let [depth_u] = gl::uniforms(gl, program, ["u_depth"]);

        Ok(Self {
            program,
            depth_u,
            vao,
            target: gl::DepthTarget::default(),
        })
    }

    /// Frees the GPU objects of the probe
    pub(super) fn delete(&mut self, gl: &glow::Context) {
        // SAFETY: objects owned by the probe, not used afterwards
        unsafe {
            gl.delete_program(self.program);
            gl.delete_vertex_array(self.vao);
        }
        self.target.delete(gl);
    }
}

impl Engine {
    /// What is drawn under a screen point (CSS pixels): its Mercator position, its altitude and the relief's there
    /// (metres, exaggeration included); None where nothing was drawn
    pub(super) fn surface_point(&mut self, x: f64, y: f64) -> Option<(glam::DVec2, f64, f64)> {
        let size = self.canvas_size();
        let (cursor, view) = (self.device_point(x, y, size)?, self.drawn.clone()?);
        let depth = self.surface_depth(&view, cursor, size)?;
        let ndc = glam::DVec4::new(
            2.0 * x / self.camera.width - 1.0,
            1.0 - 2.0 * y / self.camera.height,
            2.0 * depth - 1.0,
            1.0,
        );
        let p = view.inverse * ndc;
        let altitude = Camera::altitude_of(&view, p.truncate() / p.w);
        let m = self.camera.ground_at(&view, x, y, altitude)?;
        let ground = super::ground_elevation(self.terrain.as_ref(), m).unwrap_or(0.0);

        Some((m, altitude, ground))
    }

    /// Depth (0-1) of the solid scene of the last frame seen with `view` at a device pixel of a `viewport` (from the
    /// corner), None where nothing was drawn
    fn surface_depth(&mut self, view: &View, cursor: (i32, i32), viewport: (i32, i32)) -> Option<f64> {
        self.surface_depths(view, cursor, (1, 1), viewport, false)
            .into_iter()
            .next()
            .flatten()
    }

    /// Depths (0-1) of the solid scene seen with `view` over a block of device pixels of a `viewport` (from its
    /// corner `origin`, row by row from the bottom), None where nothing was drawn; one pass and one read back for all.
    /// `ground_only`: of the layers that carry their own ground only (`Layer::carries_ground`)
    fn surface_depths(
        &mut self,
        view: &View,
        origin: (i32, i32),
        block: (i32, i32),
        viewport: (i32, i32),
        ground_only: bool,
    ) -> Vec<Option<f64>> {
        let size = self.canvas_size();
        let mut probe = match self.surface.take() {
            Some(probe) => probe,
            None => match Probe::new(&self.gl) {
                Ok(probe) => probe,
                Err(_) => return Vec::new(),
            },
        };
        let read = probe.target.at(&self.gl, size).ok().and_then(|(framebuffer, texture)| {
            let pick = self.pick_target(size).ok()?;
            let gl = &self.gl;
            let mut pixels = vec![0u8; 4 * usize::try_from(block.0 * block.1).unwrap_or(0)];

            // SAFETY: offscreen passes on the live context, the default framebuffer bound again after
            unsafe {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
                gl.viewport(0, 0, viewport.0, viewport.1);
                self.draw_depth_of(view, ground_only);
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(pick));
                gl.viewport(0, 0, viewport.0, viewport.1);
                gl.disable(glow::BLEND);
                gl.disable(glow::CULL_FACE);
                gl.enable(glow::SCISSOR_TEST);
                gl.scissor(origin.0, origin.1, block.0, block.1);
                gl.use_program(Some(probe.program));
                gl.uniform_1_i32(probe.depth_u.as_ref(), 0);
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                gl.bind_vertex_array(Some(probe.vao));
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
                gl.bind_vertex_array(None);
                gl.bind_texture(glow::TEXTURE_2D, None);
                gl.read_pixels(
                    origin.0,
                    origin.1,
                    block.0,
                    block.1,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelPackData::Slice(Some(&mut pixels)),
                );
                gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            }
            gl::reset_state(gl);

            Some(
                pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|p| (p[3] != 0).then(|| unpack_depth(*p)))
                    .collect(),
            )
        });

        self.surface = Some(probe);

        read.unwrap_or_default()
    }
}

#[wasm_bindgen]
impl Engine {
    /// What is drawn under a screen point (CSS pixels): longitude, latitude and its height above the relief (metres),
    /// on a roof, a wall or a mesh as on the ground; undefined where nothing was drawn. The scene is drawn again and
    /// read back (a stall): for clicks and drags
    #[wasm_bindgen(unchecked_return_type = "[lon: number, lat: number, height: number] | undefined")]
    pub fn surface(&mut self, x: f64, y: f64) -> JsValue {
        let Some((m, altitude, ground)) = self.surface_point(x, y) else {
            return JsValue::UNDEFINED;
        };
        let at = camera::lon_lat(m);

        js::triple(at.x, at.y, altitude - ground)
    }

    /// The height above the relief (metres) of the top of what stands at a position (degrees): a roof, a mesh, 0 on
    /// the bare ground; undefined where nothing of the last frame is there. The scene is drawn from above into a single
    /// pixel and read back (a stall, cheap: one pixel to fill)
    #[wasm_bindgen(js_name = surfaceAt)]
    pub fn surface_at(&mut self, lon: f64, lat: f64) -> JsValue {
        let ground = super::ground_elevation(self.terrain.as_ref(), camera::mercator(lon, lat)).unwrap_or(0.0);

        self.surface_height(lon, lat)
            .map_or(JsValue::UNDEFINED, |altitude| JsValue::from_f64(altitude - ground))
    }
}

impl Engine {
    /// The altitude (metres above the ellipsoid) of the top of what the last frame drew at a position (degrees), seen
    /// from above; None where nothing is there, or before a first frame
    pub(super) fn surface_height(&mut self, lon: f64, lat: f64) -> Option<f64> {
        const ABOVE: f64 = 2000.0;
        let view = self.drawn.clone()?;

        if !lon.is_finite() || !lat.is_finite() {
            return None;
        }

        let m = camera::mercator(lon, lat);
        let ground = super::ground_elevation(self.terrain.as_ref(), m).unwrap_or(0.0);
        let k = view.pixels_per_metre(lat);
        let top = view.geodetic(DVec3::new(lon, lat, ground + ABOVE));
        // The face of the cube looking down
        let down = face_view(&view, top, DOWN, k, (ABOVE + 1000.0) * k);
        let depth = self.surface_depth(&down, (0, 0), (1, 1))?;
        let p = down.inverse * glam::DVec4::new(0.0, 0.0, 2.0 * depth - 1.0, 1.0);

        Some(Camera::altitude_of(&view, p.truncate() / p.w))
    }

    /// The altitude (metres above the ellipsoid) of the lowest surface of the layers carrying their own ground (3D
    /// Tiles meshes) that the last frame drew around a position (degrees), within some 60 metres of it, seen from
    /// above: the street between roofs, not the roof or the spire that happens to stand at the position. The ground a
    /// camera without relief settles on; None where nothing is there
    pub(super) fn surface_floor(&mut self, lon: f64, lat: f64) -> Option<f64> {
        const ABOVE: f64 = 2000.0;
        // Pixels across the face looking down (90°): some 30 m each at the height of a city, a block of `AROUND`
        // pixels each side of the middle one read
        const SIDE: i32 = 125;
        const AROUND: i32 = 2;
        let view = self.drawn.clone()?;

        if !lon.is_finite() || !lat.is_finite() {
            return None;
        }

        let k = view.pixels_per_metre(lat);
        let top = view.geodetic(DVec3::new(lon, lat, ABOVE));
        let down = face_view(&view, top, DOWN, k, (ABOVE + 1000.0) * k);
        // The depth target has the canvas' size: a face as wide at most (odd, a middle pixel)
        let (width, height) = self.canvas_size();
        let side = (SIDE.min(width).min(height) - 1) | 1;
        let middle = side / 2;
        let block = 2 * AROUND + 1;

        if side < block {
            return None;
        }

        let depths = self.surface_depths(
            &down,
            (middle - AROUND, middle - AROUND),
            (block, block),
            (side, side),
            true,
        );
        let ndc = |i: i32| 2.0 * (f64::from(i) + 0.5) / f64::from(side) - 1.0;

        depths
            .iter()
            .zip(0..)
            .filter_map(|(depth, i)| {
                let depth = (*depth)?;
                let (x, y) = (middle - AROUND + i % block, middle - AROUND + i / block);
                let p = down.inverse * glam::DVec4::new(ndc(x), ndc(y), 2.0 * depth - 1.0, 1.0);

                Some(Camera::altitude_of(&view, p.truncate() / p.w))
            })
            .reduce(f64::min)
    }
}
