//! A pipeline's description (`pipeline`) as wgpu takes it: its vertex buffers and primitives, its colors' blending,
//! its depth test and its stencil, as the Metal backend makes the same description (`metal::pipeline`).
//!
//! Systems level, wgpu's side: it knows no layer, no material and no pass of the frame.

use crate::pipeline::{
    Blend, Compare, Format, MASK_COUNT, MASK_KEPT, Rate, Stencil, Topology, VertexBuffer, Vertices, Winding,
};

/// `Blend::Alpha`: over what is drawn by the colors' alpha, the target's alpha kept growing
pub const ALPHA: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::SrcAlpha,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
};

/// `Blend::Add`: added over what is drawn, the target's alpha kept (a layer's lights at night)
pub const ADD: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
};

/// `Blend::Multiply`: multiplied into what is drawn, its alpha kept (the shadows and the night, a viewshed's tint)
pub const MULTIPLY: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Dst,
        dst_factor: wgpu::BlendFactor::Zero,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
};

/// How a pipeline's vertices make triangles, and the faces it leaves out
#[must_use]
pub fn primitive(vertices: &Vertices) -> wgpu::PrimitiveState {
    wgpu::PrimitiveState {
        topology: match vertices.topology {
            Topology::Triangles => wgpu::PrimitiveTopology::TriangleList,
            Topology::Strip => wgpu::PrimitiveTopology::TriangleStrip,
            Topology::Lines => wgpu::PrimitiveTopology::LineList,
            Topology::LineStrip => wgpu::PrimitiveTopology::LineStrip,
            Topology::Points => wgpu::PrimitiveTopology::PointList,
        },
        front_face: match vertices.front {
            Winding::Counterclockwise => wgpu::FrontFace::Ccw,
            Winding::Clockwise => wgpu::FrontFace::Cw,
        },
        cull_mode: vertices.cull.then_some(wgpu::Face::Back),
        ..Default::default()
    }
}

/// A pipeline's vertex buffer, its `attributes` those of `vertices` (`attributes`)
#[must_use]
pub fn buffer<'a>(vertices: &VertexBuffer, attributes: &'a [wgpu::VertexAttribute]) -> wgpu::VertexBufferLayout<'a> {
    wgpu::VertexBufferLayout {
        array_stride: u64::from(vertices.stride),
        step_mode: match vertices.rate {
            Rate::Vertex => wgpu::VertexStepMode::Vertex,
            Rate::Instance => wgpu::VertexStepMode::Instance,
        },
        attributes,
    }
}

/// A pipeline's vertex buffer (`pipeline::VertexBuffer`) as wgpu takes its attributes
#[must_use]
pub fn attributes(vertices: &VertexBuffer) -> Vec<wgpu::VertexAttribute> {
    vertices
        .attributes
        .iter()
        .map(|a| wgpu::VertexAttribute {
            format: match a.format {
                Format::Float32 => wgpu::VertexFormat::Float32,
                Format::Float32x2 => wgpu::VertexFormat::Float32x2,
                Format::Float32x3 => wgpu::VertexFormat::Float32x3,
                Format::Float32x4 => wgpu::VertexFormat::Float32x4,
                Format::Uint32 => wgpu::VertexFormat::Uint32,
                Format::Uint16x4 => wgpu::VertexFormat::Uint16x4,
                Format::Unorm16x4 => wgpu::VertexFormat::Unorm16x4,
                Format::Uint32x2 => wgpu::VertexFormat::Uint32x2,
                Format::Unorm16x2 => wgpu::VertexFormat::Unorm16x2,
                Format::Unorm8x4 => wgpu::VertexFormat::Unorm8x4,
                Format::Uint16x2 => wgpu::VertexFormat::Uint16x2,
                Format::Float16x2 => wgpu::VertexFormat::Float16x2,
            },
            offset: u64::from(a.offset),
            shader_location: a.location,
        })
        .collect()
}

/// A step's blending (`pipeline::Blend`)
#[must_use]
pub const fn blend(blend: Blend) -> Option<wgpu::BlendState> {
    match blend {
        Blend::Replace => None,
        Blend::Alpha => Some(ALPHA),
        Blend::Add => Some(ADD),
        Blend::Sum => Some(wgpu::BlendState { color: SUM, alpha: SUM }),
        Blend::Premultiplied => Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        Blend::Under => Some(wgpu::BlendState {
            color: UNDER,
            alpha: UNDER,
        }),
        Blend::Multiply => Some(MULTIPLY),
        // The alpha written, the colors kept
        Blend::Transparent => Some(wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::REPLACE,
        }),
        Blend::Max => Some(wgpu::BlendState { color: MAX, alpha: MAX }),
    }
}

