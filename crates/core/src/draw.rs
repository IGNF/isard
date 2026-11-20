//! A frame's draw list: what a layer draws, with which material, in which of the frame's passes, said in plain types
//! (handles, ranges, no GPU object). The layer makes its list when it prepares the frame; a backend (`isard-wgpu`'s
//! `render::draw`) encodes it into each pass the list takes part in, with the pipelines of its materials and the GPU
//! objects its handles name. The passes and what each reads and writes: `graph`.
//!
//! The materials are specialised, one per kind of geometry (`Material`), each keeping its own vertices, uniforms and
//! shader: nothing is converted to a generic format on the way, so that a draw through the list costs what the layer's
//! own encoding cost.

pub mod gpu;
pub mod graph;
pub mod material;
pub mod overlay;
pub mod shaders;
mod slots;
pub mod view;

pub use slots::Slots;

use std::ops::Range;

/// The passes a layer's draws take part in (`graph`: the nodes of the frame each is drawn in)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pass {
    /// The frame's colors and depth
    Color,
    /// A scene's depth, no color: the sun's map (its shadows), the camera's (what is under a point, the labels behind
    /// the buildings), a viewshed's cube, a projector's
    Depth,
    /// The lights at night, added over the frame once the night has darkened it
    Lights,
    /// Picking: each feature in the color of its number; the features' ids the effects read
    Pick,
}

impl Pass {
    /// Its bit in `Passes`
    const fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// A set of passes
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Passes(u8);

impl Passes {
    /// None: a layer not drawn this frame
    pub const NONE: Self = Self(0);

    /// These passes and `pass`
    #[must_use]
    pub const fn with(self, pass: Pass) -> Self {
        Self(self.0 | pass.bit())
    }

    /// Whether `pass` is one of them
    #[must_use]
    pub const fn has(self, pass: Pass) -> bool {
        self.0 & pass.bit() != 0
    }
}

/// How a draw looks: its vertices, uniforms and shader, specialised per kind of geometry. The backend has a pipeline
/// (or a few, in turn) per material, pass and variant
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Material {
    /// Blocks raised from polygons (`city::extrusion::Block`): lit by the side they face, their windows, colored by their
    /// feature, its value through a ramp or a network's values
    Blocks {
        /// Translucent: their depth drawn first, then their colors where that depth is, so that each pixel shows its
        /// nearest face only
        translucent: bool,
        /// Whose blocks they are: a pipeline each
        source: Blocks,
    },
}

/// Whose blocks a `Material::Blocks` draws: each its own shader and groups, so its own pipelines
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocks {
    /// An extrusion layer's batches: colored by their own values, or by a linked network's (the shader tells them
    /// apart by a batch's uniforms, in one pipeline)
    Batches,
    /// A vector style's tiles: their landmarks and patterns read from the tile's styles and the icon atlas, a
    /// sublayer's uniforms bound at its offset
    Tiles,
}

impl Material {
    /// The passes it can be drawn in
    #[must_use]
    pub const fn passes(self) -> Passes {
        match self {
            Self::Blocks { .. } => Passes::NONE
                .with(Pass::Color)
                .with(Pass::Depth)
                .with(Pass::Lights)
                .with(Pass::Pick),
        }
    }
}

/// What a layer holds on the GPU for a draw (a mesh's buffers, a draw's bindings), by a number the layer gives
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Handle(pub u32);

/// One draw: a mesh, the bindings of its material, ranges of the mesh's indices, its instances
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Draw {
    /// How it looks
    pub material: Material,
    /// Its vertices and indices
    pub mesh: Handle,
    /// Its material's bindings (uniforms, tables, textures)
    pub bindings: Handle,
    /// Its ranges of indices: `DrawList::ranges[first..end]`
    ranges: (u32, u32),
    /// Its instances (first, end)
    pub instances: (u32, u32),
}

/// A layer's draws for a frame, and the passes it takes part in. Cleared and filled again each frame, its memory kept
#[derive(Clone, Debug, Default)]
pub struct DrawList {
    /// The passes it takes part in this frame (`Passes::NONE`: not drawn)
    pub passes: Passes,
    draws: Vec<Draw>,
    /// The draws' ranges of indices (first, end), one after the other
    ranges: Vec<(u32, u32)>,
}

impl DrawList {
    /// Empties it, its memory kept, and says it takes part in `passes` this frame
    pub fn clear(&mut self, passes: Passes) {
        self.passes = passes;
        self.draws.clear();
        self.ranges.clear();
    }

