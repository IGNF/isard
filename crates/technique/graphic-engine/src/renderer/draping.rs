//! The raster layers draped on the ground, composed into pages: for each tile the ground draws, a slot of a pool of its
//! own (`ComposedPages`) into which every layer of a group is drawn in turn (its tile fading in over its stand-in, its
//! saturation and opacity, laid "over" the layers before it), off the frame (`Material::ComposePage`). The ground then
//! reads one page a tile, whatever the number of layers, instead of sampling each layer at each of its fragments.
//!
//! A page is composed again only when what is drawn into it changes: its fingerprint (each layer's pool, slots, uv
//! rects, fade-in, opacity and saturation) or a tile its layers' pools took in or let go over its area since it was
//! composed. At rest no page is composed. The slots of the pages the ground drew least recently are taken back when
//! the pool is full. Which layers form a group (consecutive raster layers shown in the same columns of the canvas) is
//! the caller's.

use crate::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh, Pass, Passes, Resources, Span};
use crate::renderer::graph::Target;
use crate::renderer::ground::{Look, UNIFORM_STRIDE};
use crate::renderer::pages::{Pool, Sample, Tile, bounds};
use isard_rhi::memory::{Buffer, Gpu, Group, Handle, Object};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

/// A layer of a page: its pool, what it has on the page's tile, how it shows
#[derive(Clone, Copy)]
pub struct PageLayer<'a> {
    /// Its pool
    pub pool: &'a Pool,
    /// What its pool has on the tile (`GroundSource::sample`)
    pub sample: Sample,
    /// Its opacity and saturation (its columns are the ground's draw's)
    pub look: Look,
}

/// The uniforms of a layer drawn into a page, as `compose_page.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LayerUniforms {
    front: [f32; 4],
    back: [f32; 4],
    /// Slot of the tile, of its stand-in (-1: none), the fade-in, unused
    slots: [f32; 4],
    /// Opacity, saturation, unused
    look: [f32; 4],
}

/// A page of the pool: its slot, the fingerprint of what was drawn into it, the latest pool generation it saw, the
/// last frame the ground drew it
struct Page {
    slot: u16,
    fingerprint: u64,
    generation: u64,
    frame: u64,
}

/// The pages of a group of layers: their pool, which tile is in which slot, the compositions of this frame (a list a
/// page, a draw a layer) and their uniforms
pub struct ComposedPages {
    pool: Pool,
    pages: HashMap<Tile, Page>,
    /// The frame's compositions: each list and the slot it draws into; those past `composed` are kept for their
    /// memory, empty
    lists: Vec<(DrawList, u16)>,
    composed: usize,
    /// The uniforms of the frame's layer draws (a slot of `UNIFORM_STRIDE` each), the pool each reads
    uniforms: Vec<u8>,
    draws: Vec<Object>,
    buffer: Option<Buffer>,
}

impl ComposedPages {
    /// Pages of `side` texels, `slots` of them, made in `gpu`'s memory, none composed
    ///
    /// # Errors
    ///
    /// A pool past the GPU's targets
    pub fn new(gpu: &dyn Gpu, side: u32, slots: usize) -> Result<Self, String> {
        Ok(Self {
            pool: Pool::targets(gpu, side, slots)?,
            pages: HashMap::new(),
            lists: Vec::new(),
            composed: 0,
            uniforms: Vec::new(),
            draws: Vec::new(),
            buffer: None,
        })
    }

    /// Its pool
    #[must_use]
    pub fn pool(&self) -> &Pool {
        &self.pool
    }

    /// A new frame: nothing composed yet
    pub fn begin_frame(&mut self) {
        self.composed = 0;
        self.uniforms.clear();
        self.draws.clear();
    }

