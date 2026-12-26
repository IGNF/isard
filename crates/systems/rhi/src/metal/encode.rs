//! The render and compute passes' commands (`encode::RenderPass`, `encode::ComputePass`) and the pipelines
//! (`encode::Pipelines`) on Metal: a module translated by naga and compiled, a step's pipeline made from its description
//! (`metal::pipeline`), a kernel's from its entry point, each group's objects bound at the slots the translation gave
//! (`metal::shaders`), the samplers and the empty textures where a group leaves a binding empty (`Defaults`). A stencil
//! cleared mid-pass ends the encoder and begins another on the colors and depth drawn: Metal clears an attachment only
//! as a pass begins.
//!
//! Systems level, Metal's side: it knows no layer, no material and no pass of the frame.

use super::device::Device;
use super::frame::Frame;
use super::memory::{Memory, MetalTexture, Objects, pixel_format};
use super::pipeline::{Pipeline, pipeline};
use super::shaders::{Slot, TextureKind, Translated, translate, vertex_buffer};
use crate::encode::{Attachments, ColorFormat, Commands, ComputePass, PassInto, Pipelines, RenderPass, TimedPart};
use crate::memory::{Buffer, Group, Image};
use crate::pipeline::{Step, Vertices};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::{NSRange, NSString};
use objc2_metal::{
    MTLBlitCommandEncoder, MTLBuffer, MTLClearColor, MTLCommandBuffer, MTLCommandEncoder, MTLCompareFunction,
    MTLComputeCommandEncoder, MTLComputePipelineState, MTLCullMode, MTLDevice, MTLIndexType, MTLLibrary, MTLLoadAction,
    MTLPixelFormat, MTLRenderCommandEncoder, MTLRenderPassDescriptor, MTLSamplerDescriptor, MTLSamplerMinMagFilter,
    MTLSamplerMipFilter, MTLSamplerState, MTLScissorRect, MTLSize, MTLStorageMode, MTLStoreAction, MTLTexture,
    MTLTextureDescriptor, MTLTextureType, MTLTextureUsage, MTLViewport, MTLWinding,
};

/// The frame's color, as wgpu's backend draws a headless frame
pub const COLOR: MTLPixelFormat = MTLPixelFormat::RGBA8Unorm;

/// A module translated and compiled
pub struct Module {
    /// Its translation: the slots of its resources, its entry points
    pub translated: Translated,
    /// Its library
    pub library: Retained<ProtocolObject<dyn MTLLibrary>>,
}

/// A compute kernel's pipeline, and the invocations of its workgroups (Metal is given them at each dispatch)
pub struct Kernel {
    state: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    workgroup: [u32; 3],
}

/// The pipelines on a device, the frame's colors of `frame`'s format
pub struct MetalPipelines {
    /// The device they are made on
    pub device: Device,
    /// The frame's colors' format (`ColorFormat::Frame`): a headless frame's `COLOR`, a window's BGRA8
    pub frame: MTLPixelFormat,
}

impl Pipelines for MetalPipelines {
    type Module = Module;
    type Pipeline = Pipeline;
    type Kernel = Kernel;

    // Metal reads its slots from its own translation of the module
    fn module(
        &self,
        wgsl: &str,
        _reflected: &crate::reflect::Reflected,
        constants: &[(&str, f64)],
    ) -> Result<Module, String> {
        let translated = translate(wgsl, constants)?;
        let library = self.device.library(&translated.source)?;

        Ok(Module { translated, library })
    }

    fn pipeline(
        &self,
        module: &Module,
        vertices: Vertices,
        attachments: Attachments<'_>,
        step: &Step,
    ) -> Result<Pipeline, String> {
        let colors: Vec<MTLPixelFormat> = attachments
            .colors
            .iter()
            .map(|color| match *color {
                ColorFormat::Frame => self.frame,
                ColorFormat::Rgba8 => COLOR,
                ColorFormat::Bgra8 => MTLPixelFormat::BGRA8Unorm,
                ColorFormat::Rgba16Float => MTLPixelFormat::RGBA16Float,
                ColorFormat::Target(format) => pixel_format(format),
            })
            .collect();

        pipeline(
            &self.device,
            &module.library,
            &module.translated,
            (
                vertices,
                (attachments.samples as usize, &colors),
                attachments.depth.is_some(),
            ),
            step,
        )
    }

