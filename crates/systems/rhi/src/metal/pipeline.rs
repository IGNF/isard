//! A pipeline on Metal, made from its description alone (`pipeline::Vertices`, `pipeline::Step`) and its module's
//! translation (`metal::shaders`): its vertex descriptor, its colors' blending, its depth and stencil state, as the
//! wgpu backend makes the same description (`wgpu::pipeline`).
//!
//! Systems level, Metal's side: it knows no layer, no material and no pass of the frame.

use super::device::Device;
use super::shaders::{Translated, vertex_buffer};
use crate::pipeline::{
    Blend, Compare, Format, MASK_COUNT, MASK_KEPT, Rate, Stencil, Step, Topology, Vertices, Winding,
};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBlendFactor, MTLBlendOperation, MTLColorWriteMask, MTLCompareFunction, MTLCullMode, MTLDepthStencilDescriptor,
    MTLDepthStencilState, MTLDevice, MTLLibrary, MTLPixelFormat, MTLPrimitiveType, MTLRenderPipelineDescriptor,
    MTLRenderPipelineState, MTLStencilDescriptor, MTLStencilOperation, MTLVertexDescriptor, MTLVertexFormat,
    MTLVertexStepFunction, MTLWinding,
};

/// The frame's depth, and its stencil (a shadow volume's count, a translucent line's pixels drawn once)
pub const DEPTH: MTLPixelFormat = MTLPixelFormat::Depth32Float_Stencil8;

/// A step's pipeline, its depth and stencil state, what it draws (`Topology`) and its stencil (`Stencil`)
pub struct Pipeline {
    /// Its state: its functions, its vertices, its attachments and their blending
    pub state: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    /// Its depth test and write, its stencil's
    pub depth: Retained<ProtocolObject<dyn MTLDepthStencilState>>,
    /// What its vertices draw
    pub primitive: MTLPrimitiveType,
    /// What it does with the stencil: whether its draws give a reference
    pub stencil: Stencil,
    /// The faces turned to the camera, and those left out (the encoder's state, set with the pipeline)
    pub winding: MTLWinding,
    /// The faces left out
    pub cull: MTLCullMode,
}

/// A step's pipeline on `device`: its entry points in `library` (the module `translated`), its vertices' buffers from
/// the first vertex buffer on, its colors (`samples` a pixel, the formats of its attachments) and its depth, if any
///
/// # Errors
///
/// An entry point the module does not have, or a state Metal refuses
pub fn pipeline(
    device: &Device,
    library: &ProtocolObject<dyn MTLLibrary>,
    translated: &Translated,
    (vertices, (samples, colors), depth_attachment): (Vertices, (usize, &[MTLPixelFormat]), bool),
    step: &Step,
) -> Result<Pipeline, String> {
    let function = |name: &str| {
        translated
            .entry_point(name)
            .and_then(|msl| library.newFunctionWithName(&NSString::from_str(msl)))
            .ok_or_else(|| format!("no entry point {name}"))
    };
    let descriptor = MTLRenderPipelineDescriptor::new();
    let layout = vertex_descriptor(vertices);

    let (vertex, fragment) = (function(step.vertex)?, function(step.fragment)?);

    descriptor.setVertexFunction(Some(&*vertex));
    descriptor.setFragmentFunction(Some(&*fragment));
    descriptor.setVertexDescriptor(Some(&layout));

    for (index, &format) in colors.iter().enumerate() {
        // SAFETY: an attachment within the eight every pipeline has (a layer's targets off the frame: two at most)
        let color = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(index) };

        color.setPixelFormat(format);
        color.setWriteMask(if step.colors {
            MTLColorWriteMask::All
        } else {
            MTLColorWriteMask::None
        });
        match factors(step.blend) {
            None => color.setBlendingEnabled(false),
            Some([source, destination, source_alpha, destination_alpha]) => {
                color.setBlendingEnabled(true);
                // Added, but the larger of the two kept for `Blend::Max`
                let operation = if matches!(step.blend, Blend::Max) {
                    MTLBlendOperation::Max
                } else {
                    MTLBlendOperation::Add
                };

                color.setRgbBlendOperation(operation);
                color.setAlphaBlendOperation(operation);
                color.setSourceRGBBlendFactor(source);
                color.setDestinationRGBBlendFactor(destination);
                color.setSourceAlphaBlendFactor(source_alpha);
                color.setDestinationAlphaBlendFactor(destination_alpha);
            }
        }
    }
    // An effect's passes have no depth
    if depth_attachment {
        descriptor.setDepthAttachmentPixelFormat(DEPTH);
        descriptor.setStencilAttachmentPixelFormat(DEPTH);
    }
    descriptor.setRasterSampleCount(samples);

    let metal = device.metal();
    let state = metal
        .newRenderPipelineStateWithDescriptor_error(&descriptor)
        .map_err(|e| e.localizedDescription().to_string())?;
    let depth = MTLDepthStencilDescriptor::new();

    depth.setDepthCompareFunction(match step.compare {
        Compare::Always => MTLCompareFunction::Always,
        Compare::Less => MTLCompareFunction::Less,
        Compare::LessEqual => MTLCompareFunction::LessEqual,
        Compare::Equal => MTLCompareFunction::Equal,
        Compare::Greater => MTLCompareFunction::Greater,
    });
    depth.setDepthWriteEnabled(step.depth_write);

    let [front, back] = stencil_state(step.stencil);

    depth.setFrontFaceStencil(front.as_deref());
    depth.setBackFaceStencil(back.as_deref());

    let depth = metal
        .newDepthStencilStateWithDescriptor(&depth)
        .ok_or("a depth state")?;

    Ok(Pipeline {
        state,
        depth,
        primitive: match vertices.topology {
            Topology::Triangles => MTLPrimitiveType::Triangle,
            Topology::Strip => MTLPrimitiveType::TriangleStrip,
            Topology::Lines => MTLPrimitiveType::Line,
            Topology::LineStrip => MTLPrimitiveType::LineStrip,
            Topology::Points => MTLPrimitiveType::Point,
        },
        stencil: step.stencil,
        winding: match vertices.front {
            Winding::Counterclockwise => MTLWinding::CounterClockwise,
            Winding::Clockwise => MTLWinding::Clockwise,
        },
        cull: if vertices.cull {
            MTLCullMode::Back
        } else {
            MTLCullMode::None
        },
    })
}

