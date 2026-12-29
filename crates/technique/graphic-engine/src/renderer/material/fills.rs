//! Technique · materials: the vertices and steps of the flat fills and of the volumes built on them. It does not know
//! which layer they are of.

use super::step::over;
use crate::scene::shapes::Vertex;
use isard_rhi::pipeline::{Attribute, Blend, Compare, Format, Rate, Stencil, Step, VertexBuffer};

/// The attributes of a fill's vertex (`scene::shapes::Vertex`), in order its position, what the position's precision
/// leaves, its feature and its level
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

pub(super) const FILL_BUFFER: [VertexBuffer; 1] = [VertexBuffer {
    stride: size_of::<Vertex>() as u32,
    attributes: &FILL_ATTRIBUTES,
    rate: Rate::Vertex,
}];

/// On flat ground, the triangles as they are, over everything drawn
pub(super) const FLAT_FILLS: [Step; 1] = [over(
    ("vertex", "fragment"),
    Compare::Always,
    Stencil::None,
    Blend::Alpha,
)];

/// In a page of the ground, the fills go under what the page holds already, for a style's background before its
/// raster layers, which are composed first
pub(super) const UNDER_FILLS: [Step; 1] = [over(
    ("vertex", "fragment"),
    Compare::Always,
    Stencil::None,
    Blend::Under,
)];

/// The ids of a fill layer's features, which the effects read, in the picking pass
pub(super) const FILL_IDS: [Step; 1] = [over(
    ("vertex", "fragment_ids"),
    Compare::Always,
    Stencil::None,
    Blend::Replace,
)];

/// The bytes of a volume's vertex (`city::volumes::mesh::VolumeVertex`). The volume layer checks its size, as both
/// are known there
pub const VOLUME_BYTES: u32 = 28;

/// The attributes of a volume's vertex, those of a fill then the sea level there
const VOLUME_ATTRIBUTES: [Attribute; 5] = {
    let [hi, lo, feature, level] = FILL_ATTRIBUTES;

    [
        hi,
        lo,
        feature,
        level,
        Attribute {
            location: 4,
            format: Format::Float32,
            offset: 24,
        },
    ]
};

pub(super) const VOLUME_BUFFER: [VertexBuffer; 1] = [VertexBuffer {
    stride: VOLUME_BYTES,
    attributes: &VOLUME_ATTRIBUTES,
    rate: Rate::Vertex,
}];

/// The prisms of a volume layer. They are translucent, hidden by what stands before them, and hide nothing. They are
/// picked the same way
pub(super) const VOLUMES: [Step; 1] = [over(
    ("vertex", "fragment"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Alpha,
)];

pub(super) const PICK_VOLUMES: [Step; 1] = [over(
    ("vertex", "fragment_pick"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Replace,
)];
