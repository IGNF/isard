//! Technique · materials: the forms of step and of vertex buffer that several materials share. It does not know
//! which.

use isard_rhi::pipeline::{Blend, Compare, Stencil, Step, Topology, VertexBuffer, Vertices, Winding};

/// A step from `vertex` to `fragment` over the frame's colors, its depth not written
pub(super) const fn over(
    (vertex, fragment): (&'static str, &'static str),
    compare: Compare,
    stencil: Stencil,
    blend: Blend,
) -> Step {
    Step {
        vertex,
        fragment,
        depth_write: false,
        compare,
        stencil,
        colors: true,
        blend,
    }
}

/// The vertices of the materials that have a single buffer, both faces drawn
pub(super) const fn one(buffer: &'static [VertexBuffer; 1], topology: Topology) -> Vertices {
    Vertices {
        buffers: buffer,
        topology,
        front: Winding::Counterclockwise,
        cull: false,
    }
}

/// A step from `vertex` to `fragment` over what is drawn, blended by its alpha, the depth neither tested nor written
pub(super) const fn over_all((vertex, fragment): (&'static str, &'static str)) -> Step {
    Step {
        vertex,
        fragment,
        depth_write: false,
        compare: Compare::Always,
        stencil: Stencil::None,
        colors: true,
        blend: Blend::Alpha,
    }
}
