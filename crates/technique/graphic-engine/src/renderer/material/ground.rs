//! Technique · materials: the vertices and steps of the ground, flat or in relief, and of the globe's base under it.
//! It does not know which layers the ground shows.

use super::step::over_all;
use isard_rhi::pipeline::{Attribute, Blend, Compare, Format, Rate, Stencil, Step, VertexBuffer};

/// Floats of an instance of the ground, which is a tile. They are its rect on the plane (4) and in Mercator (4), the
/// page it reads (11, written by `pages::Sample::write`), which is a layer's own or a group's composed, then its
/// heights, as an offset (2), a scale (1) and a slot (1) in the elevation pool
pub const INSTANCE: usize = 8 + 11 + 4;

/// The attribute of the ground's grid (`scene::tile_grid`), two floats a vertex
const GRID_ATTRIBUTES: [Attribute; 1] = [Attribute {
    location: 0,
    format: Format::Float32x2,
    offset: 0,
}];

/// The attributes of a tile of the ground (`INSTANCE` floats). They are its two rects (locations 1 and 2), the
/// coordinates of its page and of the page that stands in for it (3 and 4), their slots (5), then the heights (6)
const TILE_ATTRIBUTES: [Attribute; 6] = [
    Attribute {
        location: 1,
        format: Format::Float32x4,
        offset: 0,
    },
    Attribute {
        location: 2,
        format: Format::Float32x4,
        offset: 16,
    },
    Attribute {
        location: 3,
        format: Format::Float32x4,
        offset: 32,
    },
    Attribute {
        location: 4,
        format: Format::Float32x4,
        offset: 48,
    },
    Attribute {
        location: 5,
        format: Format::Float32x3,
        offset: 64,
    },
    Attribute {
        location: 6,
        format: Format::Float32x4,
        offset: 76,
    },
];

/// The ground's buffers, the vertices of its grid and its tiles as instances
pub(super) const GROUND_BUFFERS: [VertexBuffer; 2] = [
    VertexBuffer {
        stride: 8,
        attributes: &GRID_ATTRIBUTES,
        rate: Rate::Vertex,
    },
    VertexBuffer {
        stride: (INSTANCE * 4) as u32,
        attributes: &TILE_ATTRIBUTES,
        rate: Rate::Instance,
    },
];

/// A step of the ground, from `vertex` to `fragment`
pub(super) const fn ground(
    fragment: &'static str,
    depth_write: bool,
    compare: Compare,
    colors: bool,
    blend: Blend,
) -> Step {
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

/// The ground over the plane or the sphere, drawn first, under all the rest. Its composited layers are premultiplied
pub(super) const FLAT_GROUND: [Step; 1] = [ground("fragment", false, Compare::Always, true, Blend::Premultiplied)];

/// The ground in relief, whose hills hide one another and what is drawn after
pub(super) const LIFTED_GROUND: [Step; 1] = [ground("fragment", true, Compare::LessEqual, true, Blend::Premultiplied)];

/// The relief's depth, into the depth of a scene seen from the sun or from the camera
pub(super) const GROUND_DEPTH: [Step; 1] = [ground("fragment_depth", true, Compare::LessEqual, true, Blend::Replace)];

/// The relief's depth alone into the picking pass, without color, so that the hills hide what lies behind them
pub(super) const GROUND_PICK: [Step; 1] = [ground(
    "fragment_depth",
    true,
    Compare::LessEqual,
    false,
    Blend::Replace,
)];

/// The patches of the globe's base, with the vertices of its grid and, as instances, the bounds of each patch in
/// longitudes and latitudes
pub(super) const GLOBE_BUFFERS: [VertexBuffer; 2] = [
    GROUND_BUFFERS[0],
    VertexBuffer {
        stride: 16,
        attributes: &[Attribute {
            location: 1,
            format: Format::Float32x4,
            offset: 0,
        }],
        rate: Rate::Instance,
    },
];

/// The globe's base under the tiles
pub(super) const GLOBE: [Step; 1] = [over_all(("vertex", "fragment"))];

/// The images of the poles over it
pub(super) const CAPS: [Step; 1] = [over_all(("vertex_cap", "fragment_cap"))];
