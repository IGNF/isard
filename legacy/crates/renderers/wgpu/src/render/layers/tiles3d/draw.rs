//! The drawing half of a 3D Tiles layer on wgpu: its meshes and points listed by the scene
//! (`isard_scene::city::tiles3d`: the finest tiles, then their stand-in parents sorted by the stencil, a slot of
//! uniforms a tile) and encoded by `render::draw` with the materials' pipelines (`materials`); then their Gaussian
//! splats, the layer's own (blended back to front, over the depth of the rest), on the same groups.

use super::Tiles3dLayer;
use crate::render::Shared;
use isard_graphic_engine::renderer::draw::{Bindings, Draw, DrawList, Resources};
use isard_rhi::memory::Group;
#[cfg(target_arch = "wasm32")]
use isard_rhi::wgpu::mips::Mips;
use isard_scene::city::tiles3d::Tile;
use std::rc::Rc;

/// The pipelines of the engine's 3D Tiles layers past their meshes' materials, made with the first: their splats'
/// kernels (kept by the materials, `Kernels::of`), in a browser the mipmaps of its bitmaps
pub struct Pipelines {
    /// The mipmaps of the bitmaps the browser decodes
    #[cfg(target_arch = "wasm32")]
    pub mips: Mips,
}

impl Pipelines {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, shared: &Shared) -> Self {
        super::kernels::Kernels::of(device, queue, shared);

        Self {
            #[cfg(target_arch = "wasm32")]
            mips: Mips::new(device),
        }
    }

    /// The pipelines of the engine's 3D Tiles layers, made with the first
    pub fn of(device: &wgpu::Device, queue: &wgpu::Queue, shared: &Shared) -> Rc<Self> {
        shared
            .tiles3d
            .get_or_init(|| Rc::new(Self::new(device, queue, shared)))
            .clone()
    }
}

impl Tiles3dLayer {
    /// Its tiles' content by their index in the tree, as the scene's draws read it
    fn tile(&self, tile: usize) -> Option<&Tile> {
        self.tiles.content(tile).map(|content| &content.tile)
    }

    /// The scene's list of the frame and what its handles name: the tiles' meshes and points
    pub(super) fn listed(&self) -> (&DrawList, &dyn crate::render::draw::Resources) {
        (self.draws.scene.list(), self)
    }
}

/// The groups of the scene's dispatches: its splats' sort and projection (`kernels::encode`)
impl isard_graphic_engine::renderer::compute::Dispatched for Tiles3dLayer {
    fn groups(
        &self,
        dispatch: &isard_graphic_engine::renderer::compute::Dispatch,
    ) -> Option<[Group<'_>; isard_graphic_engine::renderer::compute::KERNEL_GROUPS]> {
        let scene = &self.draws.scene;

        scene.dispatch_groups(dispatch, self.tile(scene.dispatch_tile(dispatch)?)?)
    }
}

impl Resources for Tiles3dLayer {
    fn mesh(&self, draw: &Draw) -> Option<isard_graphic_engine::renderer::draw::Mesh<'_>> {
        self.draws.scene.mesh(draw, |tile| self.tile(tile))
    }

    fn bindings(&self, draw: &Draw) -> Option<Bindings<'_>> {
        self.draws.scene.bindings(draw, |tile| self.tile(tile))
    }

    fn offscreen(
        &self,
        _: &isard_graphic_engine::renderer::draw::DrawList,
    ) -> Option<isard_graphic_engine::renderer::graph::Target<'_>> {
        self.draws.scene.target()
    }
}
