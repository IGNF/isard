//! Technique · materials: the vertices and steps of the points of a point cloud, and of their Eye-Dome Lighting. It
//! does not know where the points come from.

use isard_rhi::pipeline::{Attribute, Blend, Compare, Format, Rate, Stencil, Step, VertexBuffer};

/// A point of a point cloud or of a 3D tile (`meshes::vertices::points::STRIDE`), an instance each. It has its
/// position, its color and class, then its intensity and returns. A 3D tile's has its normal instead of these, and
/// whether it has one
pub(super) const POINTS: [VertexBuffer; 1] = [VertexBuffer {
    stride: 20,
    attributes: &[
        Attribute {
            location: 0,
            format: Format::Float32x3,
            offset: 0,
        },
        Attribute {
            location: 1,
            format: Format::Unorm8x4,
            offset: 12,
        },
        Attribute {
            location: 2,
            format: Format::Uint16x2,
            offset: 16,
        },
    ],
    rate: Rate::Instance,
}];

/// The points of a point cloud, opaque, their depth written. Each point tests the clipping volume and moves out if it
/// is cut
pub(super) const POINT_CLOUD: [Step; 1] = [Step {
    vertex: "vertex",
    fragment: "fragment",
    depth_write: true,
    compare: Compare::LessEqual,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Replace,
}];

/// In the picking pass, each point draws its handle
pub(super) const PICK_POINT_CLOUD: [Step; 1] = [Step {
    fragment: "fragment_pick",
    ..POINT_CLOUD[0]
}];

/// Lit points, their colors and their depth packed into the layer's targets (`Material::offscreen`)
pub(super) const POINTS_INTO_EDL: [Step; 1] = [Step {
    fragment: "fragment_into_edl",
    ..POINT_CLOUD[0]
}];

/// The lit points laid over the frame, opaque where a point is, their depth tested and written
pub(super) const EDL: [Step; 1] = [Step {
    vertex: "vertex_screen",
    fragment: "fragment_edl",
    depth_write: true,
    compare: Compare::LessEqual,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Replace,
}];