    fn kernel(&self, module: &Module, entry: &str) -> Result<Kernel, String> {
        let function = module
            .translated
            .entry_point(entry)
            .and_then(|msl| module.library.newFunctionWithName(&NSString::from_str(msl)))
            .ok_or_else(|| format!("no entry point {entry}"))?;
        let workgroup = *module
            .translated
            .workgroup_sizes
            .get(entry)
            .ok_or_else(|| format!("{entry}: not a compute entry point"))?;
        let state = self
            .device
            .metal()
            .newComputePipelineStateWithFunction_error(&function)
            .map_err(|e| format!("{entry}: {e}"))?;

        Ok(Kernel { state, workgroup })
    }
}

/// A texture of `size` (one of an array's layers), `samples` a pixel, in the GPU's own memory
///
/// # Panics
///
/// When Metal does not make it (a size past the device's largest)
#[must_use]
pub fn texture(
    device: &ProtocolObject<dyn MTLDevice>,
    (format, kind, usage): (MTLPixelFormat, MTLTextureType, MTLTextureUsage),
    (width, height): (u32, u32),
    samples: u32,
) -> MetalTexture {
    let descriptor = MTLTextureDescriptor::new();

    descriptor.setTextureType(kind);
    descriptor.setPixelFormat(format);
    // SAFETY: a size and a sample count every Apple GPU takes (the frame's, 1 × 1, 1 or 4 samples)
    unsafe {
        descriptor.setWidth(width as usize);
        descriptor.setHeight(height as usize);
        descriptor.setSampleCount(samples as usize);
    }
    descriptor.setUsage(usage);
    descriptor.setStorageMode(MTLStorageMode::Private);
    device
        .newTextureWithDescriptor(&descriptor)
        .unwrap_or_else(|| panic!("a texture of {width} × {height}"))
}

/// What a group leaves empty is bound with: the samplers (the groups bind none) and an empty texture of each kind
pub struct Defaults {
    float: MetalTexture,
    uint: MetalTexture,
    float_array: MetalTexture,
    /// Linear, between the mipmaps of an image that has some (a model's)
    linear: Retained<ProtocolObject<dyn MTLSamplerState>>,
    /// Compared, nearer or as near: a depth map's (`Slot::Comparison`, the sun's map)
    compare: Retained<ProtocolObject<dyn MTLSamplerState>>,
    /// Of the nearest texel (`Slot::Nearest`)
    nearest: Retained<ProtocolObject<dyn MTLSamplerState>>,
}

impl Defaults {
    /// Made on `device`; none when Metal makes no sampler
    #[must_use]
    pub fn new(device: &ProtocolObject<dyn MTLDevice>) -> Option<Self> {
        let read = MTLTextureUsage::ShaderRead;
        let empty = |format, kind| texture(device, (format, kind, read), (1, 1), 1);
        let sampler = MTLSamplerDescriptor::new();

        sampler.setMinFilter(MTLSamplerMinMagFilter::Linear);
        sampler.setMagFilter(MTLSamplerMinMagFilter::Linear);
        // Between the mipmaps of an image that has some (a model's), as wgpu's models' sampler; one of a single level
        // read as before
        sampler.setMipFilter(MTLSamplerMipFilter::Linear);

        let linear = device.newSamplerStateWithDescriptor(&sampler)?;

        sampler.setMipFilter(MTLSamplerMipFilter::NotMipmapped);
        // The sun's map read as wgpu's backend compares it: linear, nearer or as near
        sampler.setCompareFunction(MTLCompareFunction::LessEqual);

        let compare = device.newSamplerStateWithDescriptor(&sampler)?;
        let nearest_sampler = MTLSamplerDescriptor::new();

        nearest_sampler.setMinFilter(MTLSamplerMinMagFilter::Nearest);
        nearest_sampler.setMagFilter(MTLSamplerMinMagFilter::Nearest);

        Some(Self {
            float: empty(COLOR, MTLTextureType::Type2D),
            uint: empty(MTLPixelFormat::RGBA8Uint, MTLTextureType::Type2D),
            float_array: empty(MTLPixelFormat::R32Float, MTLTextureType::Type2DArray),
            linear,
            compare,
            nearest: device.newSamplerStateWithDescriptor(&nearest_sampler)?,
        })
    }