    /// Adds a draw of `material`: the ranges of `mesh`'s indices given (first, end), with `bindings`, one instance
    /// (none when no range is given)
    pub fn push(&mut self, material: Material, (mesh, bindings): (Handle, Handle), ranges: &[(u32, u32)]) {
        if ranges.is_empty() {
            return;
        }

        let first = self.ranges.len() as u32;

        self.ranges.extend_from_slice(ranges);
        self.draws.push(Draw {
            material,
            mesh,
            bindings,
            ranges: (first, self.ranges.len() as u32),
            instances: (0, 1),
        });
    }

    /// Its draws, in their order
    #[must_use]
    pub fn draws(&self) -> &[Draw] {
        &self.draws
    }

    /// The draws pushed so far: where a part of the list begins or ends (`runs_in`), a layer drawing its parts in
    /// between draws of its own (a vector style's blocks between its fills and lines)
    #[must_use]
    pub fn count(&self) -> usize {
        self.draws.len()
    }

    /// The ranges of indices of `draw`, one of its own
    #[must_use]
    pub fn ranges(&self, draw: &Draw) -> &[(u32, u32)] {
        &self.ranges[draw.ranges.0 as usize..draw.ranges.1 as usize]
    }

    /// Whether it draws in `pass` this frame
    #[must_use]
    pub fn draws_in(&self, pass: Pass) -> bool {
        self.passes.has(pass) && !self.draws.is_empty()
    }

    /// Its draws in runs of one material, in their order: what the backend draws with one pipeline set
    pub fn runs(&self) -> impl Iterator<Item = (Material, &[Draw])> {
        self.runs_in(0..self.draws.len())
    }

    /// The same, of the draws of `part` only (none past its end)
    pub fn runs_in(&self, part: Range<usize>) -> impl Iterator<Item = (Material, &[Draw])> {
        let end = part.end.min(self.draws.len());

        self.draws[part.start.min(end)..end]
            .chunk_by(|a, b| a.material == b.material)
            .map(|run| (run[0].material, run))
    }
}

/// A group of a draw's bindings, as a backend makes it: its own uniforms and the objects of its other slots (the
/// material's layout says what each slot holds: `Bindings`). An empty slot binds the backend's empty object of its kind.
/// No API's type: a backend (wgpu, Metal, a host's engine) makes its own group from it, and keeps it while what it
/// binds lives
#[derive(Clone, Copy, Debug)]
pub struct Group<'a> {
    /// Its uniforms (binding 0)
    pub uniforms: &'a gpu::Buffer,
    /// Where the draw reads its uniforms (bytes), when they hold a slot per part of the layer (a vector layer's
    /// sublayers) and the material's layout binds one slot: the same group for every part, the slot chosen per draw.
    /// None: the uniforms whole
    pub offset: Option<u32>,
    /// Its textures and tables by binding: the object of binding `i + 1` at `i`. A sampler's binding is left empty
    /// (samplers are the backend's), and so is one the material does not bind: a module declaring some of the group's
    /// bindings only reads the objects of those
    pub objects: [Option<gpu::Object>; GROUP_OBJECTS],
}

/// The bindings a group holds besides its uniforms, at most: a vector tile's features (four tables, the ramp's
/// sampler, its line table)
pub const GROUP_OBJECTS: usize = 6;

impl<'a> Group<'a> {
    /// A group binding `uniforms` whole and `objects`, the slots past them empty
    #[must_use]
    pub fn new(uniforms: &'a gpu::Buffer, objects: &[Option<gpu::Object>]) -> Self {
        let mut all = [None; GROUP_OBJECTS];

        all[..objects.len()].copy_from_slice(objects);

        Self {
            uniforms,
            offset: None,
            objects: all,
        }
    }

    /// The same, reading its uniforms' slot at `offset` (bytes)
    #[must_use]
    pub fn at(self, offset: u32) -> Self {
        Self {
            offset: Some(offset),
            ..self
        }
    }
}

