//! The draw lists' backend on wgpu: a layer's list (`isard_core::draw::DrawList`, made by its `prepare`) encoded into
//! a pass of the frame (`encode`, or a part of it: `encode_part`), each material drawn with its pipelines
//! (`Materials`), each draw with what its handles name (`Resources`): the buffers and tables of the GPU's memory
//! (`memory`), or, for a layer not yet on it (the vector tiles' meshes, until #529's step 3), its own buffers

pub mod blocks;
pub mod groups;
pub mod memory;

use crate::layer::Encode;
use crate::render::Shared;
use isard_core::draw::{self, Draw, DrawList, Handle, Material, Pass, gpu};
use std::cell::OnceCell;
use std::ops::Range;
use std::rc::Rc;

/// The groups a draw binds after the view's (1 to 3): the overlay's, the features', its material's own; each with its
/// dynamic offset when its layout has one (a vector style's sublayer's slot). Groups are shared objects: a clone costs a
/// count, and two clones of one group are equal
pub type Groups = [(wgpu::BindGroup, Option<u32>); 3];

/// A draw's vertices and indices (u32)
pub enum Mesh<'a> {
    /// In the GPU's memory, by handle
    Handles(&'a gpu::Buffer, &'a gpu::Buffer),
    /// A layer's own buffers (those not yet on the GPU's memory)
    Buffers(&'a wgpu::Buffer, &'a wgpu::Buffer),
}

/// What a layer holds for the handles of its list
pub trait Resources {
    /// The vertices and indices of `mesh`; None when it is gone (its draws left out)
    fn mesh(&self, mesh: Handle) -> Option<Mesh<'_>>;

    /// The groups of `draw`'s bindings (and of its mesh's, when some are bound per mesh: a vector tile's), made by the
    /// backend from what they bind (`shared.memory`); None when they are gone or not made yet (the draw left out)
    fn groups(&self, draw: &Draw, shared: &Shared) -> Option<Groups>;
}

/// A layer on the core's resources (`isard_core::draw::Resources`): its meshes by handle, its groups made here from
/// their description (`groups`)
impl<T: draw::Resources> Resources for T {
    fn mesh(&self, mesh: Handle) -> Option<Mesh<'_>> {
        draw::Resources::mesh(self, mesh).map(|(vertices, indices)| Mesh::Handles(vertices, indices))
    }

    fn groups(&self, draw: &Draw, shared: &Shared) -> Option<Groups> {
        match self.bindings(draw)? {
            draw::Bindings::Blocks {
                overlay,
                features,
                batch,
            } => Some([
                (groups::overlay(shared, &overlay), None),
                (groups::features(shared, &features), None),
                (groups::blocks(shared, &batch)?, None),
            ]),
        }
    }
}

/// The pipelines of each material, made with the first layer drawing it
#[derive(Default)]
pub struct Materials {
    /// An extrusion layer's blocks (`draw::Blocks::Batches`)
    pub blocks: OnceCell<Rc<blocks::Pipelines>>,
    /// A vector style's (`draw::Blocks::Tiles`), made with the vector tiles' pipelines, whose groups they bind
    pub tile_blocks: OnceCell<blocks::Steps>,
}

impl Materials {
    /// The pipelines `material` is drawn with in `pass`, in turn, each over all the run's draws (a translucent
    /// material's depth, then its colors); `clipped`, their variants cut by the clipping volume. None before the first
    /// layer of the material made them
    fn steps(&self, material: Material, pass: Pass, clipped: bool) -> &[wgpu::RenderPipeline] {
        let Material::Blocks { translucent, source } = material;
        let steps = match source {
            draw::Blocks::Batches => self.blocks.get().map(|blocks| &blocks.steps),
            draw::Blocks::Tiles => self.tile_blocks.get(),
        };

        steps.map_or(&[], |steps| steps.get(pass, translucent, clipped))
    }
}

/// Encodes `list` into `pass`, one of the frame's passes taking part in `at` (`isard_core::draw::graph`)
pub fn encode(pass: &mut wgpu::RenderPass<'_>, list: (&DrawList, &dyn Resources), at: Pass, encode: &Encode) {
    encode_part(pass, list, 0..list.0.count(), at, encode);
}

/// Encodes the draws `part` of `list` (`DrawList::count` before and after them) into `pass`, one of the frame's
/// passes taking part in `at`: the view's group of `encode`, then each run of one material with its pipelines, each
/// draw with its mesh, its groups and its ranges of indices. A group is not bound again while it stays the same under
/// one pipeline (the tiles of a vector style share their sublayer's)
pub fn encode_part(
    pass: &mut wgpu::RenderPass<'_>,
    (list, resources): (&DrawList, &dyn Resources),
    part: Range<usize>,
    at: Pass,
    encode: &Encode,
) {
    if !list.draws_in(at) || part.is_empty() {
        return;
    }
    let objects = encode.shared.memory.objects();

    pass.set_bind_group(0, encode.view_group, &[]);
    for (material, draws) in list.runs_in(part) {
        for pipeline in encode.shared.materials.steps(material, at, encode.clipped) {
            let mut bound: [Option<(wgpu::BindGroup, Option<u32>)>; 3] = [None, None, None];

            pass.set_pipeline(pipeline);
            for draw in draws {
                let (Some(mesh), Some(groups)) = (resources.mesh(draw.mesh), resources.groups(draw, encode.shared))
                else {
                    continue;
                };
                let (vertices, indices) = match mesh {
                    Mesh::Handles(vertices, indices) => (objects.buffer(vertices), objects.buffer(indices)),
                    Mesh::Buffers(vertices, indices) => (vertices, indices),
                };

                for ((index, (group, offset)), last) in (1..).zip(groups).zip(&mut bound) {
                    if last.as_ref().is_none_or(|(g, o)| *g != group || *o != offset) {
                        pass.set_bind_group(index, &group, offset.as_slice());
                        *last = Some((group, offset));
                    }
                }
                pass.set_vertex_buffer(0, vertices.slice(..));
                pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
                for &(first, end) in list.ranges(draw) {
                    pass.draw_indexed(first..end, 0, draw.instances.0..draw.instances.1);
                }
            }
        }
    }
}

/// A layer's things by handle (its batches, its tiles: what its list names), given again only once no list can name
/// them: the core's slots, which the GPU's memory keeps its objects in too
pub use isard_core::draw::Slots as Store;
