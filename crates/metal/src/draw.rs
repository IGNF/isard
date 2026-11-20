//! The draw lists on Metal: a scene's lists (`isard_core::draw::DrawList`) encoded into a frame's pass, each material
//! with the pipelines its description makes (`draw::material`: its vertices, its steps), each draw with its mesh and
//! its groups (`draw::Bindings`) bound at the slots its module's translation gave (`shaders`). The same lists, the same
//! WGSL and the same descriptions as `isard-wgpu`'s `render::draw`: nothing of wgpu.
//!
//! So far the frame's colors (`Pass::Color`) into a texture read back (`Renderer::draw`): what the native scenes are
//! compared by.

use crate::device::Device;
use crate::memory::{Memory, MetalTexture};
use crate::shaders::{Slot, TextureKind, Translated, translate, vertex_buffer};
use isard_core::draw::gpu::{Buffer, Gpu, Object};
use isard_core::draw::material::{self, Blend, Compare, Step};
use isard_core::draw::view::{NO_CLIP, ViewUniforms};
use isard_core::draw::{Bindings, DrawList, Group, Material, Pass, Resources};
use isard_core::view::camera::View;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBlendFactor, MTLBlendOperation, MTLBlitCommandEncoder, MTLBuffer, MTLClearColor, MTLColorWriteMask,
    MTLCommandBuffer, MTLCommandEncoder, MTLCommandQueue, MTLCompareFunction, MTLCullMode, MTLDepthStencilDescriptor,
    MTLDepthStencilState, MTLDevice, MTLIndexType, MTLLibrary, MTLLoadAction, MTLOrigin, MTLPixelFormat,
    MTLPrimitiveType, MTLRenderCommandEncoder, MTLRenderPassDescriptor, MTLRenderPipelineDescriptor,
    MTLRenderPipelineState, MTLResourceOptions, MTLSamplerDescriptor, MTLSamplerMinMagFilter, MTLSamplerState, MTLSize,
    MTLStorageMode, MTLStoreAction, MTLTextureDescriptor, MTLTextureType, MTLTextureUsage, MTLVertexDescriptor,
    MTLVertexFormat, MTLVertexStepFunction, MTLWinding,
};
use std::cell::RefCell;

/// The frame's color, as `isard-wgpu` draws a headless frame
const COLOR: MTLPixelFormat = MTLPixelFormat::RGBA8Unorm;
/// The frame's depth
const DEPTH: MTLPixelFormat = MTLPixelFormat::Depth32Float;
/// Samples a pixel of the frame (`isard-wgpu`'s antialiased frame)
const SAMPLES: usize = 4;

/// A step's pipeline and depth state
struct Pipeline {
    state: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    depth: Retained<ProtocolObject<dyn MTLDepthStencilState>>,
}

/// A material's module and its steps in a pass
struct Steps {
    material: Material,
    pass: Pass,
    translated: Translated,
    pipelines: Vec<Pipeline>,
}

/// The empty textures bound where a scene leaves a slot empty, by kind
struct Empties {
    float: MetalTexture,
    uint: MetalTexture,
    float_array: MetalTexture,
}