    /// The sampler of a sampler's slot: compared, of the nearest texel, else linear
    #[must_use]
    pub fn sampler(&self, slot: Slot) -> &ProtocolObject<dyn MTLSamplerState> {
        match slot {
            Slot::Comparison(_) => &self.compare,
            Slot::Nearest(_) => &self.nearest,
            _ => &self.linear,
        }
    }

    /// The empty texture of a binding's kind
    #[must_use]
    pub fn texture(&self, kind: Option<&TextureKind>) -> &ProtocolObject<dyn MTLTexture> {
        match kind {
            Some(TextureKind::Uint) => &self.uint,
            Some(TextureKind::FloatArray) => &self.float_array,
            _ => &self.float,
        }
    }
}

/// The encoder of a render pass begun on `pass` in `commands`: wgpu's faces (counter-clockwise in front, none culled)
///
/// # Errors
///
/// When Metal begins no encoder
pub fn begin(
    commands: &ProtocolObject<dyn MTLCommandBuffer>,
    pass: &MTLRenderPassDescriptor,
) -> Result<Retained<ProtocolObject<dyn MTLRenderCommandEncoder>>, String> {
    let encoder = commands
        .renderCommandEncoderWithDescriptor(pass)
        .ok_or("a render encoder")?;

    encoder.setFrontFacingWinding(MTLWinding::CounterClockwise);
    encoder.setCullMode(MTLCullMode::None);

    Ok(encoder)
}

/// A render pass being recorded on Metal: its commands, its attachments, the encoder drawing into them, the memory's
/// objects its groups name, what empty bindings take, its size (the scissor's)
pub struct MetalPass<'a> {
    commands: Retained<ProtocolObject<dyn MTLCommandBuffer>>,
    pass: Retained<MTLRenderPassDescriptor>,
    encoder: Retained<ProtocolObject<dyn MTLRenderCommandEncoder>>,
    objects: &'a Objects,
    defaults: &'a Defaults,
    size: (u32, u32),
    /// The primitive the pipeline set draws
    primitive: objc2_metal::MTLPrimitiveType,
}

impl<'a> MetalPass<'a> {
    /// The pass `pass` begun in `commands`
    ///
    /// # Errors
    ///
    /// When Metal begins no encoder
    pub fn new(
        commands: &Retained<ProtocolObject<dyn MTLCommandBuffer>>,
        pass: Retained<MTLRenderPassDescriptor>,
        (objects, defaults): (&'a Objects, &'a Defaults),
        size: (u32, u32),
    ) -> Result<Self, String> {
        Ok(Self {
            encoder: begin(commands, &pass)?,
            commands: commands.clone(),
            pass,
            objects,
            defaults,
            size,
            primitive: objc2_metal::MTLPrimitiveType::Triangle,
        })
    }

    /// The pass ended
    pub fn end(self) {
        self.encoder.endEncoding();
    }
}

