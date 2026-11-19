//! A material by its interface, as every backend draws it (#538): its vertices' layout, and in each pass the steps it
//! is drawn in (the module's entry points, the depth test and write, the colors written and how they blend). Its
//! groups are `draw::Bindings`, its WGSL `draw::shaders`. A backend makes its pipelines from this alone; one bringing
//! its own shaders keeps the same interface.

use crate::draw::shaders::Shader;
use crate::draw::{Blocks, Material, Pass};

/// The format of a vertex attribute
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// One f32
    Float32,
    /// Two f32
    Float32x2,
    /// One u32
    Uint32,
}

impl Format {
    /// Its bytes
    #[must_use]
    pub const fn bytes(self) -> u32 {
        match self {
            Self::Float32 | Self::Uint32 => 4,
            Self::Float32x2 => 8,
        }
    }
}

/// A vertex attribute: its `@location`, its format, its offset in the vertex (bytes)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attribute {
    /// Its `@location(n)`
    pub location: u32,
    /// Its format
    pub format: Format,
    /// Its offset in the vertex (bytes)
    pub offset: u32,
}

/// The vertices of a material: one buffer, a vertex per step
#[derive(Clone, Copy, Debug)]
pub struct Vertices {
    /// Bytes from a vertex to the next
    pub stride: u32,
    /// Its attributes
    pub attributes: &'static [Attribute],
}

/// The depth test of a step
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compare {
    /// Nearer or as near: the faces hiding one another
    LessEqual,
    /// Exactly where the depth was drawn: a translucent material's colors after its depth, the lights on the faces
    Equal,
}

/// How a step's colors meet what is drawn
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blend {
    /// Written as they are (the picking pass's numbers, a depth packed in a color)
    Replace,
    /// Over what is drawn by their alpha, the target's alpha kept growing (`src·a + dst·(1 − a)`, alpha
    /// `src + dst·(1 − a)`)
    Alpha,
    /// Added (`src + dst`, both): the lights at night
    Add,
}

/// A step a material is drawn in: its pipeline's interface
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    /// The module's vertex entry point
    pub vertex: &'static str,
    /// Its fragment entry point
    pub fragment: &'static str,
    /// The depth written
    pub depth_write: bool,
    /// The depth test
    pub compare: Compare,
    /// The colors written (none: the depth alone)
    pub colors: bool,
    /// How they blend
    pub blend: Blend,
}

/// The blocks' vertex (`city::extrusion::Block`): offset, centroid, feature, level, shade, along, roof
const BLOCK_ATTRIBUTES: [Attribute; 7] = [
    Attribute {
        location: 0,
        format: Format::Float32x2,
        offset: 0,
    },
    Attribute {
        location: 1,
        format: Format::Float32x2,
        offset: 8,
    },
    Attribute {
        location: 2,
        format: Format::Uint32,
        offset: 16,
    },
    Attribute {
        location: 3,
        format: Format::Float32,
        offset: 20,
    },
    Attribute {
        location: 4,
        format: Format::Float32,
        offset: 24,
    },
    Attribute {
        location: 5,
        format: Format::Float32,
        offset: 28,
    },
    Attribute {
        location: 6,
        format: Format::Float32x2,
        offset: 32,
    },
];
const _: () = assert!(size_of::<crate::city::extrusion::Block>() == 40);

/// A step of the blocks' (`vertex`, then `fragment`)
const fn block(fragment: &'static str, depth_write: bool, compare: Compare, colors: bool, blend: Blend) -> Step {
    Step {
        vertex: "vertex",
        fragment,
        depth_write,
        compare,
        colors,
        blend,
    }
}

const SOLID: [Step; 1] = [block("fragment", true, Compare::LessEqual, true, Blend::Alpha)];
/// Their depth, colors not written, then their colors only where that depth is: each pixel its nearest face only
const TRANSLUCENT: [Step; 2] = [
    block("fragment", true, Compare::LessEqual, false, Blend::Alpha),
    block("fragment", false, Compare::Equal, true, Blend::Alpha),
];
const PICK: [Step; 1] = [block("fragment_pick", true, Compare::LessEqual, true, Blend::Replace)];
/// Their depth packed in a color, into a scene's depth (the sun's map, the camera's)
const DEPTH: [Step; 1] = [block(
    "fragment_clip_depth",
    true,
    Compare::LessEqual,
    true,
    Blend::Replace,
)];
/// The lit windows, added on the faces drawn
const LIGHTS: [Step; 1] = [block("fragment_lights", false, Compare::Equal, true, Blend::Add)];

impl Material {
    /// Its module (`draw::shaders`)
    #[must_use]
    pub const fn shader(self) -> Shader<'static> {
        match self {
            Self::Blocks {
                source: Blocks::Batches,
                ..
            } => Shader::Extrusions,
            Self::Blocks {
                source: Blocks::Tiles, ..
            } => Shader::VectorBlocks,
        }
    }

    /// Its vertices
    #[must_use]
    pub const fn vertices(self) -> Vertices {
        match self {
            Self::Blocks { .. } => Vertices {
                stride: 40,
                attributes: &BLOCK_ATTRIBUTES,
            },
        }
    }

    /// The steps it is drawn in, in turn, in `pass` (each over all the run's draws)
    #[must_use]
    pub const fn steps(self, pass: Pass) -> &'static [Step] {
        match (self, pass) {
            (Self::Blocks { translucent: true, .. }, Pass::Color) => &TRANSLUCENT,
            (Self::Blocks { .. }, Pass::Color) => &SOLID,
            (Self::Blocks { .. }, Pass::Pick) => &PICK,
            (Self::Blocks { .. }, Pass::Depth) => &DEPTH,
            (Self::Blocks { .. }, Pass::Lights) => &LIGHTS,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_blocks_attributes_tile_their_vertex() {
        let vertices = (Material::Blocks {
            translucent: false,
            source: Blocks::Batches,
        })
        .vertices();
        let end = vertices.attributes.iter().fold(0, |at, a| {
            assert_eq!(a.offset, at, "attribute {} where the last ended", a.location);
            at + a.format.bytes()
        });

        assert_eq!(end, vertices.stride);
    }
}
