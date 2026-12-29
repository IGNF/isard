//! Technique · materials: the vertices and steps of the extruded blocks, such as buildings. It does not know where
//! the blocks come from.

use isard_rhi::pipeline::{Attribute, Blend, Compare, Format, Rate, Stencil, Step, VertexBuffer};

/// The attributes of a block's vertex (`isard_layers::city::extrusion::Block`), in order its offset, centroid,
/// feature, level, shade, position along the wall and roof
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

pub(super) const BLOCK_BUFFER: [VertexBuffer; 1] = [VertexBuffer {
    stride: 40,
    attributes: &BLOCK_ATTRIBUTES,
    rate: Rate::Vertex,
}];

/// A step of the blocks, from `vertex` to `fragment`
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

pub(super) const SOLID: [Step; 1] = [block("fragment", true, Compare::LessEqual, true, Blend::Alpha)];

/// Translucent blocks. Their depth first, without the colors, then their colors only where that depth is, so that
/// each pixel shows its nearest face only
pub(super) const TRANSLUCENT: [Step; 2] = [
    block("fragment", true, Compare::LessEqual, false, Blend::Alpha),
    block("fragment", false, Compare::Equal, true, Blend::Alpha),
];

pub(super) const PICK: [Step; 1] = [block("fragment_pick", true, Compare::LessEqual, true, Blend::Replace)];

/// Their depth packed in a color, into the depth of a scene seen from the sun or from the camera
pub(super) const DEPTH: [Step; 1] = [block(
    "fragment_clip_depth",
    true,
    Compare::LessEqual,
    true,
    Blend::Replace,
)];

/// The lit windows, added on the faces drawn
pub(super) const LIGHTS: [Step; 1] = [block("fragment_lights", false, Compare::Equal, true, Blend::Add)];