impl RenderPass<MetalPipelines> for MetalPass<'_> {
    fn set_pipeline(&mut self, pipeline: &Pipeline) {
        self.encoder.setRenderPipelineState(&pipeline.state);
        self.encoder.setDepthStencilState(Some(&pipeline.depth));
        self.encoder.setFrontFacingWinding(pipeline.winding);
        self.encoder.setCullMode(pipeline.cull);
        self.primitive = pipeline.primitive;
    }

    fn bind(&mut self, module: &Module, group: u32, bound: &Group<'_>) {
        bind(
            &self.encoder,
            (self.objects, self.defaults),
            (&module.translated, group),
            bound,
        );
    }

    fn vertex_buffer(&mut self, slot: u32, buffer: &Buffer, offset: u64) {
        let slot = u8::try_from(slot).unwrap_or_else(|_| unreachable!("a pipeline's few vertex buffers"));

        // SAFETY: a buffer at the slot the pipeline reads it from, the offset within it (the list's spans are its own)
        unsafe {
            self.encoder.setVertexBuffer_offset_atIndex(
                Some(self.objects.buffer(buffer)),
                offset as usize,
                vertex_buffer(slot) as usize,
            );
        }
    }

    fn draw_indexed(&mut self, (indices, short): (&Buffer, bool), (first, end): (u32, u32), (base, count): (u32, u32)) {
        // SAFETY: indices within the mesh's, instances as given
        unsafe {
            self.encoder
                .drawIndexedPrimitives_indexCount_indexType_indexBuffer_indexBufferOffset_instanceCount_baseVertex_baseInstance(
                    self.primitive,
                    (end - first) as usize,
                    if short { MTLIndexType::UInt16 } else { MTLIndexType::UInt32 },
                    self.objects.buffer(indices),
                    first as usize * if short { 2 } else { 4 },
                    count as usize,
                    0,
                    base as usize,
                );
        }
    }

    fn draw(&mut self, (first, end): (u32, u32), count: u32) {
        // SAFETY: the instances bound, each the vertices given
        unsafe {
            self.encoder.drawPrimitives_vertexStart_vertexCount_instanceCount(
                self.primitive,
                first as usize,
                (end - first) as usize,
                count as usize,
            );
        }
    }

    fn stencil_reference(&mut self, reference: u32) {
        self.encoder.setStencilReferenceValue(reference);
    }

    fn clear_stencil(&mut self) -> Result<(), String> {
        self.encoder.endEncoding();

        // SAFETY: attachment 0, which the pass has
        let color = unsafe { self.pass.colorAttachments().objectAtIndexedSubscript(0) };

        color.setLoadAction(MTLLoadAction::Load);
        self.pass.depthAttachment().setLoadAction(MTLLoadAction::Load);
        self.pass.stencilAttachment().setLoadAction(MTLLoadAction::Clear);
        self.encoder = begin(&self.commands, &self.pass)?;

        Ok(())
    }

    fn scissor(&mut self, rect: Option<[u32; 4]>) {
        let [x, y, width, height] = crate::encode::scissor_within(rect, self.size);

        self.encoder.setScissorRect(MTLScissorRect {
            x: x as usize,
            y: y as usize,
            width: width as usize,
            height: height as usize,
        });
    }
}

/// `bound` bound as `group` of the module `translated` at its slots: its uniforms at binding 0 (at its offset), another
/// buffer of the group by its number after (an effect's layers), its textures, an empty one of the binding's kind
/// where it leaves one empty, the samplers of the slots' kinds
pub fn bind(
    encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
    (objects, defaults): (&Objects, &Defaults),
    (translated, group): (&Translated, u32),
    bound: &Group<'_>,
) {
    for (&(_, binding), &slot) in translated.slots.range((group, 0)..(group + 1, 0)) {
        match slot {
            Slot::Buffer(at) => {
                let Some((buffer, offset)) = bound_buffer(objects, bound, binding) else {
                    continue;
                };

                // SAFETY: the group's uniforms (its slot at `offset`), as large as the module reads them
                unsafe {
                    encoder.setVertexBuffer_offset_atIndex(Some(buffer), offset, usize::from(at));
                    encoder.setFragmentBuffer_offset_atIndex(Some(buffer), offset, usize::from(at));
                }
            }
            Slot::Texture(at) => {
                // The object of binding `i + 1` at `i` (`Group::objects`); a texture at binding 0 the group does not
                // bind (the 3D tiles' splats' data, declared beside their meshes' image): an empty one
                let texture = bound_texture((objects, defaults), (translated, group), bound, binding);

                // SAFETY: a texture of the kind the binding reads
                unsafe {
                    encoder.setVertexTexture_atIndex(Some(texture), usize::from(at));
                    encoder.setFragmentTexture_atIndex(Some(texture), usize::from(at));
                }
            }
            Slot::Sampler(at) | Slot::Comparison(at) | Slot::Nearest(at) => {
                let sampler = defaults.sampler(slot);

                // SAFETY: a sampler at a sampler slot, compared where the module compares
                unsafe {
                    encoder.setVertexSamplerState_atIndex(Some(sampler), usize::from(at));
                    encoder.setFragmentSamplerState_atIndex(Some(sampler), usize::from(at));
                }
            }
        }
    }
}

/// A compute pass being recorded on Metal: its encoder, the memory's objects its groups name, what empty bindings take,
/// the kernel set's workgroup, and the sizes of the runtime-sized arrays its module reads the length of (the buffers
/// bound at them, in the order of `Translated::runtime_arrays`) with the slot they are given at
pub struct MetalCompute<'a> {
    encoder: Retained<ProtocolObject<dyn MTLComputeCommandEncoder>>,
    objects: &'a Objects,
    defaults: &'a Defaults,
    workgroup: [u32; 3],
    sizes: Vec<u32>,
    sizes_slot: Option<u8>,
}

