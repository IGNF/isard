//! Technique · materials: the steps of what is drawn over the whole screen or laid on it, such as the sky, the
//! shadows, the viewsheds and the projected images. It does not know when they are drawn.

use super::step::{over, over_all};
use isard_rhi::pipeline::{Attribute, Blend, Compare, Format, Rate, Stencil, Step, VertexBuffer};

/// Space behind the globe, a triangle over the screen
pub(super) const SPACE: [Step; 1] = [over_all(("screen", "space_color"))];

/// The sky over the plane, a triangle over the screen
pub(super) const ATMOSPHERE: [Step; 1] = [over_all(("screen", "atmosphere_color"))];

/// The sun's shadows and the night, multiplied into the frame from the camera's depth and the sun's map
pub(super) const SHADE: [Step; 1] = [Step {
    blend: Blend::Multiply,
    ..over_all(("vertex", "fragment"))
}];

/// The camera's depth copied, its pixels as they are (`Material::DepthCopy`)
pub(super) const DEPTH_COPY: [Step; 1] = [Step {
    vertex: "vertex",
    fragment: "fragment",
    depth_write: false,
    compare: Compare::Always,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Replace,
}];

/// A viewshed's observer compared into the accumulation (`Material::ViewshedCompare`), which keeps the largest value
/// of all the observers
pub(super) const VIEWSHED_COMPARE: [Step; 1] = [Step {
    vertex: "vertex_screen",
    fragment: "fragment_compare",
    depth_write: false,
    compare: Compare::Always,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Max,
}];

/// A viewshed's tint, multiplied into the frame without testing or writing its depth (`Material::ViewshedTint`)
pub(super) const VIEWSHED_TINT: [Step; 1] = [over(
    ("vertex_screen", "fragment_filter"),
    Compare::Always,
    Stencil::None,
    Blend::Multiply,
)];

/// A viewshed's coverage volume, a haze over the frame (`Material::ViewshedVolume`)
pub(super) const VIEWSHED_VOLUME: [Step; 1] = [over(
    ("vertex_screen", "fragment_filter"),
    Compare::Always,
    Stencil::None,
    Blend::Alpha,
)];

/// A panorama's images laid over the frame by their alpha
pub(super) const PANORAMA: [Step; 1] = [over_all(("vertex", "fragment"))];

/// A projector's image laid over the frame by its alpha
pub(super) const PROJECTOR: [Step; 1] = [over_all(("vertex_screen", "fragment_project"))];

/// A quad's image, hidden by what stands before it
pub(super) const QUAD: [Step; 1] = [over(
    ("vertex_quad", "fragment_quad"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Alpha,
)];

/// The band of an outline where the scene hides it, faint
pub(super) const OUTLINE_BEHIND: [Step; 1] = [over(
    ("vertex_outline", "fragment_outline_faint"),
    Compare::Greater,
    Stencil::None,
    Blend::Alpha,
)];

/// The band of an outline where nothing hides it, solid
pub(super) const OUTLINE: [Step; 1] = [over(
    ("vertex_outline", "fragment_outline"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Alpha,
)];

/// A vertex of an outline's band (`outlines::CORNERS`), the two ends of its segment then its corner, along and across
pub(super) const OUTLINE_BUFFER: [VertexBuffer; 1] = [VertexBuffer {
    stride: 32,
    attributes: &[
        Attribute {
            location: 0,
            format: Format::Float32x3,
            offset: 0,
        },
        Attribute {
            location: 1,
            format: Format::Float32x3,
            offset: 12,
        },
        Attribute {
            location: 2,
            format: Format::Float32x2,
            offset: 24,
        },
    ],
    rate: Rate::Vertex,
}];