/// The groups a draw binds after the view's (groups 1 to 3), by material
#[derive(Clone, Copy, Debug)]
pub enum Bindings<'a> {
    /// An extrusion layer's batch (`Material::Blocks` of `Blocks::Batches`)
    Blocks {
        /// Its anchor over the ground (`draw::overlay`): the relief's page table and pool, the draped raster's
        overlay: Group<'a>,
        /// Its features' tables: their styles, values, visibility and the ramp
        features: Group<'a>,
        /// The batch's own: the linked network's values, the batch's anchors on it
        batch: Group<'a>,
    },
    /// A vector tile's blocks (`Material::Blocks` of `Blocks::Tiles`)
    TileBlocks {
        /// The tile's anchor over the ground, as an extrusion batch's
        overlay: Group<'a>,
        /// Its sublayer's slot of the layer's feature uniforms, the tile's styles, values, visibility, ramp and line
        /// table
        features: Group<'a>,
        /// The layer's slot of what the sublayer draws, the icon atlas, the relief's ground depth, the pixels' colors
        sublayer: Group<'a>,
    },
}

/// What a layer holds for the handles of its list: the meshes and the bindings its draws name, in the GPU's memory
/// (`gpu`). A backend draws the list from them alone
pub trait Resources {
    /// The vertices and indices (u32) of `mesh`; None when it is gone (its draws left out)
    fn mesh(&self, mesh: Handle) -> Option<(&gpu::Buffer, &gpu::Buffer)>;

    /// The bindings of `draw`; None when they are gone (the draw left out)
    fn bindings(&self, draw: &Draw) -> Option<Bindings<'_>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOLID: Material = Material::Blocks {
        translucent: false,
        source: Blocks::Batches,
    };
    const TRANSLUCENT: Material = Material::Blocks {
        translucent: true,
        source: Blocks::Batches,
    };
    const TILES: Material = Material::Blocks {
        translucent: false,
        source: Blocks::Tiles,
    };

    #[test]
    fn a_draw_keeps_its_ranges_and_an_empty_one_is_left_out() {
        let mut list = DrawList::default();

        list.clear(SOLID.passes());
        list.push(SOLID, (Handle(0), Handle(0)), &[(0, 6), (12, 30)]);
        list.push(SOLID, (Handle(1), Handle(1)), &[]);
        list.push(SOLID, (Handle(2), Handle(3)), &[(3, 9)]);

        let draws = list.draws();

        assert_eq!(draws.len(), 2);
        assert_eq!(list.ranges(&draws[0]), [(0, 6), (12, 30)]);
        assert_eq!((draws[1].mesh, draws[1].bindings), (Handle(2), Handle(3)));
        assert_eq!(list.ranges(&draws[1]), [(3, 9)]);
        assert_eq!(draws[1].instances, (0, 1));
    }

    #[test]
    fn it_draws_in_its_passes_only_with_draws() {
        let mut list = DrawList::default();

        list.clear(Passes::NONE.with(Pass::Color).with(Pass::Pick));
        assert!(!list.draws_in(Pass::Color));
        list.push(SOLID, (Handle(0), Handle(0)), &[(0, 3)]);
        assert!(list.draws_in(Pass::Color));
        assert!(list.draws_in(Pass::Pick));
        assert!(!list.draws_in(Pass::Depth));
        assert!(!list.draws_in(Pass::Lights));

        list.clear(Passes::NONE);
        assert_eq!(list.draws(), []);
        assert!(!list.passes.has(Pass::Color));
    }

    #[test]
    fn its_draws_come_in_runs_of_one_material() {
        let mut list = DrawList::default();

        list.clear(SOLID.passes());
        for (i, material) in [SOLID, SOLID, TRANSLUCENT, SOLID].into_iter().enumerate() {
            list.push(material, (Handle(i as u32), Handle(i as u32)), &[(0, 3)]);
        }

        let runs: Vec<(Material, usize)> = list.runs().map(|(m, draws)| (m, draws.len())).collect();

        assert_eq!(runs, [(SOLID, 2), (TRANSLUCENT, 1), (SOLID, 1)]);
    }

    #[test]
    fn a_part_of_the_list_comes_in_its_own_runs() {
        let mut list = DrawList::default();

        list.clear(TILES.passes());
        for (i, material) in [TILES, TILES, TRANSLUCENT, TILES].into_iter().enumerate() {
            list.push(material, (Handle(i as u32), Handle(i as u32)), &[(0, 3)]);
        }
        assert_eq!(list.count(), 4);

        let runs = |part| -> Vec<(Material, usize)> { list.runs_in(part).map(|(m, draws)| (m, draws.len())).collect() };

        assert_eq!(runs(1..3), [(TILES, 1), (TRANSLUCENT, 1)]);
        assert_eq!(runs(3..4), [(TILES, 1)]);
        assert_eq!(runs(2..2), []);
        // Past the end: what there is
        assert_eq!(runs(3..9), [(TILES, 1)]);
        assert_eq!(runs(7..9), []);
    }
}