impl ComputePass<MetalPipelines> for MetalCompute<'_> {
    fn set_kernel(&mut self, kernel: &Kernel) {
        self.encoder.setComputePipelineState(&kernel.state);
        self.workgroup = kernel.workgroup;
        self.sizes.clear();
        self.sizes_slot = None;
    }

    /// Binds `bound` at its slots as `bind` does for a draw, and keeps the bytes of the buffers it binds at the
    /// runtime-sized arrays the module reads the length of (0 where it binds none)
    fn bind(&mut self, module: &Module, group: u32, bound: &Group<'_>) {
        let translated = &module.translated;

        for (&(_, binding), &slot) in translated.slots.range((group, 0)..(group + 1, 0)) {
            match slot {
                Slot::Buffer(at) => {
                    let Some((buffer, offset)) = bound_buffer(self.objects, bound, binding) else {
                        continue;
                    };

                    // SAFETY: the group's buffer at its slot, as large as the kernel reads it
                    unsafe {
                        self.encoder
                            .setBuffer_offset_atIndex(Some(buffer), offset, usize::from(at));
                    }
                }
                Slot::Texture(at) => {
                    let texture = bound_texture((self.objects, self.defaults), (translated, group), bound, binding);

                    // SAFETY: a texture of the kind the binding reads
                    unsafe {
                        self.encoder.setTexture_atIndex(Some(texture), usize::from(at));
                    }
                }
                Slot::Sampler(at) | Slot::Comparison(at) | Slot::Nearest(at) => {
                    // SAFETY: a sampler at a sampler slot
                    unsafe {
                        self.encoder
                            .setSamplerState_atIndex(Some(self.defaults.sampler(slot)), usize::from(at));
                    }
                }
            }
        }
        if translated.runtime_arrays.is_empty() {
            return;
        }

        self.sizes.resize(translated.runtime_arrays.len(), 0);
        self.sizes_slot = Some(translated.sizes);
        for (size, &(array_group, binding)) in self.sizes.iter_mut().zip(&translated.runtime_arrays) {
            if array_group == group {
                *size = bound_buffer(self.objects, bound, binding)
                    .map_or(0, |(buffer, _)| u32::try_from(buffer.length()).unwrap_or(u32::MAX));
            }
        }
    }

    fn dispatch(&mut self, [x, y, z]: [u32; 3]) {
        if let Some(slot) = self.sizes_slot {
            // SAFETY: the sizes' bytes (four a size), copied by Metal as the dispatch is encoded
            unsafe {
                self.encoder.setBytes_length_atIndex(
                    std::ptr::NonNull::new(self.sizes.as_ptr().cast_mut().cast()).expect("a slice's pointer"),
                    size_of_val(self.sizes.as_slice()),
                    usize::from(slot),
                );
            }
        }

        let [width, height, depth] = self.workgroup;

        // Serial dispatches: each sees the writes of the one before (a sort's clear, count, scan, place)
        self.encoder.dispatchThreadgroups_threadsPerThreadgroup(
            MTLSize {
                width: x as usize,
                height: y as usize,
                depth: z as usize,
            },
            MTLSize {
                width: width as usize,
                height: height as usize,
                depth: depth as usize,
            },
        );
    }
}

/// The buffer `bound` binds at `binding` and the offset it is read from: its uniforms at 0 (at its offset), its other
/// buffers by their number after; none where it binds none
fn bound_buffer<'o>(
    objects: &'o Objects,
    bound: &Group<'_>,
    binding: u32,
) -> Option<(&'o ProtocolObject<dyn MTLBuffer>, usize)> {
    if binding == 0 {
        let uniforms = bound.uniforms?;

        return Some((objects.buffer(uniforms), bound.offset.unwrap_or(0) as usize));
    }

    bound
        .objects
        .get(binding as usize - 1)
        .copied()
        .flatten()
        .and_then(|o| objects.buffer_of(o))
        .map(|buffer| (buffer, 0))
}