/// A pipeline's vertices as Metal reads them: each buffer at its slot (`vertex_buffer`), its stride and step, its
/// attributes at their locations
fn vertex_descriptor(vertices: Vertices) -> Retained<MTLVertexDescriptor> {
    let layout = MTLVertexDescriptor::new();

    for (k, vertex_layout) in (0u8..).zip(vertices.buffers) {
        let buffer = vertex_buffer(k) as usize;

        for attribute in vertex_layout.attributes {
            // SAFETY: an attribute's location under Metal's 31, a buffer index under its 31
            unsafe {
                let at = layout
                    .attributes()
                    .objectAtIndexedSubscript(attribute.location as usize);

                at.setFormat(match attribute.format {
                    Format::Float32 => MTLVertexFormat::Float,
                    Format::Float32x2 => MTLVertexFormat::Float2,
                    Format::Float32x3 => MTLVertexFormat::Float3,
                    Format::Float32x4 => MTLVertexFormat::Float4,
                    Format::Uint32 => MTLVertexFormat::UInt,
                    Format::Uint16x4 => MTLVertexFormat::UShort4,
                    Format::Unorm16x4 => MTLVertexFormat::UShort4Normalized,
                    Format::Uint32x2 => MTLVertexFormat::UInt2,
                    Format::Unorm16x2 => MTLVertexFormat::UShort2Normalized,
                    Format::Unorm8x4 => MTLVertexFormat::UChar4Normalized,
                    Format::Uint16x2 => MTLVertexFormat::UShort2,
                    Format::Float16x2 => MTLVertexFormat::Half2,
                });
                at.setOffset(attribute.offset as usize);
                at.setBufferIndex(buffer);
            }
        }
        // SAFETY: a buffer index under Metal's 31, the vertex's stride
        unsafe {
            let at = layout.layouts().objectAtIndexedSubscript(buffer);

            at.setStride(vertex_layout.stride as usize);
            at.setStepFunction(match vertex_layout.rate {
                Rate::Instance => MTLVertexStepFunction::PerInstance,
                Rate::Vertex => MTLVertexStepFunction::PerVertex,
            });
        }
    }

    layout
}

