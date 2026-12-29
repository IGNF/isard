//! Technique · materials: the vertices and steps of the circles, those of the vector tiles and of the circle layers.
//! It does not know what they mark.

use super::step::over;
use crate::scene::sorted_points::Point;
use isard_rhi::pipeline::{Attribute, Blend, Compare, Format, Rate, Stencil, Step, VertexBuffer};

/// The bytes of a circle (`scene::sorted_points::Point`)
pub const POINT_BYTES: u32 = size_of::<Point>() as u32;

/// The attributes of a circle, in order its offset, what the offset's precision leaves and its feature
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

pub(super) const POINT_BUFFER: [VertexBuffer; 1] = [VertexBuffer {
    stride: POINT_BYTES,
    attributes: &POINT_ATTRIBUTES,
    rate: Rate::Instance,
}];

pub(super) const CIRCLES: [Step; 1] = [over(
    ("vertex", "fragment"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Alpha,
)];

pub(super) const PICK_CIRCLES: [Step; 1] = [over(
    ("vertex", "fragment_pick"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Replace,
)];