/// The texture `bound` binds at `binding` (its object `binding - 1`), or an empty one of the binding's kind
fn bound_texture<'o>(
    (objects, defaults): (&'o Objects, &'o Defaults),
    (translated, group): (&Translated, u32),
    bound: &Group<'_>,
    binding: u32,
) -> &'o ProtocolObject<dyn MTLTexture> {
    (binding as usize)
        .checked_sub(1)
        .and_then(|i| bound.objects.get(i).copied().flatten())
        .and_then(|o| objects.texture(o))
        .unwrap_or_else(|| defaults.texture(translated.textures.get(&(group, binding))))
}

/// The frame's pass: its samples resolved into `resolved`, cleared to `clear` (RGBA 0 to 1), its depth to 1 and
/// kept (a stencil cleared mid-frame begins another pass on them, `Frame::stencil`), its stencil cleared
#[must_use]
pub fn frame_pass(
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

/// A pass into a target of the memory: its colors cleared transparent and its depth (if any) to 1, kept for a later
/// pass to read (its depth not when `depth_kept` is false: a layer's off the frame, tested in the pass alone, what is
/// read after packed in its colors), its stencil cleared
#[must_use]
pub fn target_pass(
    (colors, layer, (load, keep)): (&[&ProtocolObject<dyn MTLTexture>], u32, (bool, bool)),
    depth: Option<(&ProtocolObject<dyn MTLTexture>, crate::encode::DepthOps)>,
) -> Retained<MTLRenderPassDescriptor> {
    let pass = MTLRenderPassDescriptor::new();

    for (index, color) in colors.iter().enumerate() {
        // SAFETY: an attachment within the eight every render pass has (two at most in a target of the memory)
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
        // Kept for a pass after, else let go (no store to memory on a tiled GPU)
        attachment.setStoreAction(if keep {
            MTLStoreAction::Store
        } else {
            MTLStoreAction::DontCare
        });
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

/// A command buffer of Metal's, its passes begun on it
pub struct MetalCommands<'e> {
    pub(super) commands: Retained<ProtocolObject<dyn MTLCommandBuffer>>,
    memory: &'e Memory,
    defaults: &'e Defaults,
    /// What the frame's own pass draws into; None for commands that are not a frame's
    pub(super) frame: Option<Frame<'e>>,
}

impl<'e> MetalCommands<'e> {
    /// The passes of `commands`, their targets in `memory`, what a group leaves empty bound with `defaults`
    pub(super) const fn new(
        commands: Retained<ProtocolObject<dyn MTLCommandBuffer>>,
        (memory, defaults): (&'e Memory, &'e Defaults),
    ) -> Self {
        Self {
            commands,
            memory,
            defaults,
            frame: None,
        }
    }

    /// The same, a `frame`'s
    pub(super) fn of_frame(self, frame: Frame<'e>) -> Self {
        Self {
            frame: Some(frame),
            ..self
        }
    }

    /// The pass `pass` into a target of `size`, drawn by `draw` then ended
    fn draw<R>(
        &self,
        pass: Retained<MTLRenderPassDescriptor>,
        size: (u32, u32),
        draw: impl for<'p> FnOnce(&mut MetalPass<'p>) -> R,
    ) -> Result<R, String> {
        let objects = self.memory.objects();
        let mut encoder = MetalPass::new(&self.commands, pass, (&objects, self.defaults), size)?;
        let drawn = draw(&mut encoder);

        encoder.end();

        Ok(drawn)
    }
}

impl MetalCommands<'_> {
    /// Makes the mipmaps of `layers` of each of `colors` from their first level (the pages composed this frame), with
    /// one blit encoder, through a view of each layer alone: `generateMipmaps` on the array would make every layer's
    fn make_mips(&self, colors: &[&ProtocolObject<dyn MTLTexture>], layers: &[u32]) -> Result<(), String> {
        let mipmapped = colors
            .iter()
            .filter(|color| color.mipmapLevelCount() > 1)
            .collect::<Vec<_>>();

        if mipmapped.is_empty() {
            return Ok(());
        }

        let blit = self.commands.blitCommandEncoder().ok_or("a blit encoder")?;

        for (color, &layer) in mipmapped
            .iter()
            .flat_map(|color| layers.iter().map(move |layer| (color, layer)))
        {
            // SAFETY: all of the texture's levels, one of its slices (a layer drawn this frame, within its array)
            let view = unsafe {
                color.newTextureViewWithPixelFormat_textureType_levels_slices(
                    color.pixelFormat(),
                    MTLTextureType::Type2D,
                    NSRange::new(0, color.mipmapLevelCount()),
                    NSRange::new(layer as usize, 1),
                )
            }
            .ok_or("a view of a page's layer")?;

            blit.generateMipmapsForTexture(&view);
        }
        blit.endEncoding();

        Ok(())
    }
}

