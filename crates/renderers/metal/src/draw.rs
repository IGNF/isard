//! The draw lists on Metal: a scene's lists (`isard_core::draw::DrawList`) encoded into a frame's pass, each material
//! with the pipelines its description makes (`draw::material`: its vertices, its steps), each draw with its mesh and
//! its groups (`draw::Bindings`) bound at the slots its module's translation gave (`shaders`). The same lists, the same
//! WGSL and the same descriptions as `isard-wgpu`'s `render::draw`: nothing of wgpu.
//!
//! So far the frame's colors (`Pass::Color`) into a texture read back (`Renderer::draw`): what the native scenes are
//! compared by.

use crate::device::Device;
use crate::memory::{Memory, MetalTexture, Objects};
use crate::shaders::{Slot, TextureKind, Translated, translate, vertex_buffer};
use isard_core::analysis::clip::cuts;
use isard_core::draw::compute::{DispatchList, Dispatched, Kernel, WORKGROUP};
use isard_core::draw::effect::{self, EffectDraw};
use isard_core::draw::gpu::{Buffer, Gpu, Image, Object, TargetFormat};
use isard_core::draw::graph::{Drawn, Listed as FrameList, Part};
use isard_core::draw::material::{self, Blend, Compare, MASK_COUNT, MASK_KEPT, Stencil, Step};
use isard_core::draw::shaders::Shader;
use isard_core::draw::view::{Clip, NO_CLIP, ViewUniforms};
use isard_core::draw::{Bindings, Draw, DrawList, Group, Material, Mesh, Pass, Resources};
use isard_core::pick::Block;
use isard_core::view::camera::View;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBlendFactor, MTLBlendOperation, MTLBlitCommandEncoder, MTLBuffer, MTLClearColor, MTLColorWriteMask,
    MTLCommandBuffer, MTLCommandBufferStatus, MTLCommandEncoder, MTLCommandQueue, MTLCompareFunction,
    MTLComputeCommandEncoder, MTLComputePipelineState, MTLCullMode, MTLDepthStencilDescriptor, MTLDepthStencilState,
    MTLDevice, MTLDrawable, MTLIndexType, MTLLibrary, MTLLoadAction, MTLOrigin, MTLPixelFormat, MTLPrimitiveType,
    MTLRenderCommandEncoder, MTLRenderPassDescriptor, MTLRenderPipelineDescriptor, MTLRenderPipelineState,
    MTLResourceOptions, MTLSamplerDescriptor, MTLSamplerMinMagFilter, MTLSamplerMipFilter, MTLSamplerState,
    MTLScissorRect, MTLSize, MTLStencilDescriptor, MTLStencilOperation, MTLStorageMode, MTLStoreAction, MTLTexture,
    MTLTextureDescriptor, MTLTextureType, MTLTextureUsage, MTLVertexDescriptor, MTLVertexFormat, MTLVertexStepFunction,
    MTLWinding,
};
use std::cell::RefCell;

/// The frame's color, as `isard-wgpu` draws a headless frame
const COLOR: MTLPixelFormat = MTLPixelFormat::RGBA8Unorm;
/// The frame's depth, and its stencil (a shadow volume's count, a translucent line's pixels drawn once)
const DEPTH: MTLPixelFormat = MTLPixelFormat::Depth32Float_Stencil8;
/// Samples a pixel of the frame (`isard-wgpu`'s antialiased frame)
const SAMPLES: usize = 4;

/// The frame's copy into a window's drawable (`Renderer::present`): the copy translated, its pipeline, the view's and the
/// effect's uniforms it binds
type Presenting = (Translated, Pipeline, (Buffer, Buffer));

/// A step's pipeline, its depth and stencil state, what it draws (`Topology`) and its stencil (`Stencil`)
struct Pipeline {
    state: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    depth: Retained<ProtocolObject<dyn MTLDepthStencilState>>,
    primitive: MTLPrimitiveType,
    stencil: Stencil,
    /// The faces turned to the camera, and those left out (the encoder's state, set with the pipeline)
    winding: MTLWinding,
    cull: MTLCullMode,
}

/// The frame's pass as it is encoded: its commands, its attachments, the encoder drawing into them; whether the
/// stencil holds references (`Stencil::Once`), and the last given
struct Frame {
    commands: Retained<ProtocolObject<dyn MTLCommandBuffer>>,
    pass: Retained<MTLRenderPassDescriptor>,
    encoder: Retained<ProtocolObject<dyn MTLRenderCommandEncoder>>,
    marked: bool,
    reference: u32,
    /// Samples a pixel of its attachments: the pipelines drawing into them are of as many
    samples: usize,
    /// Its view's clipping volume cuts something: the pipelines of the materials reading it cut
    clipped: bool,
}

impl Frame {
    /// The encoder, begun on `pass` as it is set
    fn begin(
        commands: &ProtocolObject<dyn MTLCommandBuffer>,
        pass: &MTLRenderPassDescriptor,
    ) -> Result<Retained<ProtocolObject<dyn MTLRenderCommandEncoder>>, String> {
        let encoder = commands
            .renderCommandEncoderWithDescriptor(pass)
            .ok_or("a render encoder")?;

        // wgpu's: the counter-clockwise faces in front, none culled
        encoder.setFrontFacingWinding(MTLWinding::CounterClockwise);
        encoder.setCullMode(MTLCullMode::None);

        Ok(encoder)
    }

    /// The stencil prepared for a run of `stencil`'s step: cleared before a count once references marked it (Metal
    /// clears an attachment as a pass begins only: the pass ends, another begins on the colors and depth drawn), a
    /// reference of its own for `Stencil::Once`
    fn stencil(&mut self, stencil: Stencil) -> Result<(), String> {
        match stencil {
            Stencil::Count if self.marked => self.clear_stencil()?,
            Stencil::Once => {
                // A reference never given since the stencil was cleared (255 runs: cleared again)
                if self.reference == 255 {
                    self.marked = true;
                    self.stencil(Stencil::Count)?;
                }
                self.reference += 1;
                self.marked = true;
                self.encoder.setStencilReferenceValue(self.reference);
            }
            Stencil::None | Stencil::Count | Stencil::Counted => self.encoder.setStencilReferenceValue(0),
            // Each draw's reference (`Draw::reference`), the stencil the layer's own (`own_stencil`) or its pass's
            Stencil::Level
            | Stencil::Leveled
            | Stencil::Mark
            | Stencil::Marked
            | Stencil::MaskCount
            | Stencil::MaskJoin
            | Stencil::MaskCleared => {}
        }

        Ok(())
    }

    /// The stencil cleared: the pass ends, another begins on the colors and depth drawn, its stencil cleared
    fn clear_stencil(&mut self) -> Result<(), String> {
        self.encoder.endEncoding();

        // SAFETY: attachment 0, which the pass has
        let color = unsafe { self.pass.colorAttachments().objectAtIndexedSubscript(0) };

        color.setLoadAction(MTLLoadAction::Load);
        self.pass.depthAttachment().setLoadAction(MTLLoadAction::Load);
        self.pass.stencilAttachment().setLoadAction(MTLLoadAction::Clear);
        self.encoder = Self::begin(&self.commands, &self.pass)?;
        self.marked = false;
        self.reference = 0;

        Ok(())
    }

    /// A clear stencil for a layer leaving its own values in it (`Stencil::Level`: the finest level of 3D Tiles drawn
    /// at each pixel), as wgpu's `FramePass::own_stencil`: the next layer asking for the stencil gets it cleared
    fn own_stencil(&mut self) -> Result<(), String> {
        if self.marked {
            self.clear_stencil()?;
        }
        self.marked = true;
        // The next `Stencil::Once` clears it again
        self.reference = 255;

        Ok(())
    }
}

/// Whether `list` draws colors in `pass` (in a picking pass: a layer's features, not the relief's depth alone)
fn draws_colors(list: &DrawList, pass: Pass) -> bool {
    list.runs()
        .any(|(material, _)| material.steps(pass).iter().any(|step| step.colors))
}

/// A material's vertices as Metal reads them: each buffer at its slot (`vertex_buffer`), its stride and step, its
/// attributes at their locations
fn vertex_descriptor(vertices: material::Vertices) -> Retained<MTLVertexDescriptor> {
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
                    material::Format::Float32 => MTLVertexFormat::Float,
                    material::Format::Float32x2 => MTLVertexFormat::Float2,
                    material::Format::Float32x3 => MTLVertexFormat::Float3,
                    material::Format::Float32x4 => MTLVertexFormat::Float4,
                    material::Format::Uint32 => MTLVertexFormat::UInt,
                    material::Format::Uint16x4 => MTLVertexFormat::UShort4,
                    material::Format::Unorm16x4 => MTLVertexFormat::UShort4Normalized,
                    material::Format::Uint32x2 => MTLVertexFormat::UInt2,
                    material::Format::Unorm16x2 => MTLVertexFormat::UShort2Normalized,
                    material::Format::Unorm8x4 => MTLVertexFormat::UChar4Normalized,
                    material::Format::Uint16x2 => MTLVertexFormat::UShort2,
                    material::Format::Float16x2 => MTLVertexFormat::Half2,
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
                material::Rate::Instance => MTLVertexStepFunction::PerInstance,
                material::Rate::Vertex => MTLVertexStepFunction::PerVertex,
            });
        }
    }

    layout
}

