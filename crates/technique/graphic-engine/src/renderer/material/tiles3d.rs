//! Technique · materials: the vertices and steps of the meshes and points of the 3D Tiles, drawn over the finest
//! level at each pixel. It does not know the tiles' formats.

use super::models::{ModelPart, model_step};
use crate::renderer::draw::Pass;
use crate::renderer::meshes::vertices::QUANTIZED_STRIDE;
use isard_rhi::pipeline::{Attribute, Blend, Compare, Format, Rate, Stencil, Step, VertexBuffer};

/// The attributes of a 3D tile's quantized vertex (`meshes::vertices::QUANTIZED_STRIDE`), its position in the tile's
/// box then its texture coordinates in their range
const TILE_VERTEX: [Attribute; 2] = [
    Attribute {
        location: 0,
        format: Format::Uint32x2,
        offset: 0,
    },
    Attribute {
        location: 1,
        format: Format::Unorm16x2,
        offset: 8,
    },
];

/// A 3D tile's vertices
pub(super) const TILE_PLAIN: [VertexBuffer; 1] = [VertexBuffer {
    stride: QUANTIZED_STRIDE as u32,
    attributes: &TILE_VERTEX,
    rate: Rate::Vertex,
}];

/// The same, then the features of its vertices
pub(super) const TILE_FEATURED: [VertexBuffer; 2] = [
    TILE_PLAIN[0],
    VertexBuffer {
        stride: 4,
        attributes: &[Attribute {
            location: 2,
            format: Format::Float32,
            offset: 0,
        }],
        rate: Rate::Vertex,
    },
];

/// A 3D tile's steps from a vertex entry point. In the frame, in the picking pass and in a scene's depth, they draw
/// over the finest level at each pixel (`Stencil::Level`)
struct TileSteps {
    color: [Step; 1],
    pick: [Step; 1],
    depth: [Step; 1],
    /// Its lit windows at night, added on the faces drawn
    lights: [Step; 1],
}

impl TileSteps {
    const fn of(vertex: &'static str) -> Self {
        Self {
            color: [level_step((vertex, "fragment"), Blend::Alpha)],
            pick: [level_step((vertex, "fragment_pick"), Blend::Replace)],
            depth: [level_step((vertex, "fragment_clip_depth"), Blend::Replace)],
            lights: [model_step(
                (vertex, "fragment_lights"),
                false,
                Compare::Equal,
                Blend::Add,
            )],
        }
    }
}

/// A 3D tile's step from `vertex` to `fragment` over the finest level drawn at each pixel, its depth tested and
/// written
const fn level_step((vertex, fragment): (&'static str, &'static str), blend: Blend) -> Step {
    Step {
        vertex,
        fragment,
        depth_write: true,
        compare: Compare::LessEqual,
        stencil: Stencil::Level,
        colors: true,
        blend,
    }
}

const PLAIN_TILE: TileSteps = TileSteps::of("vertex_plain");

const FEATURED_TILE: TileSteps = TileSteps::of("vertex");

/// A 3D tile's points, facing the screen, over the finest level. Their depth is tested, but neither it nor the
/// stencil is written
pub(super) const TILE_POINT_STEPS: [Step; 1] = [Step {
    vertex: "vertex_point",
    fragment: "fragment_point",
    depth_write: false,
    compare: Compare::LessEqual,
    stencil: Stencil::Leveled,
    colors: true,
    blend: Blend::Alpha,
}];

/// A 3D tile's steps in `pass`, according to whether its vertices have features and to the part of its draws it is
pub(super) const fn tile_steps((featured, part): (bool, ModelPart), pass: Pass) -> &'static [Step] {
    let steps = if featured { &FEATURED_TILE } else { &PLAIN_TILE };

    match (part, pass) {
        (ModelPart::Seen, Pass::Color) => &steps.color,
        (ModelPart::Lit, Pass::Lights) => &steps.lights,
        (ModelPart::Picked, Pass::Pick) => &steps.pick,
        (ModelPart::Shadow, Pass::Depth) => &steps.depth,
        _ => &[],
    }
}