/// What a frame's pass answers without one
const NOT_A_FRAME: &str = "commands that are not a frame's";

impl Commands<MetalPipelines> for MetalCommands<'_> {
    type Pass<'p> = MetalPass<'p>;
    type Compute<'p> = MetalCompute<'p>;

    fn pass<R>(
        &mut self,
        into: &PassInto<'_>,
        draw: impl for<'p> FnOnce(&mut MetalPass<'p>) -> R,
    ) -> Result<R, String> {
        let objects = self.memory.objects();
        let texture = |image: &Image| {
            objects
                .texture(image.object())
                .ok_or_else(|| "a pass's target gone".to_owned())
        };
        let colors = into
            .colors
            .iter()
            .map(|&image| texture(image))
            .collect::<Result<Vec<_>, _>>()?;
        let depth = into
            .depth
            .map(|(image, ops)| texture(image).map(|depth| (depth, ops)))
            .transpose()?;
        let size = colors
            .first()
            .copied()
            .or(depth.map(|(depth, _)| depth))
            .map_or((1, 1), |texture| (texture.width() as u32, texture.height() as u32));
        let pass = target_pass((&colors, into.layer, (into.load, into.keep_colors)), depth);
        let drawn = self.draw(pass, size, |pass| {
            if let Some([x, y, width, height]) = into.viewport {
                pass.encoder.setViewport(MTLViewport {
                    originX: f64::from(x),
                    originY: f64::from(y),
                    width: f64::from(width),
                    height: f64::from(height),
                    znear: 0.0,
                    zfar: 1.0,
                });
            }

            draw(pass)
        })?;

        if !into.mips.is_empty() {
            self.make_mips(&colors, into.mips)?;
        }

        Ok(drawn)
    }

    /// The samples and the depth are always kept: clearing the stencil begins the pass again on them. A part's time is
    /// not measured: Metal's frames are timed whole
    fn frame_pass<R>(
        &mut self,
        clear: Option<[f64; 4]>,
        _timed: Option<TimedPart>,
        draw: impl for<'p> FnOnce(&mut MetalPass<'p>) -> R,
    ) -> Result<R, String> {
        let frame = self.frame.as_ref().ok_or(NOT_A_FRAME)?;
        let pass = frame_pass((frame.samples, &frame.picture, frame.depth), clear.unwrap_or_default());

        if clear.is_none() {
            // SAFETY: attachment 0, which every render pass has
            let colors = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };

            colors.setLoadAction(MTLLoadAction::Load);
            pass.depthAttachment().setLoadAction(MTLLoadAction::Load);
        }

        self.draw(pass, frame.size, draw)
    }

    fn frame_into(&mut self, picture: &Image) -> Result<(), String> {
        let frame = self.frame.as_mut().ok_or(NOT_A_FRAME)?;

        frame.picture = self
            .memory
            .objects()
            .texture(picture.object())
            .map(Retained::from)
            .ok_or("the frame's picture gone")?;

        Ok(())
    }

    fn output_pass<R>(&mut self, draw: impl for<'p> FnOnce(&mut MetalPass<'p>) -> R) -> Result<R, String> {
        let frame = self.frame.as_ref().ok_or(NOT_A_FRAME)?;
        let pass = target_pass((&[&*frame.output], 0, (false, true)), None);

        self.draw(pass, frame.size, draw)
    }

    fn compute<R>(&mut self, dispatch: impl for<'p> FnOnce(&mut MetalCompute<'p>) -> R) -> Result<R, String> {
        let objects = self.memory.objects();
        let mut pass = MetalCompute {
            encoder: self.commands.computeCommandEncoder().ok_or("a compute encoder")?,
            objects: &objects,
            defaults: self.defaults,
            workgroup: [1; 3],
            sizes: Vec::new(),
            sizes_slot: None,
        };
        let dispatched = dispatch(&mut pass);

        pass.encoder.endEncoding();

        Ok(dispatched)
    }
}