/// The groups a draw's bindings bind after the view's, in turn
fn groups_of<'a>(bindings: &Bindings<'a>) -> Vec<Group<'a>> {
    match *bindings {
        Bindings::Blocks {
            overlay,
            features,
            batch,
        } => vec![overlay, features, batch],
        Bindings::Tiles {
            overlay,
            features,
            sublayer,
        } => vec![overlay, features, sublayer],
        Bindings::Fills { fills, features } => vec![fills, features],
        Bindings::Network { overlay, network } => vec![overlay, network],
        Bindings::Flow { overlay, flow } => vec![overlay, flow],
        Bindings::Symbols {
            overlay,
            symbols,
            scene,
        } => vec![overlay, symbols, scene],
        Bindings::Models {
            overlay,
            primitive,
            image,
        } => vec![overlay, primitive, image],
        Bindings::Tiles3d { layer, tile, image } => vec![layer, tile, image],
        Bindings::Splats { layer, tile, data } => vec![layer, tile, data],
        Bindings::SplatsAlone { layer, depth } => vec![layer, Group::tables(&[]), depth],
        // One group: the splats laid, a heat map's, a custom material's (the engine's uniforms and the layer's own,
        // `isard_core::draw::custom`)
        Bindings::SplatsCompose { laid: group }
        | Bindings::Heat { heat: group }
        | Bindings::DepthCopy { copy: group }
        | Bindings::Custom { group, .. } => {
            vec![group]
        }
        Bindings::VectorPixels {
            overlay,
            features,
            pixels,
        } => vec![overlay, features, pixels],
        Bindings::Points { points } | Bindings::VectorGround { points } => vec![points],
        Bindings::Edl { edl } => vec![edl],
        Bindings::Volumes {
            overlay,
            features,
            heights,
        } => vec![overlay, features, heights],
        Bindings::Lines {
            overlay,
            features,
            lines,
        } => vec![overlay, features, lines],
        Bindings::Circles {
            overlay,
            features,
            circles,
        } => vec![overlay, features, circles],
        Bindings::Ground { ground } => vec![ground],
        Bindings::Own { group } | Bindings::Shade { shade: group } => vec![group],
        Bindings::None => Vec::new(),
    }
}

/// A list and what its handles name, as a pass draws them
type Listed<'a> = (&'a DrawList, &'a dyn Resources);

/// Samples a pixel of a pass's attachments: its target's one, the frame's `SAMPLES`
const fn samples(drawn: &Drawn<'_>) -> usize {
    if drawn.target.is_some() { 1 } else { SAMPLES }
}

/// The frame's pass: its samples resolved into `resolved`, cleared to `clear` (RGBA 0 to 1), its depth to 1 and
/// kept (a stencil cleared mid-frame begins another pass on them, `Frame::stencil`), its stencil cleared
fn frame_pass(
    (color, resolved, depth): (&MetalTexture, &MetalTexture, &MetalTexture),
    clear: [f64; 4],
) -> Retained<MTLRenderPassDescriptor> {
    let pass = MTLRenderPassDescriptor::new();
    // SAFETY: attachment 0, which every render pass has
    let attachment = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };

    attachment.setTexture(Some(color));
    attachment.setResolveTexture(Some(resolved));
    attachment.setLoadAction(MTLLoadAction::Clear);
    // Kept: a stencil cleared mid-frame begins another pass on them (`Frame::stencil`)
    attachment.setStoreAction(MTLStoreAction::StoreAndMultisampleResolve);
    attachment.setClearColor(MTLClearColor {
        red: clear[0],
        green: clear[1],
        blue: clear[2],
        alpha: clear[3],
    });

    let depth_attachment = pass.depthAttachment();

    depth_attachment.setTexture(Some(depth));
    depth_attachment.setLoadAction(MTLLoadAction::Clear);
    depth_attachment.setClearDepth(1.0);
    depth_attachment.setStoreAction(MTLStoreAction::Store);

    let stencil_attachment = pass.stencilAttachment();

    stencil_attachment.setTexture(Some(depth));
    stencil_attachment.setLoadAction(MTLLoadAction::Clear);
    stencil_attachment.setClearStencil(0);
    stencil_attachment.setStoreAction(MTLStoreAction::DontCare);

    pass
}

/// The frame's `resolved` colors of `size` copied out once `commands` are done: RGBA8, row after row
fn read_back(
    metal: &ProtocolObject<dyn MTLDevice>,
    commands: &ProtocolObject<dyn MTLCommandBuffer>,
    (resolved, (width, height)): (&ProtocolObject<dyn MTLTexture>, (u32, u32)),
) -> Result<Vec<u8>, String> {
    let row = width as usize * 4;
    let bytes = row * height as usize;
    let read = metal
        .newBufferWithLength_options(bytes, MTLResourceOptions::StorageModeShared)
        .ok_or("a buffer to read the frame into")?;
    let blit = commands.blitCommandEncoder().ok_or("a blit encoder")?;

    // SAFETY: the resolved frame, `width` × `height`, into a buffer as large
    unsafe {
        blit.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage(
            resolved,
            0,
            0,
            MTLOrigin { x: 0, y: 0, z: 0 },
            MTLSize {
                width: width as usize,
                height: height as usize,
                depth: 1,
            },
            &read,
            0,
            row,
            bytes,
        );
    }
    blit.endEncoding();
    commands.commit();
    commands.waitUntilCompleted();

    // SAFETY: the buffer holds `bytes` bytes, shared with the CPU, the GPU done with it
    Ok(unsafe { std::slice::from_raw_parts(read.contents().cast::<u8>().as_ptr(), bytes) }.to_vec())
}

