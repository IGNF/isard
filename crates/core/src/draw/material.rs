//! A material by its interface, as every backend draws it (#538): its vertices' layout, and in each pass the steps it
//! is drawn in (the module's entry points, the depth test and write, the stencil, the colors written and how they
//! blend). Its groups are `draw::Bindings`, its WGSL `draw::shaders`. A backend makes its pipelines from this alone;
//! one bringing its own shaders keeps the same interface.

use crate::draw::shaders::Shader;
use crate::draw::{Blocks, Material, Pass};
use crate::mesh::points::Point;
use crate::mesh::shapes::Vertex;

/// The format of a vertex attribute
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// One f32
    Float32,
    /// Two f32
    Float32x2,
    /// Four f32
    Float32x4,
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
            Self::Float32x4 => 16,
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

/// What a step of the vertex buffer is
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rate {
    /// A vertex: the mesh's triangles, through its indices
    Vertex,
    /// An instance: each drawn as the same vertices (`draw::Span::vertices`), told apart by their number alone
    Instance,
}

/// How the vertices make triangles
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Topology {
    /// Three at a time
    Triangles,
    /// A strip: each vertex past the second makes one with the two before it
    Strip,
}

/// The vertices of a material: one buffer
#[derive(Clone, Copy, Debug)]
pub struct Vertices {
    /// Bytes from a step to the next
    pub stride: u32,
    /// Its attributes
    pub attributes: &'static [Attribute],
    /// What a step is
    pub rate: Rate,
    /// How they make triangles
    pub topology: Topology,
}

