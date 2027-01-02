//! Technique · materials: the vertices and steps of the lines, those of the vector tiles, of the line layers and of
//! the flows. It does not know what the lines are of.

use super::step::over;
use crate::renderer::draw::Pass;
use isard_rhi::pipeline::{Attribute, Blend, Compare, Format, Rate, Stencil, Step, VertexBuffer};

/// The bytes of a piece of a vector tile's line (`isard_layers::vector_tiles::geometry::TilePiece`). Its size is checked
/// there, where both are known
pub const PIECE_BYTES: u32 = 36;

/// The attributes of a piece of a vector tile's line, in order its ends, the fractions of its line's length at them,
/// its line and its bends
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

pub(super) const PIECE_BUFFER: [VertexBuffer; 1] = [VertexBuffer {
    stride: PIECE_BYTES,
    attributes: &PIECE_ATTRIBUTES,
    rate: Rate::Instance,
}];

/// Lines bent along the relief, hidden by what is nearer. The pieces of a tile are hidden at their ends only
/// (`tiles::own_slots`)
pub(super) const LINES: [Step; 1] = [over(
    ("vertex_bent", "fragment_bent"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Alpha,
)];

/// The same lines, each pixel blended once
pub(super) const TRANSLUCENT_LINES: [Step; 1] = [over(
    ("vertex_bent", "fragment_bent"),
    Compare::LessEqual,
    Stencil::Once,
    Blend::Alpha,
)];

pub(super) const PICK_LINES: [Step; 1] = [over(
    ("vertex_bent", "fragment_pick_bent"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Replace,
)];

/// The glow of a lit street at night, added
pub(super) const GLOW: [Step; 1] = [over(
    ("vertex_bent", "fragment_glow_bent"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Add,
)];

/// The attributes of a piece of a line layer (`scene::pieces::Piece`), in order its ends, their fractions and its
/// line
const LINE_PIECE_ATTRIBUTES: [Attribute; 3] = [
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
];

/// The pieces of a line layer, an instance each. On the ground, only the first buffer is read. In space, the second
/// gives the heights of their ends
pub(super) const LINE_BUFFERS: [VertexBuffer; 2] = [
    VertexBuffer {
        stride: 28,
        attributes: &LINE_PIECE_ATTRIBUTES,
        rate: Rate::Instance,
    },
    VertexBuffer {
        stride: 8,
        attributes: &[Attribute {
            location: 3,
            format: Format::Float32x2,
            offset: 0,
        }],
        rate: Rate::Instance,
    },
];

/// A step of a line layer over the frame, hidden by the hills. Its vertex entry point is `vertex_lifted` in space and
/// `vertex` on the ground
pub(super) const fn line(lifted: bool, fragment: &'static str, stencil: Stencil, blend: Blend) -> Step {
    over(
        (if lifted { "vertex_lifted" } else { "vertex" }, fragment),
        Compare::LessEqual,
        stencil,
        blend,
    )
}

/// The lines on the ground
const FEATURE_LINES: [Step; 1] = [line(false, "fragment", Stencil::None, Blend::Alpha)];

/// The translucent lines on the ground, each pixel blended once as their joins overlap
const FEATURE_LINES_ONCE: [Step; 1] = [line(false, "fragment", Stencil::Once, Blend::Alpha)];

const LIFTED_LINES: [Step; 1] = [line(true, "fragment", Stencil::None, Blend::Alpha)];

const LIFTED_LINES_ONCE: [Step; 1] = [line(true, "fragment", Stencil::Once, Blend::Alpha)];

const PICK_FEATURE_LINES: [Step; 1] = [line(false, "fragment_pick", Stencil::None, Blend::Replace)];

const PICK_LIFTED_LINES: [Step; 1] = [line(true, "fragment_pick", Stencil::None, Blend::Replace)];

/// The steps of a line layer in `pass`, on the ground or in space (`lifted`). The pixels of a translucent one are
/// each blended once
pub(super) const fn line_steps((translucent, lifted): (bool, bool), pass: Pass) -> &'static [Step] {
    match (pass, lifted, translucent) {
        // On the ground, into the frame, and into a composed page of the ground over the relief (`ground_pages`)
        (Pass::Color | Pass::Offscreen, false, false) => &FEATURE_LINES,
        (Pass::Color | Pass::Offscreen, false, true) => &FEATURE_LINES_ONCE,
        (Pass::Color, true, false) => &LIFTED_LINES,
        (Pass::Color, true, true) => &LIFTED_LINES_ONCE,
        (Pass::Pick, false, _) => &PICK_FEATURE_LINES,
        (Pass::Pick, true, _) => &PICK_LIFTED_LINES,
        (Pass::Depth | Pass::Lights | Pass::Offscreen, ..) => &[],
    }
}

/// The trails of a flow, hidden by the relief and by the buildings in front of them
pub(super) const FLOW: [Step; 1] = [over(
    ("vertex", "fragment"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Alpha,
)];