/// Binds a span's vertex buffers: its mesh's vertices whole over indices, else its instances from the span's `first`
/// (`stride` a step of the first buffer; none for a triangle over the screen), and of instances alone a second
/// buffer's from it too (a line's pieces in space, their heights)
fn bind_span(
    encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
    objects: &Objects,
    (material, mesh): (Material, &Mesh<'_>),
    (first, stride): (u32, usize),
) {
    let offset = if mesh.indices.is_some() {
        0
    } else {
        first as usize * stride
    };

    if let Some(vertices) = mesh.vertices {
        // SAFETY: the mesh's vertices at the slot the pipeline reads them from, the offset within them (the list's
        // spans are the mesh's own)
        unsafe {
            encoder.setVertexBuffer_offset_atIndex(Some(objects.buffer(vertices)), offset, vertex_buffer(0) as usize);
        }
    }
    // The last buffer whole (a model's features or skin, a 3D tile's features)
    if let Some(more) = mesh.more {
        let slot = material.vertices().buffers.len().saturating_sub(1) as u8;

        // SAFETY: the material's last buffer at its slot, whole
        unsafe {
            encoder.setVertexBuffer_offset_atIndex(Some(objects.buffer(more)), 0, vertex_buffer(slot) as usize);
        }
    }
    if let (None, Some(second)) = (mesh.indices, mesh.instances) {
        let second_stride = material.vertices().buffers.get(1).map_or(0, |b| b.stride as usize);

        // SAFETY: the second buffer at its slot, the span's offset within it (as many as the first's)
        unsafe {
            encoder.setVertexBuffer_offset_atIndex(
                Some(objects.buffer(second)),
                first as usize * second_stride,
                vertex_buffer(1) as usize,
            );
        }
    }
}

/// The instances of `draw`: a second buffer's bound from the draw's first at its slot (as wgpu's backend: the WebGL2
/// fallback has no first instance), drawn from 0; else the draw's own (first, count)
fn instances(
    encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
    objects: &Objects,
    (material, draw, mesh): (Material, &Draw, &Mesh<'_>),
) -> (u32, u32) {
    // Over indices only: of instances alone, the second buffer is bound per span (`encode`)
    match mesh.instances.filter(|_| mesh.indices.is_some()) {
        Some(instances) => {
            let stride = material.vertices().buffers[1].stride as usize;

            // SAFETY: the instances at the slot the pipeline reads its second buffer from, the offset within them (the
            // draw's own)
            unsafe {
                encoder.setVertexBuffer_offset_atIndex(
                    Some(objects.buffer(instances)),
                    draw.instances.0 as usize * stride,
                    vertex_buffer(1) as usize,
                );
            }
            (0, draw.instances.1 - draw.instances.0)
        }
        None => (draw.instances.0, draw.instances.1 - draw.instances.0),
    }
}

/// The pass of a node drawing into `target`: its layer, what it does with its depth (`offscreen`)
fn node_pass(
    objects: &Objects,
    target: &isard_core::draw::graph::Target,
) -> Result<Retained<MTLRenderPassDescriptor>, String> {
    let texture = |image: &Image| {
        objects
            .texture(image.object())
            .ok_or_else(|| "a node's target gone".to_owned())
    };
    let colors = target
        .colors
        .iter()
        .map(|&image| texture(image))
        .collect::<Result<Vec<_>, _>>()?;
    let depth = target.depth.map(texture).transpose()?;

    Ok(offscreen(
        (&colors, target.layer, target.load_colors),
        depth.map(|depth| (depth, target.depth_ops)),
    ))
}

/// A pass into a target (`Node::target`): its colors cleared transparent and its depth (if any) to 1, kept for a later
/// pass to read (its depth not when `depth_kept` is false: a layer's off the frame, tested in the pass alone, what is
/// read after packed in its colors), its stencil cleared
fn offscreen(
    (colors, layer, load): (&[&ProtocolObject<dyn MTLTexture>], u32, bool),
    depth: Option<(&ProtocolObject<dyn MTLTexture>, isard_core::draw::graph::DepthOps)>,
) -> Retained<MTLRenderPassDescriptor> {
    let pass = MTLRenderPassDescriptor::new();

    for (index, color) in colors.iter().enumerate() {
        // SAFETY: an attachment within the eight every render pass has (`draw::OFFSCREEN`: two at most)
        let attachment = unsafe { pass.colorAttachments().objectAtIndexedSubscript(index) };

        attachment.setTexture(Some(color));
        // Its layer, an array's (`Gpu::target_layers`)
        attachment.setSlice(layer as usize);
        // Kept from before (a raster mask's pool), else cleared
        attachment.setLoadAction(if load {
            MTLLoadAction::Load
        } else {
            MTLLoadAction::Clear
        });
        attachment.setStoreAction(MTLStoreAction::Store);
        attachment.setClearColor(MTLClearColor {
            red: 0.0,
            green: 0.0,
            blue: 0.0,
            alpha: 0.0,
        });
    }

    if let Some((depth, ops)) = depth {
        let depth_attachment = pass.depthAttachment();

        depth_attachment.setTexture(Some(depth));
        depth_attachment.setLoadAction(if ops.load {
            MTLLoadAction::Load
        } else {
            MTLLoadAction::Clear
        });
        depth_attachment.setClearDepth(1.0);
        depth_attachment.setStoreAction(if ops.keep {
            MTLStoreAction::Store
        } else {
            MTLStoreAction::DontCare
        });

        let stencil_attachment = pass.stencilAttachment();

        stencil_attachment.setTexture(Some(depth));
        stencil_attachment.setLoadAction(MTLLoadAction::Clear);
        stencil_attachment.setClearStencil(0);
        stencil_attachment.setStoreAction(MTLStoreAction::DontCare);
    }

    pass
}

/// A step's blending (`isard_core::draw::material::Blend`) as Metal's factors: the source's and the destination's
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
        Blend::Sum => Some([one, one, one, one]),
        Blend::Premultiplied => Some([one, over, one, over]),
        Blend::Multiply => Some([MTLBlendFactor::DestinationColor, zero, zero, one]),
        Blend::Transparent => Some([zero, one, one, zero]),
    }
}

/// A stencil's state (`isard_core::draw::material::Stencil`), as wgpu's backend sets it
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

/// A material's module and its steps in a pass, into attachments of `samples` a pixel
struct Steps {
    material: Material,
    pass: Pass,
    samples: usize,
    /// Cut by the clipping volume (`Material::clipped`, its `CLIPPED` override 1)
    clipped: bool,
    translated: Translated,
    pipelines: Vec<Pipeline>,
}

/// The empty textures bound where a scene leaves a slot empty, by kind
struct Empties {
    float: MetalTexture,
    uint: MetalTexture,
    float_array: MetalTexture,
}

/// The textures of a frame of a size, kept from one to the next: its samples, its resolved colors and its depth, then
/// the resolved colors kept by the memory and the effects' two images (as their groups bind them)
struct FrameTextures {
    size: (u32, u32),
    color: MetalTexture,
    resolved: MetalTexture,
    depth: MetalTexture,
    frame: Image,
    effects: [Image; 2],
}

/// A command buffer of the renderer's
type Commands = Retained<ProtocolObject<dyn MTLCommandBuffer>>;

/// The frames presented timed: on or off, their count, the last one's commands on their way, the last time measured
#[derive(Default)]
struct Timing {
    on: std::cell::Cell<bool>,
    frames: std::cell::Cell<u64>,
    pending: RefCell<Option<(u64, Commands)>>,
    last: std::cell::Cell<Option<(u64, f64)>>,
}

impl Timing {
    /// A frame's `commands` committed: kept, when timed, until the GPU is done with them (the one before measured
    /// first, if done)
    fn presented(&self, commands: &Commands) {
        if !self.on.get() {
            return;
        }
        self.measured();
        self.frames.set(self.frames.get() + 1);
        self.pending.replace(Some((self.frames.get(), commands.clone())));
    }

    /// The last frame measured: its commands' start and end on the GPU once they are done
    fn measured(&self) -> Option<(u64, f64)> {
        let done = self
            .pending
            .borrow()
            .as_ref()
            .filter(|(_, commands)| commands.status() == MTLCommandBufferStatus::Completed)
            .map(|(frame, commands)| (*frame, (commands.GPUEndTime() - commands.GPUStartTime()) * 1000.0));

        if let Some(time) = done {
            self.pending.replace(None);
            self.last.set(Some(time));
        }

        self.last.get()
    }
}

/// A frame encoded, not committed: its command buffer, its resolved colors, the last effect's image (none without one)
type Encoded = (
    Retained<ProtocolObject<dyn MTLCommandBuffer>>,
    MetalTexture,
    Option<Object>,
);

/// What a frame drew, and its time (`Renderer::time_nodes`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameTime {
    /// To encode it (ms)
    pub cpu: f64,
    /// Until the GPU is done with it, encoding included (ms)
    pub whole: f64,
    /// Its render passes (its targets', the frame's, the effects')
    pub passes: u32,
    /// Its draw calls
    pub draws: u32,
}

/// A compiled module of Metal shaders
type Library = Retained<ProtocolObject<dyn MTLLibrary>>;
/// A compute kernel's pipeline
type KernelPipeline = Retained<ProtocolObject<dyn MTLComputePipelineState>>;

/// The renderer: a device, its queue and memory, the pipelines made so far
pub struct Renderer {
    device: Device,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    memory: Memory,
    /// The views' uniforms (group 0 of the modules reading it), one a node of a frame
    views: RefCell<Vec<Buffer>>,
    /// A view's uniforms a layer picked, its ordinal in them (`pick`)
    pick_views: RefCell<Vec<Buffer>>,
    /// The views' uniforms of the copies of the world the frame reaches besides its view (`Part::copies`), its
    /// repeating lists drawn again from each
    copy_views: RefCell<Vec<Buffer>>,
    /// The page's effects' modules and pipelines, by their WGSL
    effects: RefCell<Vec<(String, Translated, Pipeline)>>,
    /// The frame copied into a window's drawable (`present`): the copy as an effect, its pipeline into BGRA8 (a
    /// `CAMetalLayer`'s format), its uniforms (a view's and an effect's, unread by the copy)
    presenting: RefCell<Option<Presenting>>,
    /// The last frame's textures, kept while the frames are of their size
    frame: RefCell<Option<FrameTextures>>,
    /// The render passes and draw calls of the frame encoded (`encode_nodes`)
    counts: std::cell::Cell<(u32, u32)>,
    /// The frames presented timed (`set_timing`): their number, the last one's commands until the GPU is done with
    /// them, the last time measured (its number, ms)
    timing: Timing,
    empties: Empties,
    /// The samplers: linear, compared (a depth map's, `Slot::Comparison`) and of the nearest texel (`Slot::Nearest`)
    linear: Retained<ProtocolObject<dyn MTLSamplerState>>,
    compare: Retained<ProtocolObject<dyn MTLSamplerState>>,
    nearest: Retained<ProtocolObject<dyn MTLSamplerState>>,
    steps: RefCell<Vec<Steps>>,
    /// The compute kernels' module (the 3D Tiles' splats': one for every kernel), plain and cut by the clipping volume
    /// (`CLIPPED` 1: `Kernel::clipped`), each made with the first kernel of it, and the pipelines of the kernels
    /// dispatched so far, plain or cut
    kernel_modules: RefCell<[Option<(Translated, Library)>; 2]>,
    kernels: RefCell<Vec<((Kernel, bool), KernelPipeline)>>,
    /// The view's uniforms the kernels read (group 0)
    compute_view: RefCell<Option<Buffer>>,
}

