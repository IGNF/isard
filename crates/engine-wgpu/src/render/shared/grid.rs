//! The tile mesh shared by the ground and the globe base (`isard_core::mesh::tile_grid`), in the GPU's memory

use crate::render::draw::memory::Memory;
use isard_core::draw::gpu::{Buffer, BufferUse, Gpu};
use isard_core::mesh::tile_grid;

/// The mesh of a unit square (`tile_grid::mesh`) in the GPU's memory: its vertices (a vec2 each) and indices (u32)
/// as the engine's own passes bind them (`bind`)
pub struct Grid {
    buffers: (wgpu::Buffer, wgpu::Buffer),
    /// Their handles: held, the memory keeps the buffers
    _handles: (Buffer, Buffer),
}

impl Grid {
    /// Index count of the full grid
    pub const FULL: u32 = tile_grid::FULL;
    /// The skirt's
    pub const SKIRT: u32 = tile_grid::SKIRT;
    /// The corner-only quad's indices
    pub const CORNERS: std::ops::Range<u32> = tile_grid::CORNERS;

    /// Its vertex buffer's layout: a vec2 at location 0
    pub const LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
        array_stride: 8,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![0 => Float32x2],
    };

    /// Builds the mesh into the GPU's `memory`
    pub fn new(memory: &Memory) -> Self {
        let (vertices, indices) = tile_grid::mesh();
        let (vertices, indices) = (
            memory.buffer(BufferUse::Vertices, bytemuck::cast_slice(&vertices)),
            memory.buffer(BufferUse::Indices, bytemuck::cast_slice(&indices)),
        );
        let buffers = {
            let objects = memory.objects();

            (objects.buffer(&vertices).clone(), objects.buffer(&indices).clone())
        };

        Self {
            buffers,
            _handles: (vertices, indices),
        }
    }

    /// Binds its vertices (buffer 0) and indices into `pass`
    pub fn bind(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_vertex_buffer(0, self.buffers.0.slice(..));
        pass.set_index_buffer(self.buffers.1.slice(..), wgpu::IndexFormat::Uint32);
    }
}
