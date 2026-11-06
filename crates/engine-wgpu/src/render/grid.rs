//! The tile mesh shared by the ground and the globe base

use wgpu::util::DeviceExt;

/// Subdivisions of the tile mesh on the globe
pub const GRID: u16 = 16;

/// Static mesh of a unit square: (GRID + 1)² vertices (vec2 in [0, 1]), then a copy of the border ones shifted by +2
/// (the skirt, hanging under the tile edges in relief: it hides the cracks between tiles of different levels).
/// Indices: the full grid (`GRID² × 6`), the skirt (both windings), then the 6 indices of the corners only (for the
/// flat plane). Clockwise on screen, the front faces
pub struct Grid {
    pub vertices: wgpu::Buffer,
    pub indices: wgpu::Buffer,
}

impl Grid {
    /// Index count of the full grid (`GRID² × 6`)
    pub const FULL: u32 = (GRID as u32) * (GRID as u32) * 6;
    /// The skirt: 4 × GRID border segments, two triangles each, both windings
    pub const SKIRT: u32 = 4 * (GRID as u32) * 12;
    /// The corner-only quad's indices
    pub const CORNERS: std::ops::Range<u32> = Self::FULL + Self::SKIRT..Self::FULL + Self::SKIRT + 6;

    /// Its vertex buffer's layout: a vec2 at location 0
    pub const LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
        array_stride: 8,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![0 => Float32x2],
    };

    /// Builds and uploads the mesh
    pub fn new(device: &wgpu::Device) -> Self {
        let (vertices, indices) = mesh();

        Self {
            vertices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("grid"),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            }),
            indices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("grid"),
                contents: bytemuck::cast_slice(&indices),
                usage: wgpu::BufferUsages::INDEX,
            }),
        }
    }
}

/// The vertices (x, y pairs) and the indices of the mesh, as the WebGL2 engine's
fn mesh() -> (Vec<f32>, Vec<u16>) {
    // Vertices a side
    let side = GRID + 1;
    let mut vertices: Vec<f32> = (0..side)
        .flat_map(|j| (0..side).flat_map(move |i| [f32::from(i) / f32::from(GRID), f32::from(j) / f32::from(GRID)]))
        .collect();
    let mut indices: Vec<u16> = (0..GRID)
        .flat_map(|j| {
            (0..GRID).flat_map(move |i| {
                let a = j * side + i;

                [a, a + 1, a + side, a + 1, a + side + 1, a + side]
            })
        })
        .collect();
    // The border, once around: top, right, bottom, left
    let border: Vec<u16> = (0..GRID)
        .chain((0..GRID).map(|j| j * side + GRID))
        .chain((0..GRID).map(|i| GRID * side + GRID - i))
        .chain((0..GRID).map(|j| (GRID - j) * side))
        .collect();
    let skirt = |k: usize| side * side + k as u16;

    for &b in &border {
        let (x, y) = (vertices[usize::from(b) * 2], vertices[usize::from(b) * 2 + 1]);

        vertices.extend_from_slice(&[x + 2.0, y + 2.0]);
    }
    for k in 0..border.len() {
        let next = (k + 1) % border.len();
        let (a, b, sa, sb) = (border[k], border[next], skirt(k), skirt(next));

        indices.extend_from_slice(&[a, b, sa, b, sb, sa, a, sa, b, b, sa, sb]);
    }

    // The corners: top left, top right, bottom left, bottom right
    let (top_right, bottom_left, bottom_right) = (GRID, side * GRID, side * side - 1);

    indices.extend_from_slice(&[0, top_right, bottom_left, top_right, bottom_right, bottom_left]);

    (vertices, indices)
}