    /// The page of `tile` for the ground at `frame`: its slot, the whole of it, composed again first (a list of this
    /// frame) when its `layers` changed since; nothing where no layer has anything, or no slot is free of a page
    /// drawn this frame
    pub fn page(&mut self, tile: Tile, layers: &[PageLayer<'_>], frame: u64) -> Sample {
        if layers.iter().all(|layer| layer.sample.front.is_none()) {
            return Sample::NONE;
        }

        let fingerprint = fingerprint(layers);
        let unchanged = |page: &Page| {
            page.fingerprint == fingerprint
                && layers
                    .iter()
                    .all(|layer| layer.pool.changed_outside(page.generation, bounds(tile)) == Some(true))
        };
        let slot = match self.pages.get_mut(&tile) {
            Some(page) if unchanged(page) => {
                page.frame = frame;
                return whole(page.slot);
            }
            Some(page) => page.slot,
            None => match self.free_slot(tile, frame) {
                Some(slot) => slot,
                None => return Sample::NONE,
            },
        };
        let generation = layers.iter().map(|layer| layer.pool.generation()).max().unwrap_or(0);

        self.pages.insert(
            tile,
            Page {
                slot,
                fingerprint,
                generation,
                frame,
            },
        );
        self.compose(slot, layers);

        whole(slot)
    }

    /// A slot for `tile`: a free one, else the one of the page the ground drew least recently, unless drawn this
    /// `frame`
    fn free_slot(&mut self, tile: Tile, frame: u64) -> Option<u16> {
        if let Some(slot) = self.pool.take(tile, 0.0) {
            return Some(slot);
        }

        let (&oldest, page) = self.pages.iter().min_by_key(|(_, page)| page.frame)?;

        if page.frame >= frame {
            return None;
        }

        let slot = page.slot;

        self.pages.remove(&oldest);
        self.pool.free(slot);
        self.pool.take(tile, 0.0)
    }

    /// Records the composition of `layers` into `slot`: a list of a draw a layer with something there, in order
    fn compose(&mut self, slot: u16, layers: &[PageLayer<'_>]) {
        if self.composed == self.lists.len() {
            self.lists.push((DrawList::default(), slot));
        }

        let (list, target) = &mut self.lists[self.composed];

        *target = slot;
        list.clear(Passes::NONE.with(Pass::Offscreen));
        for layer in layers.iter().filter(|layer| layer.sample.front.is_some()) {
            let handle = Handle(self.draws.len() as u32);
            let uniforms = layer_uniforms(layer);
            let at = self.uniforms.len();

            self.uniforms.resize(at + UNIFORM_STRIDE as usize, 0);
            self.uniforms[at..at + size_of::<LayerUniforms>()].copy_from_slice(bytemuck::bytes_of(&uniforms));
            self.draws.push(layer.pool.image().object());
            list.push_spans(
                Material::ComposePage,
                (handle, handle),
                [Span::instances((0, 1), (0, 3))],
            );
        }
        self.composed += 1;
    }

    /// Uploads the uniforms of the frame's compositions into `gpu`'s memory, their buffer made again twice as large as
    /// the frame asks when it outgrows it
    pub fn upload(&mut self, gpu: &dyn Gpu) {
        if self.uniforms.is_empty() {
            return;
        }

        let size = self.uniforms.len() as u64;
        let buffer = self.buffer.get_or_insert_with(|| gpu.uniforms(2 * size));

        if buffer.size() < size {
            *buffer = gpu.uniforms(2 * size);
        }
        gpu.write(buffer, 0, &self.uniforms);
    }

    /// The frame's compositions, each a list drawn off the frame into its slot (`Resources::offscreen`)
    pub fn lists(&self) -> impl Iterator<Item = &DrawList> {
        self.lists[..self.composed].iter().map(|(list, _)| list)
    }
}

/// A layer's draw into a page: no buffer (a triangle over the page from its vertices' numbers), its slot of the
/// uniforms and its pool; into the slot of its list
impl Resources for ComposedPages {
    fn mesh(&self, draw: &Draw) -> Option<Mesh<'_>> {
        ((draw.mesh.0 as usize) < self.draws.len()).then_some(Mesh {
            vertices: None,
            indices: None,
            instances: None,
            more: None,
            short: false,
        })
    }

    fn bindings(&self, draw: &Draw) -> Option<Bindings<'_>> {
        let k = draw.bindings.0 as usize;
        let pool = *self.draws.get(k)?;

        Some(Bindings::Own {
            group: Group::new(self.buffer.as_ref()?, &[None, Some(pool)]).at(k as u32 * UNIFORM_STRIDE as u32),
        })
    }

    fn offscreen(&self, list: &DrawList) -> Option<Target<'_>> {
        let (_, slot) = self.lists[..self.composed]
            .iter()
            .find(|(own, _)| std::ptr::eq(own, list))?;

        Some(Target {
            layer: u32::from(*slot),
            ..Target::new(vec![self.pool.image()], None)
        })
    }
}

/// The whole of the page in `slot`, shown at once
fn whole(slot: u16) -> Sample {
    Sample {
        front: Some((slot, [0.0, 0.0, 1.0, 1.0])),
        back: None,
        fade: 1.0,
    }
}