/// The depth test of a step
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compare {
    /// None: drawn over everything (a fill on flat ground, the colors of a shadow volume)
    Always,
    /// Nearer: a shadow volume's faces counted where they are behind the ground (`Stencil::Count`)
    Less,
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

/// What a step does with the stencil
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stencil {
    /// Nothing
    None,
    /// A shadow volume's faces counted where they lie behind the ground, from a clear stencil (the backend clears it
    /// before the run): the back faces add one, the front ones take one away, both wrapping. What is under the ground
    /// inside the volume ends not zero
    Count,
    /// Drawn where the count is not zero, the count cleared on the way: each pixel colored once, the stencil left
    /// clear
    Counted,
    /// Each pixel drawn once in the run: drawn where the stencil is not the run's reference, which it then holds (the
    /// backend gives each run of such a step a reference of its own): a translucent line's joins and pieces blended
    /// once
    Once,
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
    /// The stencil
    pub stencil: Stencil,
    /// The colors written (none: the depth alone)
    pub colors: bool,
    /// How they blend
    pub blend: Blend,
}

/// The blocks' vertex (`city::extrusion::Block`, its size checked where both are known: `isard-scene`): offset,
/// centroid, feature, level, shade, along, roof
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

/// A step of the blocks' (`vertex`, then `fragment`)
const fn block(fragment: &'static str, depth_write: bool, compare: Compare, colors: bool, blend: Blend) -> Step {
    Step {
        vertex: "vertex",
        fragment,
        depth_write,
        compare,
        stencil: Stencil::None,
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

/// A vector tile's fill vertex (`mesh::shapes::Vertex`): position, what it leaves, feature, level
const FILL_ATTRIBUTES: [Attribute; 4] = [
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
];

/// A vector tile's line piece's bytes (`cartography::vector_tiles::TilePiece`, its size checked where both are known:
/// the vector layer's)
pub const PIECE_BYTES: u32 = 36;

/// A vector tile's line piece: its ends, its widths, its feature, its bends
const PIECE_ATTRIBUTES: [Attribute; 4] = [
    Attribute {
        location: 0,
        format: Format::Float32x4,
        offset: 0,
    },
    Attribute {
        location: 1,
        format: Format::Float32x2,
        offset: 16,
    },
    Attribute {
        location: 2,
        format: Format::Uint32,
        offset: 24,
    },
    Attribute {
        location: 3,
        format: Format::Float32x2,
        offset: 28,
    },
];

/// A vector tile's circle (`mesh::points::Point`): its offset, what the offset leaves, its feature
const POINT_ATTRIBUTES: [Attribute; 3] = [
    Attribute {
        location: 0,
        format: Format::Float32x2,
        offset: 0,
    },
    Attribute {
        location: 2,
        format: Format::Float32x2,
        offset: 8,
    },
    Attribute {
        location: 1,
        format: Format::Uint32,
        offset: 16,
    },
];

/// A step over the frame's colors, its depth not written (`fragment` after `vertex`)
const fn over(
    (vertex, fragment): (&'static str, &'static str),
    compare: Compare,
    stencil: Stencil,
    blend: Blend,
) -> Step {
    Step {
        vertex,
        fragment,
        depth_write: false,
        compare,
        stencil,
        colors: true,
        blend,
    }
}

/// On flat ground: the triangles as they are, over everything drawn
const FLAT_FILLS: [Step; 1] = [over(
    ("vertex", "fragment"),
    Compare::Always,
    Stencil::None,
    Blend::Alpha,
)];
/// Over the relief, a shadow volume: its prisms' faces counted behind the ground, then the ground colored where the
/// count says, once per pixel
const VOLUME_FILLS: [Step; 2] = [
    Step {
        colors: false,
        ..over(("vertex", "fragment"), Compare::Less, Stencil::Count, Blend::Alpha)
    },
    over(("vertex", "fragment"), Compare::Always, Stencil::Counted, Blend::Alpha),
];
/// Bent along the relief, hidden by what is nearer
const LINES: [Step; 1] = [over(
    ("vertex_bent", "fragment_bent"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Alpha,
)];
/// The same, each pixel blended once
const TRANSLUCENT_LINES: [Step; 1] = [over(
    ("vertex_bent", "fragment_bent"),
    Compare::LessEqual,
    Stencil::Once,
    Blend::Alpha,
)];
const PICK_LINES: [Step; 1] = [over(
    ("vertex_bent", "fragment_pick_bent"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Replace,
)];
/// A lit street's glow at night, added
const GLOW: [Step; 1] = [over(
    ("vertex_bent", "fragment_glow_bent"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Add,
)];
const CIRCLES: [Step; 1] = [over(
    ("vertex", "fragment"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Alpha,
)];
const PICK_CIRCLES: [Step; 1] = [over(
    ("vertex", "fragment_pick"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Replace,
)];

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
            Self::TileFills { .. } => Shader::VectorFills,
            Self::TileLines { .. } | Self::TileGlow => Shader::VectorLines,
            Self::TileCircles => Shader::VectorCircles,
        }
    }

    /// Its vertices
    #[must_use]
    pub const fn vertices(self) -> Vertices {
        match self {
            Self::Blocks { .. } => Vertices {
                stride: 40,
                attributes: &BLOCK_ATTRIBUTES,
                rate: Rate::Vertex,
                topology: Topology::Triangles,
            },
            Self::TileFills { .. } => Vertices {
                stride: size_of::<Vertex>() as u32,
                attributes: &FILL_ATTRIBUTES,
                rate: Rate::Vertex,
                topology: Topology::Triangles,
            },
            Self::TileLines { .. } | Self::TileGlow => Vertices {
                stride: PIECE_BYTES,
                attributes: &PIECE_ATTRIBUTES,
                rate: Rate::Instance,
                topology: Topology::Strip,
            },
            Self::TileCircles => Vertices {
                stride: size_of::<Point>() as u32,
                attributes: &POINT_ATTRIBUTES,
                rate: Rate::Instance,
                topology: Topology::Strip,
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
            (Self::TileFills { volume: false }, Pass::Color) => &FLAT_FILLS,
            (Self::TileFills { volume: true }, Pass::Color) => &VOLUME_FILLS,
            (Self::TileLines { translucent: false }, Pass::Color) => &LINES,
            (Self::TileLines { translucent: true }, Pass::Color) => &TRANSLUCENT_LINES,
            (Self::TileLines { .. }, Pass::Pick) => &PICK_LINES,
            (Self::TileGlow, Pass::Lights) => &GLOW,
            (Self::TileCircles, Pass::Color) => &CIRCLES,
            (Self::TileCircles, Pass::Pick) => &PICK_CIRCLES,
            (Self::TileFills { .. } | Self::TileLines { .. } | Self::TileGlow | Self::TileCircles, _) => &[],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_materials_attributes_tile_its_vertex() {
        let materials = [
            Material::Blocks {
                translucent: false,
                source: Blocks::Batches,
            },
            Material::TileFills { volume: false },
            Material::TileLines { translucent: false },
            Material::TileCircles,
        ];

        for material in materials {
            let vertices = material.vertices();
            let end = vertices.attributes.iter().fold(0, |at, a| {
                assert_eq!(
                    a.offset, at,
                    "{material:?}: attribute {} where the last ended",
                    a.location
                );
                at + a.format.bytes()
            });

            assert_eq!(end, vertices.stride, "{material:?}");
        }
    }

    #[test]
    fn a_material_has_steps_in_the_passes_it_takes_part_in_only() {
        let materials = [
            Material::Blocks {
                translucent: true,
                source: Blocks::Tiles,
            },
            Material::TileFills { volume: true },
            Material::TileLines { translucent: true },
            Material::TileGlow,
            Material::TileCircles,
        ];

        for material in materials {
            for pass in [Pass::Color, Pass::Depth, Pass::Lights, Pass::Pick] {
                assert_eq!(
                    material.passes().has(pass),
                    !material.steps(pass).is_empty(),
                    "{material:?} in {pass:?}"
                );
            }
        }
    }
}