/// The larger of the two, alpha too (`Blend::Max`); WebGPU wants both factors at one with it
const MAX: wgpu::BlendComponent = wgpu::BlendComponent {
    src_factor: wgpu::BlendFactor::One,
    dst_factor: wgpu::BlendFactor::One,
    operation: wgpu::BlendOperation::Max,
};

/// Under what is drawn (`Blend::Under`)
const UNDER: wgpu::BlendComponent = wgpu::BlendComponent {
    src_factor: wgpu::BlendFactor::OneMinusDstAlpha,
    dst_factor: wgpu::BlendFactor::One,
    operation: wgpu::BlendOperation::Add,
};

/// Added, alpha too (`Blend::Sum`)
const SUM: wgpu::BlendComponent = wgpu::BlendComponent {
    src_factor: wgpu::BlendFactor::One,
    dst_factor: wgpu::BlendFactor::One,
    operation: wgpu::BlendOperation::Add,
};

/// A step's depth test
#[must_use]
pub const fn compare(compare: Compare) -> wgpu::CompareFunction {
    match compare {
        Compare::Always => wgpu::CompareFunction::Always,
        Compare::Less => wgpu::CompareFunction::Less,
        Compare::LessEqual => wgpu::CompareFunction::LessEqual,
        Compare::Equal => wgpu::CompareFunction::Equal,
        Compare::Greater => wgpu::CompareFunction::Greater,
    }
}

/// A step's stencil (`pipeline::Stencil`)
#[must_use]
pub fn stencil(stencil: Stencil) -> wgpu::StencilState {
    let face = |compare, (fail_op, depth_fail_op, pass_op)| wgpu::StencilFaceState {
        compare,
        fail_op,
        depth_fail_op,
        pass_op,
    };
    let both = |front, back| wgpu::StencilState {
        front,
        back,
        read_mask: 0xff,
        write_mask: 0xff,
    };
    let keep = wgpu::StencilOperation::Keep;
    let zero = wgpu::StencilOperation::Zero;

    match stencil {
        Stencil::None => wgpu::StencilState::default(),
        // z-fail: the front faces behind the ground take one away, the back ones add one
        Stencil::Count => both(
            face(
                wgpu::CompareFunction::Always,
                (keep, wgpu::StencilOperation::DecrementWrap, keep),
            ),
            face(
                wgpu::CompareFunction::Always,
                (keep, wgpu::StencilOperation::IncrementWrap, keep),
            ),
        ),
        Stencil::Counted => {
            let counted = face(wgpu::CompareFunction::NotEqual, (zero, zero, zero));

            both(counted, counted)
        }
        Stencil::Once => {
            let once = face(
                wgpu::CompareFunction::NotEqual,
                (keep, keep, wgpu::StencilOperation::Replace),
            );

            both(once, once)
        }
        // Where the draw's reference is at least the finest level drawn there, which it then holds (or not: the
        // points over the tiles)
        Stencil::Level | Stencil::Leveled => {
            let level = face(
                wgpu::CompareFunction::GreaterEqual,
                (keep, keep, wgpu::StencilOperation::Replace),
            );

            wgpu::StencilState {
                write_mask: if stencil == Stencil::Level { 0xff } else { 0 },
                ..both(level, level)
            }
        }
        // The draw's reference written where it passes the depth test; drawn where the stencil holds it
        Stencil::Mark => {
            let mark = face(
                wgpu::CompareFunction::Always,
                (keep, keep, wgpu::StencilOperation::Replace),
            );

            both(mark, mark)
        }
        Stencil::Marked => {
            let marked = face(wgpu::CompareFunction::Equal, (keep, keep, keep));

            wgpu::StencilState {
                write_mask: 0,
                ..both(marked, marked)
            }
        }
        // A raster mask's bits: its rings inverting the low one, its box joining it into the high one, the cover
        // where the high one equals the draw's reference
        Stencil::MaskCount => {
            let count = face(
                wgpu::CompareFunction::Always,
                (keep, keep, wgpu::StencilOperation::Invert),
            );

            wgpu::StencilState {
                read_mask: u32::from(MASK_COUNT),
                write_mask: u32::from(MASK_COUNT),
                ..both(count, count)
            }
        }
        Stencil::MaskJoin => {
            let join = face(
                wgpu::CompareFunction::NotEqual,
                (keep, keep, wgpu::StencilOperation::Replace),
            );

            wgpu::StencilState {
                read_mask: u32::from(MASK_COUNT),
                write_mask: u32::from(MASK_COUNT | MASK_KEPT),
                ..both(join, join)
            }
        }
        Stencil::MaskCleared => {
            let cleared = face(wgpu::CompareFunction::Equal, (keep, keep, keep));

            wgpu::StencilState {
                read_mask: u32::from(MASK_KEPT),
                write_mask: 0,
                ..both(cleared, cleared)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_without_a_stencil_leaves_it_as_wgpu_does() {
        assert_eq!(stencil(Stencil::None), wgpu::StencilState::default());
    }
}