/// What is drawn into a page: each layer's pool, slots and uv rects, its fade-in to the 8 bits of a page's texel, its
/// opacity and saturation
fn fingerprint(layers: &[PageLayer<'_>]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();

    for layer in layers {
        let Sample { front, back, fade } = layer.sample;

        layer.pool.image().object().hash(&mut hasher);
        for (slot, uv) in [front, back].into_iter().flatten() {
            slot.hash(&mut hasher);
            uv.map(f32::to_bits).hash(&mut hasher);
        }
        ((fade * 255.0).round() as u8).hash(&mut hasher);
        layer.look.opacity.to_bits().hash(&mut hasher);
        layer.look.saturation.to_bits().hash(&mut hasher);
    }

    hasher.finish()
}

/// The uniforms of `layer`'s draw into a page
fn layer_uniforms(layer: &PageLayer<'_>) -> LayerUniforms {
    let Sample { front, back, fade } = layer.sample;
    let uv = |s: Option<(u16, [f32; 4])>| s.map_or([0.0; 4], |(_, uv)| uv);
    let slot = |s: Option<(u16, [f32; 4])>| s.map_or(-1.0, |(slot, _)| f32::from(slot));

    LayerUniforms {
        front: uv(front),
        back: uv(back),
        slots: [slot(front), slot(back), fade, 0.0],
        look: [layer.look.opacity, layer.look.saturation, 0.0, 0.0],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_rhi::memory::{ArrayFormat, Numbers};

    const LOOK: Look = Look {
        opacity: 1.0,
        saturation: 1.0,
        clip: [0.0, 1.0],
    };
    const TILE: Tile = (12, 2074, 1408);

    fn source() -> Pool {
        Pool::new(&Numbers::default(), ArrayFormat::Rgba8, 4, 8).expect("a pool")
    }

    fn layer(pool: &Pool, slot: u16, fade: f32) -> PageLayer<'_> {
        PageLayer {
            pool,
            sample: Sample {
                front: Some((slot, [0.0, 0.0, 1.0, 1.0])),
                back: None,
                fade,
            },
            look: LOOK,
        }
    }

    fn pages(slots: usize) -> ComposedPages {
        ComposedPages::new(&Numbers::default(), 4, slots).expect("pages")
    }

    #[test]
    fn a_page_is_composed_once_while_its_layers_stay_the_same() {
        let (plan, photos) = (source(), source());
        let mut pages = pages(4);
        let layers = [layer(&plan, 0, 1.0), layer(&photos, 3, 1.0)];
        let page = pages.page(TILE, &layers, 1);

        assert_eq!(page.front.map(|(_, uv)| uv), Some([0.0, 0.0, 1.0, 1.0]));
        // A draw a layer, into the page's slot
        assert_eq!(pages.lists().count(), 1);
        assert_eq!(
            pages
                .lists()
                .flat_map(DrawList::runs)
                .map(|(_, draws)| draws.len())
                .sum::<usize>(),
            2
        );

        pages.begin_frame();
        assert_eq!(pages.page(TILE, &layers, 2), page);
        assert_eq!(pages.lists().count(), 0);
    }

    #[test]
    fn a_page_is_composed_again_when_a_layer_changes() {
        let (plan, mut photos) = (source(), source());
        let mut pages = pages(4);

        pages.page(TILE, &[layer(&plan, 0, 1.0), layer(&photos, 3, 1.0)], 1);
        // Another slot, a fade-in, another opacity: composed again
        for layers in [
            [layer(&plan, 0, 1.0), layer(&photos, 2, 1.0)],
            [layer(&plan, 0, 1.0), layer(&photos, 2, 0.5)],
            [
                layer(&plan, 0, 1.0),
                PageLayer {
                    look: Look { opacity: 0.5, ..LOOK },
                    ..layer(&photos, 2, 0.5)
                },
            ],
        ] {
            pages.begin_frame();
            pages.page(TILE, &layers, 2);
            assert_eq!(pages.lists().count(), 1);
        }

        // A tile copied into a layer's pool over the page: composed again; elsewhere: not
        pages.begin_frame();
        pages.page(TILE, &[layer(&plan, 0, 1.0), layer(&photos, 2, 1.0)], 3);
        photos.take((12, 0, 0), 0.0);
        pages.begin_frame();
        pages.page(TILE, &[layer(&plan, 0, 1.0), layer(&photos, 2, 1.0)], 4);
        assert_eq!(pages.lists().count(), 0);
        photos.take(TILE, 0.0);
        pages.begin_frame();
        pages.page(TILE, &[layer(&plan, 0, 1.0), layer(&photos, 2, 1.0)], 5);
        assert_eq!(pages.lists().count(), 1);
    }

    #[test]
    fn the_page_drawn_least_recently_gives_its_slot_back() {
        let plan = source();
        let mut pages = pages(2);
        let layers = [layer(&plan, 0, 1.0)];
        let (a, b, c) = ((12, 1, 1), (12, 2, 1), (12, 3, 1));

        let slot_a = pages.page(a, &layers, 1).front.map(|(slot, _)| slot);

        pages.page(b, &layers, 2);
        // Full: `a`, drawn at frame 1, gives its slot to `c`
        assert_eq!(pages.page(c, &layers, 3).front.map(|(slot, _)| slot), slot_a);
        // Full of pages drawn this frame: nothing for `a` again
        pages.page(b, &layers, 3);
        assert_eq!(pages.page(a, &layers, 3), Sample::NONE);
    }

    #[test]
    fn nothing_is_composed_where_no_layer_has_anything() {
        let plan = source();
        let mut pages = pages(2);
        let empty = PageLayer {
            pool: &plan,
            sample: Sample::NONE,
            look: LOOK,
        };

        assert_eq!(pages.page(TILE, &[empty, empty], 1), Sample::NONE);
        assert_eq!(pages.lists().count(), 0);
    }
}
