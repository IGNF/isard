//! The tile mesh shared by the ground and the globe base (`isard_scene::ground::Grid`), as the engine's passes bind it

use crate::render::draw::memory::Memory;
use isard_core::mesh::tile_grid;
use isard_scene::ground;
use std::rc::Rc;

/// The scene's grid (`ground::Grid`: a unit square's mesh in the GPU's memory, its vertices a vec2 each, its indices
/// u32) as the engine's own passes bind it (`bind`)
pub struct Grid {
    buffers: (wgpu::Buffer, wgpu::Buffer),
    /// Held: the memory keeps the buffers while it lives
    grid: Rc<ground::Grid>,
}

impl Grid {
    /// Index count of the full grid
    pub const FULL: u32 = tile_grid::FULL;

    /// Its vertex buffer's layout: a vec2 at location 0
    pub const LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
        array_stride: 8,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![0 => Float32x2],
    };

    /// Builds the mesh into the GPU's `memory`
    pub fn new(memory: &Memory) -> Self {
        let grid = Rc::new(ground::Grid::new(memory));
        let buffers = {
            let objects = memory.objects();

            (
                objects.buffer(&grid.vertices).clone(),
                objects.buffer(&grid.indices).clone(),
            )
        };

        Self { buffers, grid }
    }

    /// The scene's grid, which the ground draws its tiles as
    pub fn scene(&self) -> Rc<ground::Grid> {
        self.grid.clone()
    }

    /// Binds its vertices (buffer 0) and indices into `pass`
    pub fn bind(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_vertex_buffer(0, self.buffers.0.slice(..));
        pass.set_index_buffer(self.buffers.1.slice(..), wgpu::IndexFormat::Uint32);
    }
}
