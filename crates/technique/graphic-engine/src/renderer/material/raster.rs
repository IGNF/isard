//! Technique · materials: the vertices and steps that write into a raster pool's slot or a page of the ground, namely
//! the masks, the reprojection and the composition. It does not know the sources of the images.

use isard_rhi::pipeline::{Attribute, Blend, Compare, Format, Rate, Stencil, Step, VertexBuffer};

/// The part of a raster mask cutting a tile of a pool (`Material::RasterMask`)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MaskPart {
    /// The rings of a polygon, as triangles of its points, counted in the stencil's low bit
    Rings,
    /// The box of a polygon, which joins it into the stencil's high bit
    Box,
    /// A triangle over the slot, clearing the texels the mask leaves out
    Cover,
}

/// The points of a mask's polygon (`MaskPart::Rings`, `MaskPart::Box`), two floats each, in clip space over the slot
pub(super) const MASK_BUFFER: [VertexBuffer; 1] = [VertexBuffer {
    stride: 8,
    attributes: &[Attribute {
        location: 0,
        format: Format::Float32x2,
        offset: 0,
    }],
    rate: Rate::Vertex,
}];

/// The rings of a polygon counted, only the stencil being written
pub(super) const MASK_RINGS: [Step; 1] = [Step {
    vertex: "ring",
    fragment: "transparent",
    depth_write: false,
    compare: Compare::Always,
    stencil: Stencil::MaskCount,
    colors: false,
    blend: Blend::Replace,
}];

/// The box of a polygon joining it, only the stencil being written
pub(super) const MASK_BOX: [Step; 1] = [Step {
    stencil: Stencil::MaskJoin,
    ..MASK_RINGS[0]
}];

/// The texels of the slot that the mask leaves out, cleared by their alpha alone
pub(super) const MASK_COVER: [Step; 1] = [Step {
    vertex: "cover",
    fragment: "transparent",
    depth_write: false,
    compare: Compare::Always,
    stencil: Stencil::MaskCleared,
    colors: true,
    blend: Blend::Transparent,
}];

/// A point of a reprojected tile's mesh, its place in the slot in clip space, then in the mosaic in pixels
pub(super) const REPROJECTION_BUFFER: [VertexBuffer; 1] = [VertexBuffer {
    stride: 16,
    attributes: &[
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
    ],
    rate: Rate::Vertex,
}];

/// The pixels of a reprojected tile written into its slot, which was cleared before
pub(super) const REPROJECTION: [Step; 1] = [Step {
    vertex: "vertex",
    fragment: "fragment",
    depth_write: false,
    compare: Compare::Always,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Replace,
}];

/// A raster layer drawn into a composed page as premultiplied colors, over the layers drawn before
/// (`Material::ComposePage`)
pub(super) const COMPOSE_PAGE: [Step; 1] = [Step {
    vertex: "vertex",
    fragment: "fragment",
    depth_write: false,
    compare: Compare::Always,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Premultiplied,
}];