/// A step's blending (`pipeline::Blend`) as Metal's factors: the source's and the destination's
/// colors, then their alphas; None, not blended
const fn factors(blend: Blend) -> Option<[MTLBlendFactor; 4]> {
    let (one, over, zero) = (
        MTLBlendFactor::One,
        MTLBlendFactor::OneMinusSourceAlpha,
        MTLBlendFactor::Zero,
    );

    match blend {
        Blend::Replace => None,
        Blend::Alpha => Some([MTLBlendFactor::SourceAlpha, over, one, over]),
        Blend::Add => Some([one, one, zero, one]),
        // Both whole: added (`Sum`), or the larger kept (`Max`, by its operation)
        Blend::Sum | Blend::Max => Some([one, one, one, one]),
        Blend::Premultiplied => Some([one, over, one, over]),
        Blend::Under => Some([
            MTLBlendFactor::OneMinusDestinationAlpha,
            one,
            MTLBlendFactor::OneMinusDestinationAlpha,
            one,
        ]),
        Blend::Multiply => Some([MTLBlendFactor::DestinationColor, zero, zero, one]),
        Blend::Transparent => Some([zero, one, one, zero]),
    }
}

/// A stencil's state (`pipeline::Stencil`), as the wgpu backend sets it (`wgpu::pipeline`)
fn stencil_state(stencil: Stencil) -> [Option<Retained<MTLStencilDescriptor>>; 2] {
    let face = |compare, (fail, depth_fail, pass)| {
        let face = MTLStencilDescriptor::new();

        face.setStencilCompareFunction(compare);
        face.setStencilFailureOperation(fail);
        face.setDepthFailureOperation(depth_fail);
        face.setDepthStencilPassOperation(pass);
        face.setReadMask(0xff);
        face.setWriteMask(0xff);
        Some(face)
    };
    let keep = MTLStencilOperation::Keep;
    let zero = MTLStencilOperation::Zero;

    match stencil {
        Stencil::None => [None, None],
        // z-fail: the front faces behind the ground take one away, the back ones add one
        Stencil::Count => [
            face(
                MTLCompareFunction::Always,
                (keep, MTLStencilOperation::DecrementWrap, keep),
            ),
            face(
                MTLCompareFunction::Always,
                (keep, MTLStencilOperation::IncrementWrap, keep),
            ),
        ],
        Stencil::Counted => [0, 1].map(|_| face(MTLCompareFunction::NotEqual, (zero, zero, zero))),
        Stencil::Once => [0, 1].map(|_| face(MTLCompareFunction::NotEqual, (keep, keep, MTLStencilOperation::Replace))),
        // Where the draw's reference is at least the finest level drawn there, which it then holds (Metal compares
        // the reference with the stencil's value as wgpu does: reference >= value)
        Stencil::Level => [0, 1].map(|_| {
            face(
                MTLCompareFunction::GreaterEqual,
                (keep, keep, MTLStencilOperation::Replace),
            )
        }),
        Stencil::Leveled => [0, 1].map(|_| {
            let face = face(MTLCompareFunction::GreaterEqual, (keep, keep, keep))?;

            face.setWriteMask(0);
            Some(face)
        }),
        // The draw's reference written where it passes the depth test; drawn where the stencil holds it
        Stencil::Mark => [0, 1].map(|_| face(MTLCompareFunction::Always, (keep, keep, MTLStencilOperation::Replace))),
        Stencil::Marked => [0, 1].map(|_| {
            let face = face(MTLCompareFunction::Equal, (keep, keep, keep))?;

            face.setWriteMask(0);
            Some(face)
        }),
        // A raster mask's bits: its rings inverting the low one, its box joining it into the high one, the cover
        // where the high one equals the draw's reference
        Stencil::MaskCount => [0, 1].map(|_| {
            let face = face(MTLCompareFunction::Always, (keep, keep, MTLStencilOperation::Invert))?;

            face.setReadMask(u32::from(MASK_COUNT));
            face.setWriteMask(u32::from(MASK_COUNT));
            Some(face)
        }),
        Stencil::MaskJoin => [0, 1].map(|_| {
            let face = face(MTLCompareFunction::NotEqual, (keep, keep, MTLStencilOperation::Replace))?;

            face.setReadMask(u32::from(MASK_COUNT));
            face.setWriteMask(u32::from(MASK_COUNT | MASK_KEPT));
            Some(face)
        }),
        Stencil::MaskCleared => [0, 1].map(|_| {
            let face = face(MTLCompareFunction::Equal, (keep, keep, keep))?;

            face.setReadMask(u32::from(MASK_KEPT));
            face.setWriteMask(0);
            Some(face)
        }),
    }
}
