//! Technique · materials: the vertices and steps of an immersive session, the image of each eye and the rays of the
//! controllers. It does not know the headset.

use isard_rhi::pipeline::{Attribute, Blend, Compare, Format, Rate, Stencil, Step, VertexBuffer};

/// The format of an immersive session's layer, as the headset gives it (`Material::Eye`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EyeLayer {
    /// Four channels of 8 bits, normalized
    Rgba8,
    /// The same, blue first
    Bgra8,
    /// Four half floats
    Rgba16Float,
}

/// Bytes of a vertex of a controller's ray (`Material::EyeRays`)
pub const RAY_VERTEX_BYTES: u32 = 32;

/// A vertex of a controller's ray, its position in clip space then its color
pub(super) const RAY_BUFFER: [VertexBuffer; 1] = [VertexBuffer {
    stride: RAY_VERTEX_BYTES,
    attributes: &[
        Attribute {
            location: 0,
            format: Format::Float32x4,
            offset: 0,
        },
        Attribute {
            location: 1,
            format: Format::Float32x4,
            offset: 16,
        },
    ],
    rate: Rate::Vertex,
}];

/// An eye of an immersive session laid into its layer, its pixels as they are (`Material::Eye`)
pub(super) const EYE: [Step; 1] = [Step {
    vertex: "vertex",
    fragment: "fragment",
    depth_write: false,
    compare: Compare::Always,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Replace,
}];

/// The controllers' rays over it (`Material::EyeRays`)
pub(super) const EYE_RAYS: [Step; 1] = [Step {
    vertex: "ray_vertex",
    fragment: "ray_fragment",
    ..EYE[0]
}];
