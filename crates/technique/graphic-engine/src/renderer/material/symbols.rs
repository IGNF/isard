//! Technique · materials: the vertices and steps of the glyphs and icons of a symbol layer. It does not know where
//! they are placed.

use super::step::over;
use isard_rhi::pipeline::{Attribute, Blend, Compare, Format, Rate, Stencil, Step, VertexBuffer};

/// The attributes of a symbol layer's quad (`isard-layers`' `labels::placement::Quad`), in order its label, its rect,
/// its rect in the atlas, its scale and its angle
const QUAD_ATTRIBUTES: [Attribute; 5] = [
    Attribute {
        location: 0,
        format: Format::Uint32,
        offset: 0,
    },
    Attribute {
        location: 1,
        format: Format::Float32x4,
        offset: 4,
    },
    Attribute {
        location: 2,
        format: Format::Float32x4,
        offset: 20,
    },
    Attribute {
        location: 3,
        format: Format::Float32,
        offset: 36,
    },
    Attribute {
        location: 4,
        format: Format::Float32,
        offset: 40,
    },
];

/// The quads of a symbol layer, an instance each
pub(super) const QUAD_BUFFER: [VertexBuffer; 1] = [VertexBuffer {
    stride: 44,
    attributes: &QUAD_ATTRIBUTES,
    rate: Rate::Instance,
}];

/// The glyphs and icons of a symbol layer, facing the screen, over everything
pub(super) const SYMBOLS: [Step; 1] = [over(
    ("vertex", "fragment"),
    Compare::Always,
    Stencil::None,
    Blend::Alpha,
)];

/// The same, tested against the depth of the hills and of the buildings in front
pub(super) const TESTED_SYMBOLS: [Step; 1] = [over(
    ("vertex", "fragment"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Alpha,
)];
