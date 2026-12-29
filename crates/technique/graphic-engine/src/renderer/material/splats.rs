//! Technique · materials: the vertices and steps of the Gaussian splats, once projected and sorted for the frame. It
//! does not know how they are sorted.

use isard_rhi::pipeline::{Attribute, Blend, Compare, Format, Rate, Stencil, Step, VertexBuffer};

/// The splats of a 3D tile projected for the frame, an instance each, back to front. The `project` kernel of
/// `splats.wgsl` writes 32 bytes for each. They are its center in clip space, its two axes in device pixels as two
/// half floats each, its color and opacity, and its extent
pub(super) const SPLATS: [VertexBuffer; 1] = [VertexBuffer {
    stride: 32,
    attributes: &[
        Attribute {
            location: 0,
            format: Format::Float32x4,
            offset: 0,
        },
        Attribute {
            location: 1,
            format: Format::Float16x2,
            offset: 16,
        },
        Attribute {
            location: 2,
            format: Format::Float16x2,
            offset: 20,
        },
        Attribute {
            location: 3,
            format: Format::Unorm8x4,
            offset: 24,
        },
        Attribute {
            location: 4,
            format: Format::Float32,
            offset: 28,
        },
    ],
    rate: Rate::Instance,
}];

/// A 3D tile's splats over the finest level drawn (`Stencil::Leveled`), blended back to front as premultiplied
/// colors. The depth is tested, not written
pub(super) const SPLAT_STEPS: [Step; 1] = [Step {
    vertex: "vertex_projected",
    fragment: "fragment_splat",
    depth_write: false,
    compare: Compare::LessEqual,
    stencil: Stencil::Leveled,
    colors: true,
    blend: Blend::Premultiplied,
}];

/// The splats drawn off the frame into the layer's target (`Material::SplatsAlone`), blended back to front as
/// premultiplied colors. There is no depth there, and the fragment reads and tests the scene's
pub(super) const SPLATS_ALONE: [Step; 1] = [Step {
    vertex: "vertex_projected",
    fragment: "fragment_splat_alone",
    depth_write: false,
    compare: Compare::Always,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Premultiplied,
}];

/// The premultiplied colors of that target laid over the frame, over everything (`Material::SplatsCompose`)
pub(super) const SPLATS_LAID: [Step; 1] = [Step {
    vertex: "vertex",
    fragment: "fragment",
    depth_write: false,
    compare: Compare::Always,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Premultiplied,
}];
