//! Meshes: the tile mesh shared by the ground and the globe, and instances drawn by ranges

use super::{Objects, bytes};
use glow::HasContext;

/// Subdivisions of the tile mesh on the globe
pub const GRID: u16 = 16;

/// Static mesh of a unit square: (GRID + 1)² vertices (location 0, vec2 in [0, 1]), then a copy of the border ones
/// shifted by +2 (the skirt, hanging under the tile edges in relief: it hides the cracks between tiles of different
/// levels). Indices: the full grid (`GRID² × 6`), the skirt (both windings), then the 6 indices of the corners only
/// (for the flat plane). Clockwise on screen, the front faces (`front_face(CW)`).
pub struct Grid {
    /// `(GRID + 1)²` unit-square vertices then the skirt's (vec2 each)
    pub vertices: glow::Buffer,
    /// u16 indices: the full grid, the skirt, then the corner quad
    pub indices: glow::Buffer,
}

impl Grid {
    /// Index count of the full grid (`GRID² × 6`)
    pub const FULL: i32 = (GRID as i32) * (GRID as i32) * 6;
    /// The skirt: 4 × GRID border segments, two triangles each, both windings
    pub const SKIRT: i32 = 4 * (GRID as i32) * 12;
    /// Byte offset and count of the corner-only quad
    pub const CORNERS: (i32, i32) = ((Self::FULL + Self::SKIRT) * 2, 6);

    /// Builds and uploads the mesh (static, shared by the tiles of every raster layer)
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        let n = GRID + 1;
        let mut vertices: Vec<f32> = Vec::new();

        for j in 0..n {
            for i in 0..n {
                vertices.extend([f32::from(i) / f32::from(GRID), f32::from(j) / f32::from(GRID)]);
            }
        }

        let mut indices: Vec<u16> = Vec::new();

        for j in 0..GRID {
            for i in 0..GRID {
                let a = j * n + i;

                indices.extend_from_slice(&[a, a + 1, a + n, a + 1, a + n + 1, a + n]);
            }
        }

        // The border, once around: top, right, bottom, left
        let mut border: Vec<u16> = Vec::new();

        border.extend(0..GRID);
        border.extend((0..GRID).map(|j| j * n + GRID));
        border.extend((0..GRID).map(|i| GRID * n + GRID - i));
        border.extend((0..GRID).map(|j| (GRID - j) * n));

        let skirt = |k: usize| n * n + k as u16;

        for &b in &border {
            let (x, y) = (vertices[usize::from(b) * 2], vertices[usize::from(b) * 2 + 1]);

            vertices.extend_from_slice(&[x + 2.0, y + 2.0]);
        }
        for k in 0..border.len() {
            let next = (k + 1) % border.len();
            let (a, b, sa, sb) = (border[k], border[next], skirt(k), skirt(next));

            indices.extend_from_slice(&[a, b, sa, b, sb, sa, a, sa, b, b, sa, sb]);
        }

        let (last, row) = (n * n - 1, GRID);

        indices.extend_from_slice(&[0, row, n * GRID, row, last, n * GRID]);

        let mut objects = Objects::new(gl);
        let vertex_buffer = objects.buffer()?;
        let index_buffer = objects.buffer()?;

        objects.keep();

        // SAFETY: uploads into buffers just created on a live context
        unsafe {
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vertex_buffer));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&vertices), glow::STATIC_DRAW);
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(index_buffer));
            gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, bytes(&indices), glow::STATIC_DRAW);

            Ok(Self {
                vertices: vertex_buffer,
                indices: index_buffer,
            })
        }
    }

    /// Deletes both buffers; the mesh is not used afterwards
    pub fn delete(&self, gl: &glow::Context) {
        // SAFETY: buffers owned by the mesh, not used afterwards
        unsafe {
            gl.delete_buffer(self.vertices);
            gl.delete_buffer(self.indices);
        }
    }

    /// Binds the mesh into the current vertex array: vertices at location 0, indices
    pub fn bind(&self, gl: &glow::Context) {
        // SAFETY: binding owned buffers into the current vertex array
        unsafe {
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vertices));
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 8, 0);
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(self.indices));
        }
    }

    /// Instanced draw of the mesh: in relief the full grid and its skirt, else the full grid on the globe and two
    /// triangles on the plane
    pub fn draw(gl: &glow::Context, view: &geo::view::camera::View, instances: i32, relief: bool) {
        let (offset, count) = if relief {
            (0, Self::FULL + Self::SKIRT)
        } else if view.globe.factor > 0.0 {
            (0, Self::FULL)
        } else {
            Self::CORNERS
        };

        // SAFETY: draw with the vertex array bound by the caller
        unsafe {
            gl.draw_elements_instanced(glow::TRIANGLES, count, glow::UNSIGNED_SHORT, offset, instances);
        }
    }
}

/// An attribute of the instances of a buffer: location, components, whether they are floats (else one u32), byte
/// offset in the instance
pub type Attribute = (u32, i32, bool, i32);

/// Draws ranges of instances (`first..end`) of the bound vertex array, `vertices` each as a triangle strip: WebGL2 has
/// no base instance, so the instance attributes are pointed at the first instance of each range (buffer bound to
/// `ARRAY_BUFFER`, `stride` bytes per instance)
pub fn draw_instances(gl: &glow::Context, attributes: &[Attribute], stride: i32, vertices: i32, ranges: &[(u32, u32)]) {
    // SAFETY: the caller bound the vertex array and the instance buffer; the ranges are within it
    unsafe {
        for &(first, end) in ranges {
            let base = first as i32 * stride;

            for &(location, size, float, offset) in attributes {
                if float {
                    gl.vertex_attrib_pointer_f32(location, size, glow::FLOAT, false, stride, base + offset);
                } else {
                    gl.vertex_attrib_pointer_i32(location, size, glow::UNSIGNED_INT, stride, base + offset);
                }
            }
            gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, vertices, (end - first) as i32);
        }
    }
}