/// A texture of `size` (one of an array's layers), `samples` a pixel
fn texture(
    device: &ProtocolObject<dyn MTLDevice>,
    (format, kind, usage): (MTLPixelFormat, MTLTextureType, MTLTextureUsage),
    (width, height): (u32, u32),
    samples: usize,
) -> MetalTexture {
    let descriptor = MTLTextureDescriptor::new();

    descriptor.setTextureType(kind);
    descriptor.setPixelFormat(format);
    // SAFETY: a size and a sample count every Apple GPU takes (the frame's, 1 × 1, 1 or 4 samples)
    unsafe {
        descriptor.setWidth(width as usize);
        descriptor.setHeight(height as usize);
        descriptor.setSampleCount(samples);
    }
    descriptor.setUsage(usage);
    descriptor.setStorageMode(MTLStorageMode::Private);
    device
        .newTextureWithDescriptor(&descriptor)
        .unwrap_or_else(|| panic!("a texture of {width} × {height}"))
}

impl Renderer {
    /// The sampler of a sampler's slot: compared, of the nearest texel, else linear
    fn sampler(&self, slot: Slot) -> &ProtocolObject<dyn MTLSamplerState> {
        match slot {
            Slot::Comparison(_) => &self.compare,
            Slot::Nearest(_) => &self.nearest,
            _ => &self.linear,
        }
    }

    /// A renderer on the system's device; none without Metal
    #[must_use]
    pub fn new() -> Option<Self> {
        let device = Device::new()?;
        let queue = device.queue();
        let memory = Memory::new(&device, &queue);
        let metal = device.metal();
        let read = MTLTextureUsage::ShaderRead;
        let empties = Empties {
            float: texture(metal, (COLOR, MTLTextureType::Type2D, read), (1, 1), 1),
            uint: texture(
                metal,
                (MTLPixelFormat::RGBA8Uint, MTLTextureType::Type2D, read),
                (1, 1),
                1,
            ),
            float_array: texture(
                metal,
                (MTLPixelFormat::R32Float, MTLTextureType::Type2DArray, read),
                (1, 1),
                1,
            ),
        };
        let sampler = MTLSamplerDescriptor::new();

        sampler.setMinFilter(MTLSamplerMinMagFilter::Linear);
        sampler.setMagFilter(MTLSamplerMinMagFilter::Linear);
        // Between the mipmaps of an image that has some (a model's), as wgpu's models' sampler; one of a single level
        // read as before
        sampler.setMipFilter(MTLSamplerMipFilter::Linear);

        let linear = metal.newSamplerStateWithDescriptor(&sampler)?;

        sampler.setMipFilter(MTLSamplerMipFilter::NotMipmapped);

        // The sun's map read as wgpu's backend compares it: linear, nearer or as near
        sampler.setCompareFunction(MTLCompareFunction::LessEqual);

        let compare = metal.newSamplerStateWithDescriptor(&sampler)?;
        let nearest_sampler = MTLSamplerDescriptor::new();

        nearest_sampler.setMinFilter(MTLSamplerMinMagFilter::Nearest);
        nearest_sampler.setMagFilter(MTLSamplerMinMagFilter::Nearest);

        let nearest = metal.newSamplerStateWithDescriptor(&nearest_sampler)?;

        Some(Self {
            device,
            queue,
            memory,
            views: RefCell::default(),
            pick_views: RefCell::default(),
            copy_views: RefCell::default(),
            effects: RefCell::default(),
            presenting: RefCell::default(),
            frame: RefCell::default(),
            counts: std::cell::Cell::default(),
            timing: Timing::default(),
            empties,
            linear,
            compare,
            nearest,
            steps: RefCell::default(),
            kernel_modules: RefCell::default(),
            kernels: RefCell::default(),
            compute_view: RefCell::default(),
        })
    }

    /// The GPU's memory the scene's layers make and write into
    #[must_use]
    pub fn memory(&self) -> &Memory {
        &self.memory
    }

    /// The device's name
    #[must_use]
    pub fn name(&self) -> String {
        self.device.name()
    }

    /// `lists` drawn from `view` into a frame of `size` cleared to `clear` (RGBA 0 to 1): its colors, RGBA8, row after
    /// row, read back once drawn
    ///
    /// # Errors
    ///
    /// A module Metal does not take, or a pipeline it does not make
    pub fn draw(
        &self,
        view: &View,
        lists: &[(&DrawList, &dyn Resources)],
        clear: [f64; 4],
        size: (u32, u32),
    ) -> Result<Vec<u8>, String> {
        let frame = Drawn {
            view,
            off_camera: false,
            clip: NO_CLIP,
            parts: vec![Part {
                node: "frame",
                pass: Pass::Color,
                lists: lists.iter().map(|&l| FrameList::from(l)).collect(),
                copies: &[],
            }],
            target: None,
        };

        self.draw_nodes(&[frame], &[], clear, size)
    }

