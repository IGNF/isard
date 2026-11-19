//! A frame's draw list: what a layer draws, with which material, in which of the frame's passes, said in plain types
//! (handles, ranges, no GPU object). The layer makes its list when it prepares the frame; a backend (`isard-wgpu`'s
//! `render::draw`) encodes it into each pass the list takes part in, with the pipelines of its materials and the GPU
//! objects its handles name. The passes and what each reads and writes: `graph`.
//!
//! The materials are specialised, one per kind of geometry (`Material`), each keeping its own vertices, uniforms and
//! shader: nothing is converted to a generic format on the way, so that a draw through the list costs what the layer's
//! own encoding cost.

pub mod graph;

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

#[cfg(test)]
mod tests;