/// The renderer: a device, its queue and memory, the pipelines made so far
pub struct Renderer {
    device: Device,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    memory: Memory,
    /// The view's uniforms (group 0 of every module)
    view: Buffer,
    empties: Empties,
    linear: Retained<ProtocolObject<dyn MTLSamplerState>>,
    steps: RefCell<Vec<Steps>>,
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
    /// A renderer on the system's device; none without Metal
    #[must_use]
    pub fn new() -> Option<Self> {
        let device = Device::new()?;
        let queue = device.queue();
        let memory = Memory::new(&device, &queue);
        let view = memory.uniforms(size_of::<ViewUniforms>() as u64);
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

        let linear = metal.newSamplerStateWithDescriptor(&sampler)?;

        Some(Self {
            device,
            queue,
            memory,
            view,
            empties,
            linear,
            steps: RefCell::default(),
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
        (width, height): (u32, u32),
    ) -> Result<Vec<u8>, String> {
        let metal = self.device.metal();
        let target = MTLTextureUsage::RenderTarget;
        let color = texture(
            metal,
            (COLOR, MTLTextureType::Type2DMultisample, target),
            (width, height),
            SAMPLES,
        );
        let resolved = texture(
            metal,
            (COLOR, MTLTextureType::Type2D, target | MTLTextureUsage::ShaderRead),
            (width, height),
            1,
        );
        let depth = texture(
            metal,
            (DEPTH, MTLTextureType::Type2DMultisample, target),
            (width, height),
            SAMPLES,
        );

        self.memory.write(
            &self.view,
            0,
            bytemuck::bytes_of(&ViewUniforms::new(view, (0, false), &NO_CLIP)),
        );
        // The pipelines first: they write nothing, the frame's copies then go before its commands
        for (list, _) in lists {
            for (material, _) in list.runs() {
                self.make(material, Pass::Color)?;
            }
        }
        self.memory.flush();

        let commands = self.queue.commandBuffer().ok_or("a command buffer")?;
        let pass = MTLRenderPassDescriptor::new();
        // SAFETY: attachment 0, which every render pass has
        let attachment = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };

        attachment.setTexture(Some(&color));
        attachment.setResolveTexture(Some(&resolved));
        attachment.setLoadAction(MTLLoadAction::Clear);
        attachment.setStoreAction(MTLStoreAction::MultisampleResolve);
        attachment.setClearColor(MTLClearColor {
            red: clear[0],
            green: clear[1],
            blue: clear[2],
            alpha: clear[3],
        });

        let depth_attachment = pass.depthAttachment();

        depth_attachment.setTexture(Some(&depth));
        depth_attachment.setLoadAction(MTLLoadAction::Clear);
        depth_attachment.setClearDepth(1.0);
        depth_attachment.setStoreAction(MTLStoreAction::DontCare);

        let encoder = commands
            .renderCommandEncoderWithDescriptor(&pass)
            .ok_or("a render encoder")?;

        // wgpu's: the counter-clockwise faces in front, none culled
        encoder.setFrontFacingWinding(MTLWinding::CounterClockwise);
        encoder.setCullMode(MTLCullMode::None);
        for (list, resources) in lists {
            self.encode(&encoder, (list, *resources), Pass::Color);
        }
        encoder.endEncoding();

        let row = width as usize * 4;
        let bytes = row * height as usize;
        let read = metal
            .newBufferWithLength_options(bytes, MTLResourceOptions::StorageModeShared)
            .ok_or("a buffer to read the frame into")?;
        let blit = commands.blitCommandEncoder().ok_or("a blit encoder")?;

        // SAFETY: the resolved frame, `width` × `height`, into a buffer as large
        unsafe {
            blit.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage(
                &resolved,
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

    /// The pipelines of `material`'s steps in `pass`, made the first time
    fn make(&self, material: Material, pass: Pass) -> Result<(), String> {
        if self
            .steps
            .borrow()
            .iter()
            .any(|s| s.material == material && s.pass == pass)
        {
            return Ok(());
        }

        let translated = translate(&material.shader())?;
        let library = self.device.library(&translated.source)?;
        let pipelines = material
            .steps(pass)
            .iter()
            .map(|step| self.pipeline(&library, &translated, material.vertices(), step))
            .collect::<Result<_, _>>()?;

        self.steps.borrow_mut().push(Steps {
            material,
            pass,
            translated,
            pipelines,
        });

        Ok(())
    }

    /// A step's pipeline: its entry points, its vertices at the first vertex buffer, its colors and depth
    fn pipeline(
        &self,
        library: &ProtocolObject<dyn MTLLibrary>,
        translated: &Translated,
        vertices: material::Vertices,
        step: &Step,
    ) -> Result<Pipeline, String> {
        let function = |name: &str| {
            translated
                .entry_point(name)
                .and_then(|msl| library.newFunctionWithName(&NSString::from_str(msl)))
                .ok_or_else(|| format!("no entry point {name}"))
        };
        let descriptor = MTLRenderPipelineDescriptor::new();
        let layout = MTLVertexDescriptor::new();
        let buffer = vertex_buffer(0) as usize;

        let (vertex, fragment) = (function(step.vertex)?, function(step.fragment)?);

        descriptor.setVertexFunction(Some(&*vertex));
        descriptor.setFragmentFunction(Some(&*fragment));
        for attribute in vertices.attributes {
            // SAFETY: an attribute's location under Metal's 31, a buffer index under its 31
            unsafe {
                let at = layout
                    .attributes()
                    .objectAtIndexedSubscript(attribute.location as usize);

                at.setFormat(match attribute.format {
                    material::Format::Float32 => MTLVertexFormat::Float,
                    material::Format::Float32x2 => MTLVertexFormat::Float2,
                    material::Format::Uint32 => MTLVertexFormat::UInt,
                });
                at.setOffset(attribute.offset as usize);
                at.setBufferIndex(buffer);
            }
        }
        // SAFETY: a buffer index under Metal's 31, the vertex's stride
        unsafe {
            let at = layout.layouts().objectAtIndexedSubscript(buffer);

            at.setStride(vertices.stride as usize);
            at.setStepFunction(MTLVertexStepFunction::PerVertex);
        }
        descriptor.setVertexDescriptor(Some(&layout));

        // SAFETY: attachment 0, which every pipeline has
        let color = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };

        color.setPixelFormat(COLOR);
        color.setWriteMask(if step.colors {
            MTLColorWriteMask::All
        } else {
            MTLColorWriteMask::None
        });
        match step.blend {
            Blend::Replace => color.setBlendingEnabled(false),
            Blend::Alpha | Blend::Add => {
                let add = step.blend == Blend::Add;

                color.setBlendingEnabled(true);
                color.setRgbBlendOperation(MTLBlendOperation::Add);
                color.setAlphaBlendOperation(MTLBlendOperation::Add);
                color.setSourceRGBBlendFactor(if add {
                    MTLBlendFactor::One
                } else {
                    MTLBlendFactor::SourceAlpha
                });
                color.setDestinationRGBBlendFactor(if add {
                    MTLBlendFactor::One
                } else {
                    MTLBlendFactor::OneMinusSourceAlpha
                });
                color.setSourceAlphaBlendFactor(MTLBlendFactor::One);
                color.setDestinationAlphaBlendFactor(if add {
                    MTLBlendFactor::One
                } else {
                    MTLBlendFactor::OneMinusSourceAlpha
                });
            }
        }
        descriptor.setDepthAttachmentPixelFormat(DEPTH);
        descriptor.setRasterSampleCount(SAMPLES);

        let metal = self.device.metal();
        let state = metal
            .newRenderPipelineStateWithDescriptor_error(&descriptor)
            .map_err(|e| e.localizedDescription().to_string())?;
        let depth = MTLDepthStencilDescriptor::new();

        depth.setDepthCompareFunction(match step.compare {
            Compare::LessEqual => MTLCompareFunction::LessEqual,
            Compare::Equal => MTLCompareFunction::Equal,
        });
        depth.setDepthWriteEnabled(step.depth_write);

        let depth = metal
            .newDepthStencilStateWithDescriptor(&depth)
            .ok_or("a depth state")?;

        Ok(Pipeline { state, depth })
    }

    /// `list`'s draws in `pass`: each run with its material's steps, each draw with its mesh and groups
    fn encode(
        &self,
        encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
        (list, resources): (&DrawList, &dyn Resources),
        pass: Pass,
    ) {
        if !list.draws_in(pass) {
            return;
        }

        let objects = self.memory.objects();
        let steps = self.steps.borrow();

        for (material, draws) in list.runs() {
            let Some(steps) = steps.iter().find(|s| s.material == material && s.pass == pass) else {
                continue;
            };

            for pipeline in &steps.pipelines {
                encoder.setRenderPipelineState(&pipeline.state);
                encoder.setDepthStencilState(Some(&pipeline.depth));
                for draw in draws {
                    let (Some((vertices, indices)), Some(bindings)) =
                        (resources.mesh(draw.mesh), resources.bindings(draw))
                    else {
                        continue;
                    };
                    let groups = match bindings {
                        Bindings::Blocks {
                            overlay,
                            features,
                            batch,
                        } => [overlay, features, batch],
                        Bindings::TileBlocks {
                            overlay,
                            features,
                            sublayer,
                        } => [overlay, features, sublayer],
                    };

                    self.bind(encoder, &steps.translated, 0, &Group::new(&self.view, &[]));
                    for (group, bound) in (1..).zip(&groups) {
                        self.bind(encoder, &steps.translated, group, bound);
                    }

                    let indices = objects.buffer(indices);

                    // SAFETY: the mesh's vertices at the slot the pipeline reads them from
                    unsafe {
                        encoder.setVertexBuffer_offset_atIndex(
                            Some(objects.buffer(vertices)),
                            0,
                            vertex_buffer(0) as usize,
                        );
                    }
                    for &(first, end) in list.ranges(draw) {
                        // SAFETY: indices within the mesh's (the list's ranges are its own), instances as given
                        unsafe {
                            encoder.drawIndexedPrimitives_indexCount_indexType_indexBuffer_indexBufferOffset_instanceCount_baseVertex_baseInstance(
                                MTLPrimitiveType::Triangle,
                                (end - first) as usize,
                                MTLIndexType::UInt32,
                                indices,
                                first as usize * 4,
                                (draw.instances.1 - draw.instances.0) as usize,
                                0,
                                draw.instances.0 as usize,
                            );
                        }
                    }
                }
            }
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
                    let buffer: &ProtocolObject<dyn MTLBuffer> = objects.buffer(bound.uniforms);
                    let offset = bound.offset.unwrap_or(0) as usize;

                    // SAFETY: the group's uniforms (its slot at `offset`), as large as the module reads them (the
                    // scene made them so)
                    unsafe {
                        encoder.setVertexBuffer_offset_atIndex(Some(buffer), offset, usize::from(at));
                        encoder.setFragmentBuffer_offset_atIndex(Some(buffer), offset, usize::from(at));
                    }
                }
                Slot::Texture(at) => {
                    // The object of binding `i + 1` at `i` (`Group::objects`)
                    let object: Option<Object> = bound.objects.get(binding as usize - 1).copied().flatten();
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
                Slot::Sampler(at) => {
                    // SAFETY: a sampler at a sampler slot
                    unsafe {
                        encoder.setVertexSamplerState_atIndex(Some(&self.linear), usize::from(at));
                        encoder.setFragmentSamplerState_atIndex(Some(&self.linear), usize::from(at));
                    }
                }
            }
        }
    }
}