    /// `nodes` drawn in turn (the frame's graph's order, `isard_core::draw::graph`): each its lists from its view in its
    /// pass, into its target, or into the frame of `size` cleared to `clear` (RGBA 0 to 1); the frame's colors, RGBA8,
    /// row after row, read back once drawn
    ///
    /// # Errors
    ///
    /// A module Metal does not take, or a pipeline it does not make
    pub fn draw_nodes(
        &self,
        nodes: &[Drawn<'_>],
        effects: &[EffectDraw<'_>],
        clear: [f64; 4],
        size: (u32, u32),
    ) -> Result<Vec<u8>, String> {
        let (commands, resolved, output) = self.encode_nodes(nodes, effects, clear, size)?;
        let objects = self.memory.objects();
        let last = output.and_then(|image| objects.texture(image)).unwrap_or(&resolved);

        read_back(self.device.metal(), &commands, (last, size))
    }

    /// `nodes` drawn off the frame, each into its target (a probe's depth: `isard_engine::probe`), sent without waiting:
    /// read back after through the memory (`Gpu::take` waits for the queue). The frame's textures kept as they are
    ///
    /// # Errors
    ///
    /// A node without a target, a module Metal does not take, or a pipeline it does not make
    pub fn draw_off_frame(&self, nodes: &[Drawn<'_>]) -> Result<(), String> {
        if nodes.iter().any(|node| node.target.is_none()) {
            return Err("a node off the frame without its target".to_owned());
        }

        // The frame's own textures left at their size (made at the smallest before any frame): none drawn into
        let size = self.frame.borrow().as_ref().map_or((1, 1), |frame| frame.size);
        let (commands, ..) = self.encode_nodes(nodes, &[], [0.0; 4], size)?;

        commands.commit();

        Ok(())
    }

    /// The Metal device it draws with: a window's layer is made on it
    #[must_use]
    pub fn device(&self) -> &ProtocolObject<dyn MTLDevice> {
        self.device.metal()
    }

    /// `nodes` drawn into the frame of `size` cleared to `clear`, then copied into `target` (a window's drawable's
    /// texture, BGRA8 of the same size) and `drawable` presented, not waited for: a window's frame
    ///
    /// # Errors
    ///
    /// A module Metal does not take, or a pipeline it does not make
    pub fn present(
        &self,
        nodes: &[Drawn<'_>],
        (clear, size): ([f64; 4], (u32, u32)),
        (target, drawable): (&ProtocolObject<dyn MTLTexture>, &ProtocolObject<dyn MTLDrawable>),
    ) -> Result<(), String> {
        const COPY: &str = "fn effect(p: vec2<f32>, uv: vec2<f32>) -> vec4<f32> {\n  return color(uv);\n}";

        if self.presenting.borrow().is_none() {
            let translated = translate(&Shader::Effect(COPY), &[])?;
            let library = self.device.library(&translated.source)?;
            let screen = material::Vertices {
                buffers: &[],
                topology: material::Topology::Triangles,
                front: material::Winding::Counterclockwise,
                cull: false,
            };
            let pipeline = self.pipeline(
                &library,
                &translated,
                (screen, (1, &[MTLPixelFormat::BGRA8Unorm]), false),
                &effect::STEP,
            )?;
            let uniforms = (
                self.memory.uniforms(size_of::<ViewUniforms>() as u64),
                self.memory.uniforms(size_of::<effect::EffectUniforms>() as u64),
            );

            *self.presenting.borrow_mut() = Some((translated, pipeline, uniforms));
        }

        let (commands, _, _) = self.encode_nodes(nodes, &[], clear, size)?;
        let frame = self
            .frame
            .borrow()
            .as_ref()
            .map(|kept| kept.frame.object())
            .ok_or("the frame's textures")?;
        let presenting = self.presenting.borrow();
        let Some((translated, pipeline, (view, uniforms))) = presenting.as_ref() else {
            unreachable!("the copy made above");
        };
        let pass = MTLRenderPassDescriptor::new();
        // SAFETY: attachment 0, which every render pass has
        let attachment = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };

        attachment.setTexture(Some(target));
        attachment.setLoadAction(MTLLoadAction::DontCare);
        attachment.setStoreAction(MTLStoreAction::Store);

        let encoder = commands
            .renderCommandEncoderWithDescriptor(&pass)
            .ok_or("the copy's encoder")?;

        encoder.setRenderPipelineState(&pipeline.state);
        self.bind(&encoder, translated, 0, &Group::new(view, &[]));
        self.bind(&encoder, translated, 1, &Group::new(uniforms, &[Some(frame)]));
        // SAFETY: a triangle over the screen, its corners from their number
        unsafe {
            encoder.drawPrimitives_vertexStart_vertexCount(pipeline.primitive, 0, 3);
        }
        encoder.endEncoding();
        commands.presentDrawable(drawable);
        commands.commit();
        self.timing.presented(&commands);

        Ok(())
    }

    /// Whether the frames presented are timed on the GPU (`gpu_time`); always available: the command buffers' own times
    pub fn set_timing(&self, on: bool) -> bool {
        self.timing.on.set(on);
        if !on {
            self.timing.pending.replace(None);
        }

        true
    }

    /// The GPU time of the last frame presented and measured (timed, `set_timing`): its number and milliseconds, from
    /// its commands' start to their end on the GPU; read once the GPU is done with them, without waiting
    #[must_use]
    pub fn gpu_time(&self) -> Option<(u64, f64)> {
        self.timing.measured()
    }

    /// The same frame drawn and not read back: the time to encode it (ms), and until the GPU is done with it, encoding
    /// included (the frame's whole time, as `isard-wgpu`'s native timing takes it)
    ///
    /// # Errors
    ///
    /// A module Metal does not take, or a pipeline it does not make
    pub fn time_nodes(
        &self,
        nodes: &[Drawn<'_>],
        effects: &[EffectDraw<'_>],
        clear: [f64; 4],
        size: (u32, u32),
    ) -> Result<FrameTime, String> {
        let start = std::time::Instant::now();
        let (commands, _, _) = self.encode_nodes(nodes, effects, clear, size)?;
        let encoded = start.elapsed();

        commands.commit();
        commands.waitUntilCompleted();

        let (passes, draws) = self.counts.get();

        Ok(FrameTime {
            cpu: encoded.as_secs_f64() * 1000.0,
            whole: start.elapsed().as_secs_f64() * 1000.0,
            passes,
            draws,
        })
    }

    /// What is under a screen point: the pickable `layers` drawn from `view` in the picking pass (`Pass::Pick`), each
    /// feature in the color of its number and its layer's ordinal (its place in `layers`, from 1) in alpha, over the
    /// relief's depth drawn first (`ground`: the hills hide what lies behind them), into a target of `size` single
    /// sampled, as `isard-wgpu`'s picking pass; the pixels of `block` read back (RGBA8, row after row), as
    /// `isard_core::pick::Block::hit` reads them
    ///
    /// # Errors
    ///
    /// A module Metal does not take, or a pipeline it does not make
    pub fn pick(
        &self,
        view: &View,
        (ground, layers): (Option<Listed<'_>>, &[Listed<'_>]),
        size: (u32, u32),
        block: &Block,
    ) -> Result<Vec<u8>, String> {
        // A view's uniforms a layer, its ordinal in them; the relief's depth drawn with the first's
        self.write_pick_views((view, &NO_CLIP), layers.len())?;
        for (list, _) in ground.iter().chain(layers) {
            for (material, _) in list.runs() {
                self.make(material, Pass::Pick, (1, false))?;
            }
        }
        self.memory.flush();

        let metal = self.device.metal();
        let usage = MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead;
        let color = texture(metal, (COLOR, MTLTextureType::Type2D, usage), size, 1);
        let depth = texture(metal, (DEPTH, MTLTextureType::Type2D, usage), size, 1);
        let commands = self.queue.commandBuffer().ok_or("a command buffer")?;
        let pass = offscreen(
            (&[&color], 0, false),
            Some((
                &depth,
                isard_core::draw::graph::DepthOps {
                    load: false,
                    keep: true,
                },
            )),
        );
        let encoder = Frame::begin(&commands, &pass)?;
        let mut frame = Frame {
            commands: commands.clone(),
            pass,
            encoder,
            marked: false,
            reference: 0,
            samples: 1,
            clipped: false,
        };
        let views = self.pick_views.borrow();

        if let Some((list, resources)) = ground {
            self.encode(&mut frame, (list, resources), (Pass::Pick, &views[0]))?;
        }
        for ((list, resources), view) in layers.iter().zip(views.iter()) {
            self.encode(&mut frame, (list, *resources), (Pass::Pick, view))?;
        }
        frame.encoder.endEncoding();

        let pixels = read_back(metal, &commands, (&color, size))?;
        let row = size.0 as usize * 4;

        Ok((block.y0..block.y0 + block.height)
            .flat_map(|y| {
                let start = y as usize * row + block.x0 as usize * 4;

                pixels[start..start + block.width as usize * 4].iter().copied()
            })
            .collect())
    }

    /// The views' uniforms of a picking pass from `view`: one for each of `layers` layers, its ordinal (from 1) in
    /// them, as `isard-wgpu`'s picking pass writes them
    fn write_pick_views(&self, (view, clip): (&View, &Clip), layers: usize) -> Result<(), String> {
        let mut views = self.pick_views.borrow_mut();

        while views.len() < layers.max(1) {
            views.push(self.memory.uniforms(size_of::<ViewUniforms>() as u64));
        }
        for (k, buffer) in views.iter().enumerate().take(layers.max(1)) {
            let ordinal = u8::try_from(k + 1).map_err(|_| "more than 255 layers picked")?;

            self.memory.write(
                buffer,
                0,
                bytemuck::bytes_of(&ViewUniforms::new(view, (ordinal, false), clip)),
            );
        }

        Ok(())
    }

    /// The textures of a frame of `size`: the last frame's while of its size
    fn frame_textures(&self, (width, height): (u32, u32)) -> Result<(), String> {
        if self.frame.borrow().as_ref().is_some_and(|f| f.size == (width, height)) {
            return Ok(());
        }

        let metal = self.device.metal();
        let target = MTLTextureUsage::RenderTarget;
        let resolved = texture(
            metal,
            (COLOR, MTLTextureType::Type2D, target | MTLTextureUsage::ShaderRead),
            (width, height),
            1,
        );
        let frame = FrameTextures {
            size: (width, height),
            color: texture(
                metal,
                (COLOR, MTLTextureType::Type2DMultisample, target),
                (width, height),
                SAMPLES,
            ),
            frame: self.memory.keep(resolved.clone()),
            resolved,
            depth: texture(
                metal,
                (DEPTH, MTLTextureType::Type2DMultisample, target),
                (width, height),
                SAMPLES,
            ),
            effects: [
                self.memory.target(TargetFormat::Packed, (width, height))?,
                self.memory.target(TargetFormat::Packed, (width, height))?,
            ],
        };

        *self.frame.borrow_mut() = Some(frame);

        Ok(())
    }

    /// A node's view written into its uniforms (`view`), a picking pass's views of its layers' ordinals, the pipelines
    /// of its lists made: before any command of the frame, which then read them
    fn prepare_node(&self, node: &Drawn<'_>, view: &Buffer) -> Result<(), String> {
        self.memory.write(
            view,
            0,
            bytemuck::bytes_of(&ViewUniforms::new(node.view, (0, node.off_camera), &node.clip)),
        );
        self.write_copy_views(node);
        // A picking pass's layers each with its ordinal (the features' ids the effects read)
        for part in node.parts.iter().filter(|p| p.pass == Pass::Pick) {
            let layers = part.lists.iter().filter(|l| draws_colors(l.list, Pass::Pick)).count();

            self.write_pick_views((node.view, &node.clip), layers)?;
        }
        // The pipelines first: they write nothing, the frame's copies then go before its commands
        for part in &node.parts {
            for FrameList { list, .. } in &part.lists {
                for (material, _) in list.runs() {
                    self.make(material, part.pass, (samples(node), cuts(&node.clip)))?;
                }
            }
        }

        Ok(())
    }

    /// `nodes` and the page's `effects` encoded into a command buffer, not committed: it, the frame's resolved colors
    /// and the last effect's image (none without one). The reads asked so far copied at its end, once all of it is
    /// drawn (`Gpu::read`: a probe's block, the depth copied)
    fn encode_nodes(
        &self,
        nodes: &[Drawn<'_>],
        effects: &[EffectDraw<'_>],
        clear: [f64; 4],
        (width, height): (u32, u32),
    ) -> Result<Encoded, String> {
        self.frame_textures((width, height))?;
        self.counts.set((0, 0));
        self.sweep_custom();

        let (color, resolved, depth, frame_image, effect_images) = {
            let kept = self.frame.borrow();
            let kept = kept.as_ref().ok_or("the frame's textures")?;

            (
                kept.color.clone(),
                kept.resolved.clone(),
                kept.depth.clone(),
                kept.frame.object(),
                [kept.effects[0].object(), kept.effects[1].object()],
            )
        };

        // A view's uniforms a node, each written before the frame: each pass reads its own
        {
            let mut views = self.views.borrow_mut();

            while views.len() < nodes.len() {
                views.push(self.memory.uniforms(size_of::<ViewUniforms>() as u64));
            }
        }

        let views = self.views.borrow();

        for (node, view) in nodes.iter().zip(views.iter()) {
            self.prepare_node(node, view)?;
        }
        for effect in effects {
            self.effect(effect.source)?;
        }
        self.memory.flush();

        let commands = self.queue.commandBuffer().ok_or("a command buffer")?;
        let pass = frame_pass((&color, &resolved, &depth), clear);

        let objects = self.memory.objects();
        let mut frame_pass = Some(pass);

        for (node, view) in nodes.iter().zip(views.iter()) {
            let pass = match &node.target {
                Some(target) => node_pass(&objects, target)?,
                None => frame_pass.take().ok_or("the frame drawn by one node")?,
            };
            let encoder = Frame::begin(&commands, &pass)?;

            self.count(1, 0);

            let mut frame = Frame {
                commands: commands.clone(),
                pass,
                encoder,
                marked: false,
                reference: 0,
                samples: samples(node),
                clipped: cuts(&node.clip),
            };

            let pick_views = self.pick_views.borrow();
            let copy_views = self.copy_views.borrow();

            for part in &node.parts {
                // In a picking pass, each layer drawing colors its view of its ordinal, the relief's depth the first's
                let mut ordinal = 0;

                for &FrameList {
                    list,
                    resources,
                    layering,
                } in &part.lists
                {
                    let view = if part.pass == Pass::Pick {
                        let at = ordinal;

                        if draws_colors(list, Pass::Pick) {
                            ordinal += 1;
                        }
                        pick_views.get(at).ok_or("a picking pass's views")?
                    } else {
                        view
                    };

                    // In its columns of the swipe, on the frame; on each copy of the world after its view, repeating
                    let columns = layering.columns.filter(|_| node.target.is_none());
                    let copies = if layering.repeats { part.copies.len() } else { 0 };
                    let views = std::iter::once(view).chain(copy_views.iter().take(copies));

                    self.encode_laid(
                        &mut frame,
                        (list, resources),
                        (part.pass, views),
                        (columns, (width, height)),
                    )?;
                }
            }
            frame.encoder.endEncoding();
        }
        drop(objects);

        // The page's effects over the frame, from its colors, the view the frame's
        let frame_view = &views[nodes.iter().position(|n| n.target.is_none()).unwrap_or(0)];
        let output = self.encode_effects(&commands, effects, frame_view, (frame_image, effect_images))?;

        self.memory.encode_reads(&commands);

        Ok((commands, resolved, output))
    }

    /// `list` encoded from each of `views` (its view, the copies of the world), in `columns` of the frame of `size` if
    /// any (a layer of the swipe)
    fn encode_laid<'v>(
        &self,
        frame: &mut Frame,
        list: (&DrawList, &dyn Resources),
        (pass, views): (Pass, impl Iterator<Item = &'v Buffer>),
        (columns, size): (Option<[f32; 2]>, (u32, u32)),
    ) -> Result<(), String> {
        if columns.is_some() {
            frame.encoder.setScissorRect(scissor(columns, size));
        }
        for view in views {
            self.encode(frame, list, (pass, view))?;
        }
        if columns.is_some() {
            frame.encoder.setScissorRect(scissor(None, size));
        }

        Ok(())
    }

    /// The views' uniforms of the copies of the world `node`'s parts draw again on (the frame's), written
    fn write_copy_views(&self, node: &Drawn<'_>) {
        let Some(part) = node.parts.iter().find(|p| !p.copies.is_empty()) else {
            return;
        };
        let mut copy_views = self.copy_views.borrow_mut();

        while copy_views.len() < part.copies.len() {
            copy_views.push(self.memory.uniforms(size_of::<ViewUniforms>() as u64));
        }
        for (copy, buffer) in part.copies.iter().zip(copy_views.iter()) {
            self.memory.write(
                buffer,
                0,
                bytemuck::bytes_of(&ViewUniforms::new(copy, (0, node.off_camera), &node.clip)),
            );
        }
    }

    /// Lets go the pipelines of the custom materials no layer holds any more (`custom::in_use`): their modules and
    /// pipelines freed, made again if one comes back
    fn sweep_custom(&self) {
        self.steps.borrow_mut().retain(|steps| match steps.material {
            Material::Custom(id) => isard_core::draw::custom::in_use(id),
            _ => true,
        });
    }

    /// Counts `passes` render passes and `draws` draw calls more into the frame encoded
    fn count(&self, passes: u32, draws: u32) {
        let (p, d) = self.counts.get();

        self.counts.set((p + passes, d + draws));
    }

    /// An effect's module (`Shader::Effect`, the page's WGSL after the prelude) and its pipeline (`effect::STEP`: over
    /// the screen, single sampled, no depth), made the first time
    fn effect(&self, source: &str) -> Result<(), String> {
        if self.effects.borrow().iter().any(|(s, ..)| s == source) {
            return Ok(());
        }

        let translated = translate(&Shader::Effect(source), &[])?;
        let library = self.device.library(&translated.source)?;
        let screen = material::Vertices {
            buffers: &[],
            topology: material::Topology::Triangles,
            front: material::Winding::Counterclockwise,
            cull: false,
        };
        let pipeline = self.pipeline(&library, &translated, (screen, (1, &[COLOR]), false), &effect::STEP)?;

        self.effects
            .borrow_mut()
            .push((source.to_owned(), translated, pipeline));

        Ok(())
    }

    /// The `effects` encoded in turn after the frame (its colors kept by the memory, `frame`): each from the last one's
    /// image (the frame's for the first) into the next of `images`, its view `view`; the last's image, none without an
    /// effect
    fn encode_effects(
        &self,
        commands: &ProtocolObject<dyn MTLCommandBuffer>,
        effects: &[EffectDraw<'_>],
        view: &Buffer,
        (frame, images): (Object, [Object; 2]),
    ) -> Result<Option<Object>, String> {
        if effects.is_empty() {
            return Ok(None);
        }

        let built = self.effects.borrow();
        let objects = self.memory.objects();
        let mut input = frame;
        let mut last = None;

        for (k, effect) in effects.iter().enumerate() {
            let Some((_, translated, pipeline)) = built.iter().find(|(s, ..)| s == effect.source) else {
                continue;
            };
            let output = images[k % 2];
            let target = objects.texture(output).ok_or("an effect's image gone")?;
            let pass = MTLRenderPassDescriptor::new();
            // SAFETY: attachment 0, which every render pass has
            let attachment = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };

            attachment.setTexture(Some(target));
            attachment.setLoadAction(MTLLoadAction::Clear);
            attachment.setStoreAction(MTLStoreAction::Store);
            attachment.setClearColor(MTLClearColor {
                red: 0.0,
                green: 0.0,
                blue: 0.0,
                alpha: 1.0,
            });

            let encoder = commands
                .renderCommandEncoderWithDescriptor(&pass)
                .ok_or("an effect's encoder")?;

            encoder.setRenderPipelineState(&pipeline.state);
            self.bind(&encoder, translated, 0, &Group::new(view, &[]));
            self.bind(&encoder, translated, 1, &effect.group(input));
            // SAFETY: a triangle over the screen, its corners from their number
            unsafe {
                encoder.drawPrimitives_vertexStart_vertexCount(pipeline.primitive, 0, 3);
            }
            encoder.endEncoding();
            self.count(1, 1);
            input = output;
            last = Some(output);
        }

        Ok(last)
    }

    /// `lists`' dispatches encoded in turn and committed, before the frames drawn after them: each kernel with the view
    /// (group 0, `view` and its clipping volume `clip`, which the kernels reading it cut by), its groups from 1 and the
    /// sizes of the arrays it reads the length of
    ///
    /// # Errors
    ///
    /// A module Metal does not take, or a kernel it does not make
    pub fn dispatch(
        &self,
        (view, clip): (&View, &Clip),
        lists: &[(&DispatchList, &dyn Dispatched)],
    ) -> Result<(), String> {
        if lists.iter().all(|(list, _)| list.is_empty()) {
            return Ok(());
        }

        let cut = cuts(clip);

        for (list, _) in lists {
            for dispatch in list.iter() {
                self.make_kernel(dispatch.kernel, cut && dispatch.kernel.clipped())?;
            }
        }

        let mut compute_view = self.compute_view.borrow_mut();
        let view_buffer = compute_view.get_or_insert_with(|| self.memory.uniforms(size_of::<ViewUniforms>() as u64));

        self.memory.write(
            view_buffer,
            0,
            bytemuck::bytes_of(&ViewUniforms::new(view, (0, false), clip)),
        );
        self.memory.flush();

        let modules = self.kernel_modules.borrow();
        let kernels = self.kernels.borrow();
        let commands = self.queue.commandBuffer().ok_or("a command buffer")?;
        let encoder = commands.computeCommandEncoder().ok_or("a compute encoder")?;

        for (list, resources) in lists {
            for dispatch in list.iter() {
                let clipped = cut && dispatch.kernel.clipped();
                let Some((translated, _)) = modules[usize::from(clipped)].as_ref() else {
                    continue;
                };
                let (Some(groups), Some((_, state))) = (
                    resources.groups(dispatch),
                    kernels.iter().find(|(made, _)| *made == (dispatch.kernel, clipped)),
                ) else {
                    continue;
                };

                encoder.setComputePipelineState(state);
                self.bind_compute(&encoder, translated, 0, &Group::new(view_buffer, &[]));
                for (group, bound) in (1..).zip(&groups) {
                    self.bind_compute(&encoder, translated, group, bound);
                }
                self.bind_sizes(&encoder, translated, &groups);

                let [x, y, z] = dispatch.workgroups;

                // Serial dispatches: each sees the writes of the one before (a sort's clear, count, scan, place)
                encoder.dispatchThreadgroups_threadsPerThreadgroup(
                    MTLSize {
                        width: x as usize,
                        height: y as usize,
                        depth: z as usize,
                    },
                    MTLSize {
                        width: WORKGROUP as usize,
                        height: 1,
                        depth: 1,
                    },
                );
            }
        }
        encoder.endEncoding();
        commands.commit();

        Ok(())
    }

    /// The pipeline of `kernel`, plain or cut by the clipping volume, made the first time (its module translated and
    /// compiled with the first kernel of it)
    fn make_kernel(&self, kernel: Kernel, clipped: bool) -> Result<(), String> {
        if self.kernels.borrow().iter().any(|(made, _)| *made == (kernel, clipped)) {
            return Ok(());
        }

        let mut modules = self.kernel_modules.borrow_mut();
        let module = &mut modules[usize::from(clipped)];

        if module.is_none() {
            let translated = translate(&kernel.shader(), &[("CLIPPED", if clipped { 1.0 } else { 0.0 })])?;
            let library = self.device.library(&translated.source)?;

            *module = Some((translated, library));
        }

        let (translated, library) = module.as_ref().ok_or("the kernels' module")?;
        let function = translated
            .entry_point(kernel.entry())
            .and_then(|msl| library.newFunctionWithName(&NSString::from_str(msl)))
            .ok_or_else(|| format!("no entry point {}", kernel.entry()))?;
        let state = self
            .device
            .metal()
            .newComputePipelineStateWithFunction_error(&function)
            .map_err(|e| format!("{}: {e}", kernel.entry()))?;

        self.kernels.borrow_mut().push(((kernel, clipped), state));

        Ok(())
    }

    /// The pipelines of `material`'s steps in `pass` into attachments of `samples` a pixel, made the first time; `clip`,
    /// cut by the clipping volume when it reads it (`Material::clipped`)
    fn make(&self, material: Material, pass: Pass, (samples, clip): (usize, bool)) -> Result<(), String> {
        let clipped = clip && material.clipped();

        if self
            .steps
            .borrow()
            .iter()
            .any(|s| s.material == material && s.pass == pass && s.samples == samples && s.clipped == clipped)
        {
            return Ok(());
        }

        let constants: Vec<(&str, f64)> = material
            .constants()
            .iter()
            .copied()
            .chain(
                material
                    .clipped()
                    .then_some(("CLIPPED", if clipped { 1.0 } else { 0.0 })),
            )
            .collect();
        let translated = translate(&material.shader(), &constants)?;
        let library = self.device.library(&translated.source)?;
        // A layer's targets off the frame: its colors and its depth or none (`Material::offscreen`), the frame's and the
        // others' one color and a depth
        let (colors, depth): (Vec<MTLPixelFormat>, bool) = if pass == Pass::Offscreen {
            let offscreen = material.offscreen();

            (
                offscreen
                    .colors
                    .iter()
                    .map(|&format| crate::memory::pixel_format(format))
                    .collect(),
                offscreen.depth.is_some(),
            )
        } else {
            (vec![COLOR], true)
        };
        let pipelines = material
            .steps(pass)
            .iter()
            .map(|step| {
                self.pipeline(
                    &library,
                    &translated,
                    (material.vertices(), (samples, &colors), depth),
                    step,
                )
            })
            .collect::<Result<_, _>>()?;

        self.steps.borrow_mut().push(Steps {
            material,
            pass,
            samples,
            clipped,
            translated,
            pipelines,
        });

        Ok(())
    }

    /// A step's pipeline: its entry points, its vertices' buffers from the first vertex buffer on, its colors and
    /// depth
    fn pipeline(
        &self,
        library: &ProtocolObject<dyn MTLLibrary>,
        translated: &Translated,
        (vertices, (samples, colors), depth_attachment): (material::Vertices, (usize, &[MTLPixelFormat]), bool),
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
            // SAFETY: an attachment within the eight every pipeline has (`Material::offscreen`: two at most)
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
                    color.setRgbBlendOperation(MTLBlendOperation::Add);
                    color.setAlphaBlendOperation(MTLBlendOperation::Add);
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

        let metal = self.device.metal();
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
                material::Topology::Triangles => MTLPrimitiveType::Triangle,
                material::Topology::Strip => MTLPrimitiveType::TriangleStrip,
                material::Topology::Lines => MTLPrimitiveType::Line,
                material::Topology::LineStrip => MTLPrimitiveType::LineStrip,
                material::Topology::Points => MTLPrimitiveType::Point,
            },
            stencil: step.stencil,
            winding: match vertices.front {
                material::Winding::Counterclockwise => MTLWinding::CounterClockwise,
                material::Winding::Clockwise => MTLWinding::Clockwise,
            },
            cull: if vertices.cull {
                MTLCullMode::Back
            } else {
                MTLCullMode::None
            },
        })
    }

    /// `list`'s draws in `pass`: each run with its material's steps (the stencil prepared for each: `Frame::stencil`),
    /// each draw with its mesh, groups and spans (of indices, or of instances bound from the first, as wgpu's backend)
    fn encode(
        &self,
        frame: &mut Frame,
        (list, resources): (&DrawList, &dyn Resources),
        (pass, view): (Pass, &Buffer),
    ) -> Result<(), String> {
        if !list.draws_in(pass) {
            return Ok(());
        }

        let objects = self.memory.objects();
        let steps = self.steps.borrow();
        let leveled = |stencil| matches!(stencil, Stencil::Level | Stencil::Leveled);
        // Each draw its reference: the levels', and the marks'
        let referenced = |stencil| {
            matches!(
                stencil,
                Stencil::Level
                    | Stencil::Leveled
                    | Stencil::Mark
                    | Stencil::Marked
                    | Stencil::MaskJoin
                    | Stencil::MaskCleared
            )
        };

        if list
            .runs()
            .any(|(material, _)| material.steps(pass).iter().any(|step| leveled(step.stencil)))
        {
            frame.own_stencil()?;
        }
        for (material, draws) in list.runs() {
            let Some(steps) = steps.iter().find(|s| {
                s.material == material
                    && s.pass == pass
                    && s.samples == frame.samples
                    && s.clipped == (frame.clipped && material.clipped())
            }) else {
                continue;
            };

            // A step of the first buffer; none for a triangle over the screen
            let stride = material.vertices().buffers.first().map_or(0, |b| b.stride as usize);

            for pipeline in &steps.pipelines {
                frame.stencil(pipeline.stencil)?;

                let encoder = &*frame.encoder;

                encoder.setRenderPipelineState(&pipeline.state);
                encoder.setDepthStencilState(Some(&pipeline.depth));
                encoder.setFrontFacingWinding(pipeline.winding);
                encoder.setCullMode(pipeline.cull);
                for draw in draws {
                    let (Some(mesh), Some(bindings)) = (resources.mesh(draw), resources.bindings(draw)) else {
                        continue;
                    };
                    let groups = groups_of(&bindings);
                    // The view at group 0, the bindings after it; else the bindings from 0 (`Material::view`)
                    let first = u32::from(material.view());

                    if material.view() {
                        self.bind(encoder, &steps.translated, 0, &Group::new(view, &[]));
                    }
                    for (group, bound) in (first..).zip(&groups) {
                        self.bind(encoder, &steps.translated, group, bound);
                    }

                    let (base, count) = instances(encoder, &objects, (material, draw, &mesh));

                    if referenced(pipeline.stencil) {
                        encoder.setStencilReferenceValue(u32::from(draw.reference));
                    }

                    for span in list.spans(draw) {
                        bind_span(encoder, &objects, (material, &mesh), (span.first, stride));
                        self.count(0, 1);
                        match mesh.indices {
                            // SAFETY: indices within the mesh's, instances as given
                            Some(indices) => unsafe {
                                encoder.drawIndexedPrimitives_indexCount_indexType_indexBuffer_indexBufferOffset_instanceCount_baseVertex_baseInstance(
                                    pipeline.primitive,
                                    (span.end - span.first) as usize,
                                    if mesh.short {
                                        MTLIndexType::UInt16
                                    } else {
                                        MTLIndexType::UInt32
                                    },
                                    objects.buffer(indices),
                                    span.first as usize * if mesh.short { 2 } else { 4 },
                                    count as usize,
                                    0,
                                    base as usize,
                                );
                            },
                            // SAFETY: the instances bound above, each the span's vertices
                            None => unsafe {
                                encoder.drawPrimitives_vertexStart_vertexCount_instanceCount(
                                    pipeline.primitive,
                                    span.vertices.0 as usize,
                                    (span.vertices.1 - span.vertices.0) as usize,
                                    (span.end - span.first) as usize,
                                );
                            },
                        }
                    }
                }
            }
        }

        Ok(())
    }

    /// A group of the module bound at its slots for a kernel, as `bind` binds it for a draw
    fn bind_compute(
        &self,
        encoder: &ProtocolObject<dyn MTLComputeCommandEncoder>,
        translated: &Translated,
        group: u32,
        bound: &Group,
    ) {
        let objects = self.memory.objects();

        for (&(_, binding), &slot) in translated.slots.range((group, 0)..(group + 1, 0)) {
            match slot {
                Slot::Buffer(at) => {
                    let (buffer, offset): (&ProtocolObject<dyn MTLBuffer>, usize) = if binding == 0 {
                        let Some(uniforms) = bound.uniforms else {
                            continue;
                        };

                        (objects.buffer(uniforms), bound.offset.unwrap_or(0) as usize)
                    } else {
                        let Some(buffer) = bound
                            .objects
                            .get(binding as usize - 1)
                            .copied()
                            .flatten()
                            .and_then(|o| objects.buffer_of(o))
                        else {
                            continue;
                        };

                        (buffer, 0)
                    };

                    // SAFETY: the group's buffer at its slot, as large as the kernel reads it (the scene made it so)
                    unsafe {
                        encoder.setBuffer_offset_atIndex(Some(buffer), offset, usize::from(at));
                    }
                }
                Slot::Texture(at) => {
                    let object: Option<Object> = (binding as usize)
                        .checked_sub(1)
                        .and_then(|i| bound.objects.get(i).copied().flatten());
                    let texture = object.and_then(|o| objects.texture(o)).unwrap_or_else(|| {
                        match translated.textures.get(&(group, binding)) {
                            Some(TextureKind::Uint) => &self.empties.uint,
                            Some(TextureKind::FloatArray) => &self.empties.float_array,
                            _ => &self.empties.float,
                        }
                    });

                    // SAFETY: a texture of the kind the binding reads
                    unsafe {
                        encoder.setTexture_atIndex(Some(texture), usize::from(at));
                    }
                }
                Slot::Sampler(at) | Slot::Comparison(at) | Slot::Nearest(at) => {
                    let sampler = self.sampler(slot);

                    // SAFETY: a sampler at a sampler slot
                    unsafe {
                        encoder.setSamplerState_atIndex(Some(sampler), usize::from(at));
                    }
                }
            }
        }
    }

    /// The sizes of the runtime-sized arrays a kernel reads the length of, at the module's sizes' slot: each its bound
    /// buffer's bytes (0 where none is bound)
    fn bind_sizes(
        &self,
        encoder: &ProtocolObject<dyn MTLComputeCommandEncoder>,
        translated: &Translated,
        groups: &[Group],
    ) {
        if translated.runtime_arrays.is_empty() {
            return;
        }

        let objects = self.memory.objects();
        let sizes: Vec<u32> = translated
            .runtime_arrays
            .iter()
            .map(|&(group, binding)| {
                (group as usize)
                    .checked_sub(1)
                    .and_then(|g| groups.get(g))
                    .and_then(|bound| bound.objects.get((binding as usize).checked_sub(1)?).copied().flatten())
                    .and_then(|o| objects.buffer_of(o))
                    .map_or(0, |buffer| u32::try_from(buffer.length()).unwrap_or(u32::MAX))
            })
            .collect();
        let bytes: &[u8] = bytemuck::cast_slice(&sizes);

        // SAFETY: the sizes' bytes, copied by Metal as the dispatch is encoded
        unsafe {
            encoder.setBytes_length_atIndex(
                std::ptr::NonNull::new(bytes.as_ptr().cast_mut().cast()).expect("a slice's pointer"),
                bytes.len(),
                usize::from(translated.sizes),
            );
        }
    }

    /// A group of the module bound at its slots, for both stages: its uniforms (binding 0), its objects (bindings 1
    /// on, an empty texture of the binding's kind where it has none), the linear sampler at its samplers
    fn bind(
        &self,
        encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
        translated: &Translated,
        group: u32,
        bound: &Group,
    ) {
        let objects = self.memory.objects();

        for (&(_, binding), &slot) in translated.slots.range((group, 0)..(group + 1, 0)) {
            match slot {
                Slot::Buffer(at) => {
                    // Its uniforms at binding 0, another buffer of the group by its number after (an effect's layers)
                    let (buffer, offset): (&ProtocolObject<dyn MTLBuffer>, usize) = if binding == 0 {
                        let Some(uniforms) = bound.uniforms else {
                            continue;
                        };

                        (objects.buffer(uniforms), bound.offset.unwrap_or(0) as usize)
                    } else {
                        let Some(buffer) = bound
                            .objects
                            .get(binding as usize - 1)
                            .copied()
                            .flatten()
                            .and_then(|o| objects.buffer_of(o))
                        else {
                            continue;
                        };

                        (buffer, 0)
                    };

                    // SAFETY: the group's uniforms (its slot at `offset`), as large as the module reads them (the
                    // scene made them so)
                    unsafe {
                        encoder.setVertexBuffer_offset_atIndex(Some(buffer), offset, usize::from(at));
                        encoder.setFragmentBuffer_offset_atIndex(Some(buffer), offset, usize::from(at));
                    }
                }
                Slot::Texture(at) => {
                    // The object of binding `i + 1` at `i` (`Group::objects`); a texture at binding 0 the group does not
                    // bind (the 3D tiles' splats' data, declared beside their meshes' image): an empty one
                    let object: Option<Object> = (binding as usize)
                        .checked_sub(1)
                        .and_then(|i| bound.objects.get(i).copied().flatten());
                    let texture = object.and_then(|o| objects.texture(o)).unwrap_or_else(|| {
                        match translated.textures.get(&(group, binding)) {
                            Some(TextureKind::Uint) => &self.empties.uint,
                            Some(TextureKind::FloatArray) => &self.empties.float_array,
                            _ => &self.empties.float,
                        }
                    });

                    // SAFETY: a texture of the kind the binding reads
                    unsafe {
                        encoder.setVertexTexture_atIndex(Some(texture), usize::from(at));
                        encoder.setFragmentTexture_atIndex(Some(texture), usize::from(at));
                    }
                }
                Slot::Sampler(at) | Slot::Comparison(at) | Slot::Nearest(at) => {
                    let sampler = self.sampler(slot);

                    // SAFETY: a sampler at a sampler slot, compared where the module compares
                    unsafe {
                        encoder.setVertexSamplerState_atIndex(Some(sampler), usize::from(at));
                        encoder.setFragmentSamplerState_atIndex(Some(sampler), usize::from(at));
                    }
                }
            }
        }
    }
}

/// The scissor of the columns of a frame of `size` (device pixels from the left, from and to), the whole frame without
/// them
fn scissor(columns: Option<[f32; 2]>, (width, height): (u32, u32)) -> MTLScissorRect {
    let [from, to] = columns.map_or([0, width], |[from, to]| {
        let from = (from.max(0.0) as u32).min(width);

        [from, (to.max(0.0) as u32).clamp(from, width)]
    });

    MTLScissorRect {
        x: from as usize,
        y: 0,
        width: (to - from) as usize,
        height: height as usize,
    }
}
