//! The draw lists' backend on wgpu: a layer's list (`isard_core::draw::DrawList`, made by its `prepare`) encoded into
//! a pass of the frame (`encode`, or a part of it: `encode_part`), each material drawn with its pipelines
//! (`Materials`), each draw with what its handles name (`Resources`): the buffers and tables of the GPU's memory
//! (`memory`), or, for a layer not yet on it (the vector tiles' meshes, until #529's step 3), its own buffers

pub mod blocks;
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

/// What a layer holds on the GPU by handle. A handle removed is not given again before `release`, called once the
/// lists that could name it are made again: a list encoded meanwhile (a picking pass between two frames) finds nothing
/// under it, never another's buffers
pub struct Store<T> {
    items: Vec<Option<T>>,
    /// The slots free, and those removed since the last `release`
    free: Vec<u32>,
    removed: Vec<u32>,
}

impl<T> Default for Store<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            free: Vec::new(),
            removed: Vec::new(),
        }
    }
}

impl<T> Store<T> {
    /// Keeps `item`, under a handle of its own
    pub fn insert(&mut self, item: T) -> Handle {
        if let Some(slot) = self.free.pop() {
            self.items[slot as usize] = Some(item);
            Handle(slot)
        } else {
            self.items.push(Some(item));
            Handle(self.items.len() as u32 - 1)
        }
    }

    /// Lets go of what `handle` names
    pub fn remove(&mut self, handle: Handle) -> Option<T> {
        let item = self.items.get_mut(handle.0 as usize)?.take();

        if item.is_some() {
            self.removed.push(handle.0);
        }

        item
    }

    /// What `handle` names, if it still does
    pub fn get(&self, handle: Handle) -> Option<&T> {
        self.items.get(handle.0 as usize)?.as_ref()
    }

    /// The same, to change
    pub fn get_mut(&mut self, handle: Handle) -> Option<&mut T> {
        self.items.get_mut(handle.0 as usize)?.as_mut()
    }

    /// What it holds
    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.items.iter().flatten()
    }

    /// The same, to change
    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.items.iter_mut().flatten()
    }

    /// The handles removed given again from now on: no list names them any longer
    pub fn release(&mut self) {
        self.free.append(&mut self.removed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_handle_removed_names_nothing_until_released() {
        let mut store = Store::default();
        let a = store.insert("a");
        let b = store.insert("b");

        assert_eq!(store.remove(a), Some("a"));
        assert_eq!(store.remove(a), None);

        // Not given again before the lists are made again: a list still naming `a` finds nothing there
        let c = store.insert("c");

        assert_ne!(c, a);
        assert_eq!(store.get(a), None);
        assert_eq!(store.get(b), Some(&"b"));

        store.release();
        assert_eq!(store.insert("d"), a);
        assert_eq!(store.get(c), Some(&"c"));
    }
}
