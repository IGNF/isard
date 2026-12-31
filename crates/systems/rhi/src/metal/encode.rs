//! The render and compute passes' commands (`encode::RenderPass`, `encode::ComputePass`) and the pipelines
//! (`encode::Pipelines`) on Metal: a module translated by naga and compiled, a step's pipeline made from its description
//! (`metal::pipeline`), a kernel's from its entry point, each group's objects bound at the slots the translation gave
//! (`metal::shaders`), the samplers and the empty textures where a group leaves a binding empty (`Defaults`). A stencil
//! is cleared mid-pass by drawing over it, as wgpu's backend does: Metal clears an attachment only as a pass begins, and
//! a pass begun again would need the colors and the depth stored, which most passes let go.
//!
//! Systems level, Metal's side: it knows no layer, no material and no pass of the frame.

use super::device::Device;
use super::frame::Frame;
use super::memory::{Memory, MetalTexture, Objects, pixel_format};
use super::pipeline::{Pipeline, pipeline};
use super::shaders::{Slot, Translated, translate, vertex_buffer};
use crate::encode::{Attachments, ColorFormat, Commands, ComputePass, PassInto, Pipelines, RenderPass, TimedPart};
use crate::memory::{Buffer, Group, Image, Wrap};
use crate::pipeline::{Blend, Compare, STENCIL_CLEAR, Stencil, Step, Topology, Vertices, Winding};
use crate::reflect::{Dimension, Sample};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::{NSRange, NSString};
use objc2_metal::{
    MTLBlitCommandEncoder, MTLBuffer, MTLClearColor, MTLCommandBuffer, MTLCommandEncoder, MTLCompareFunction,
    MTLComputeCommandEncoder, MTLComputePipelineState, MTLCullMode, MTLDevice, MTLIndexType, MTLLibrary, MTLLoadAction,
    MTLPixelFormat, MTLRenderCommandEncoder, MTLRenderPassDescriptor, MTLSamplerAddressMode, MTLSamplerDescriptor,
    MTLSamplerMinMagFilter, MTLSamplerMipFilter, MTLSamplerState, MTLScissorRect, MTLSize, MTLStorageMode,
    MTLStoreAction, MTLTexture, MTLTextureDescriptor, MTLTextureType, MTLTextureUsage, MTLViewport, MTLWinding,
};
use std::cell::{OnceCell, RefCell};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::rc::Rc;

/// The color attachments every render pass has at most
const COLOR_ATTACHMENTS: usize = 8;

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
    device: Device,
    /// The frame's colors' format (`ColorFormat::Frame`): a headless frame's `COLOR`, a window's BGRA8
    pub(super) frame: MTLPixelFormat,
    /// The pipelines setting a pass's stencil to 0, by the formats and the samples of its attachments
    stencil_clears: RefCell<Vec<StencilClear>>,
}

/// The pipeline setting to 0 the stencil of a pass whose colors are of these formats, of these samples a pixel
type StencilClear = (Vec<MTLPixelFormat>, usize, Rc<Pipeline>);

impl MetalPipelines {
    /// The pipelines on `device`, the frame's colors in `frame`
    #[must_use]
    pub const fn new(device: Device, frame: MTLPixelFormat) -> Self {
        Self {
            device,
            frame,
            stencil_clears: RefCell::new(Vec::new()),
        }
    }

    /// The pipeline setting to 0 the stencil of a pass into colors of the formats `colors`, `samples` a pixel, its
    /// colors and depth left as they are: made the first time such a pass clears its stencil
    fn stencil_clear(&self, colors: Vec<MTLPixelFormat>, samples: usize) -> Result<Rc<Pipeline>, String> {
        let mut made = self.stencil_clears.borrow_mut();

        if let Some((.., pipeline)) = made.iter().find(|(c, s, _)| *c == colors && *s == samples) {
            return Ok(pipeline.clone());
        }

        let translated = translate(STENCIL_CLEAR, &[])?;
        let library = self.device.library(&translated.source)?;
        let screen = Vertices {
            buffers: &[],
            topology: Topology::Triangles,
            front: Winding::Counterclockwise,
            cull: false,
        };
        let clear = Step {
            vertex: "vertex",
            fragment: "fragment",
            depth_write: false,
            compare: Compare::Always,
            stencil: Stencil::Clear,
            colors: false,
            blend: Blend::Replace,
        };
        let pipeline = Rc::new(pipeline(
            &self.device,
            &library,
            &translated,
            (screen, (samples, &colors), true),
            &clear,
        )?);

        made.push((colors, samples, pipeline.clone()));

        Ok(pipeline)
    }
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

/// A texture of `size` (one of an array's layers), `samples` a pixel, kept as `storage` says: in the GPU's own memory,
/// or in its tiles' alone
///
/// # Panics
///
/// When Metal does not make it (a size past the device's largest)
#[must_use]
pub fn texture(
    device: &ProtocolObject<dyn MTLDevice>,
    (format, kind, usage): (MTLPixelFormat, MTLTextureType, MTLTextureUsage),
    (width, height): (u32, u32),
    (samples, storage): (u32, MTLStorageMode),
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
    descriptor.setStorageMode(storage);
    device
        .newTextureWithDescriptor(&descriptor)
        .unwrap_or_else(|| panic!("a texture of {width} × {height}"))
}

/// Metal's name of a wrap
const fn address_mode(wrap: Wrap) -> MTLSamplerAddressMode {
    match wrap {
        Wrap::Clamp => MTLSamplerAddressMode::ClampToEdge,
        Wrap::Repeat => MTLSamplerAddressMode::Repeat,
        Wrap::Mirror => MTLSamplerAddressMode::MirrorRepeat,
    }
}

/// What a group leaves empty is bound with: the samplers (the groups bind none) and an empty texture of each kind
pub struct Defaults {
    device: Retained<ProtocolObject<dyn MTLDevice>>,
    /// An empty texture by what it holds, then by its dimension (`texture`), each made the first time a group leaves
    /// such a binding empty
    textures: [[OnceCell<MetalTexture>; 6]; 4],
    /// Linear, between the mipmaps of an image that has some (a model's), by the number of its wrap along u, then
    /// along v
    linear: [[Retained<ProtocolObject<dyn MTLSamplerState>>; 3]; 3],
    /// Compared, nearer or as near: a depth map's (`Slot::Comparison`, the sun's map)
    compare: Retained<ProtocolObject<dyn MTLSamplerState>>,
    /// Of the nearest texel (`Slot::Nearest`)
    nearest: Retained<ProtocolObject<dyn MTLSamplerState>>,
}

impl Defaults {
    /// Made on `device`; none when Metal makes no sampler
    #[must_use]
    pub fn new(device: &Retained<ProtocolObject<dyn MTLDevice>>) -> Option<Self> {
        let sampler = MTLSamplerDescriptor::new();

        sampler.setMinFilter(MTLSamplerMinMagFilter::Linear);
        sampler.setMagFilter(MTLSamplerMinMagFilter::Linear);

        let linear = |u: Wrap, v: Wrap| {
            let sampler = MTLSamplerDescriptor::new();

            sampler.setMinFilter(MTLSamplerMinMagFilter::Linear);
            sampler.setMagFilter(MTLSamplerMinMagFilter::Linear);
            sampler.setMipFilter(MTLSamplerMipFilter::Linear);
            sampler.setSAddressMode(address_mode(u));
            sampler.setTAddressMode(address_mode(v));

            device.newSamplerStateWithDescriptor(&sampler)
        };
        let row = |u: Wrap| {
            let [clamp, repeat, mirror] = Wrap::ALL.map(|v| linear(u, v));

            Some([clamp?, repeat?, mirror?])
        };
        let [clamp, repeat, mirror] = Wrap::ALL.map(row);

        // The sun's map read as wgpu's backend compares it: linear, nearer or as near
        sampler.setCompareFunction(MTLCompareFunction::LessEqual);

        let compare = device.newSamplerStateWithDescriptor(&sampler)?;
        let nearest_sampler = MTLSamplerDescriptor::new();

        nearest_sampler.setMinFilter(MTLSamplerMinMagFilter::Nearest);
        nearest_sampler.setMagFilter(MTLSamplerMinMagFilter::Nearest);

        Some(Self {
            device: device.clone(),
            textures: Default::default(),
            linear: [clamp?, repeat?, mirror?],
            compare,
            nearest: device.newSamplerStateWithDescriptor(&nearest_sampler)?,
        })
    }

    /// The sampler of a sampler's slot: compared, of the nearest texel, else linear, wrapping as its group says
    #[must_use]
    pub fn sampler(&self, slot: Slot, [u, v]: [Wrap; 2]) -> &ProtocolObject<dyn MTLSamplerState> {
        match slot {
            Slot::Comparison(_) => &self.compare,
            Slot::Nearest(_) => &self.nearest,
            _ => &self.linear[u.number() as usize][v.number() as usize],
        }
    }

    /// The empty texture (one texel) of what a binding reads
    #[must_use]
    pub fn texture(&self, (sample, dimension): (Sample, Dimension)) -> &ProtocolObject<dyn MTLTexture> {
        let (row, format) = match sample {
            Sample::Float { .. } => (0, COLOR),
            Sample::Uint => (1, MTLPixelFormat::RGBA8Uint),
            Sample::Sint => (2, MTLPixelFormat::RGBA8Sint),
            Sample::Depth => (3, MTLPixelFormat::Depth32Float),
        };
        let (column, kind) = match dimension {
            Dimension::D1 => (0, MTLTextureType::Type1D),
            Dimension::D2 => (1, MTLTextureType::Type2D),
            Dimension::D2Array => (2, MTLTextureType::Type2DArray),
            Dimension::D3 => (3, MTLTextureType::Type3D),
            Dimension::Cube => (4, MTLTextureType::TypeCube),
            Dimension::CubeArray => (5, MTLTextureType::TypeCubeArray),
        };

        self.textures[row][column]
            .get_or_init(|| {
                let empty = (format, kind, MTLTextureUsage::ShaderRead);

                texture(&self.device, empty, (1, 1), (1, MTLStorageMode::Private))
            })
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

/// A render pass being recorded on Metal: its attachments, the encoder drawing into them, the pipelines (the one
/// clearing its stencil), the memory's objects its groups name, what empty bindings take, its size (the scissor's), and
/// the sizes of the runtime-sized arrays the module bound reads the length of (`array_sizes`)
pub struct MetalPass<'a> {
    pass: Retained<MTLRenderPassDescriptor>,
    pipelines: &'a MetalPipelines,
    encoder: Retained<ProtocolObject<dyn MTLRenderCommandEncoder>>,
    objects: &'a Objects,
    defaults: &'a Defaults,
    size: (u32, u32),
    /// The primitive the pipeline set draws
    primitive: objc2_metal::MTLPrimitiveType,
    sizes: Vec<u32>,
}

impl<'a> MetalPass<'a> {
    /// The pass `pass` begun in `commands`
    ///
    /// # Errors
    ///
    /// When Metal begins no encoder
    pub fn new(
        commands: &ProtocolObject<dyn MTLCommandBuffer>,
        pass: Retained<MTLRenderPassDescriptor>,
        (pipelines, objects, defaults): (&'a MetalPipelines, &'a Objects, &'a Defaults),
        size: (u32, u32),
    ) -> Result<Self, String> {
        Ok(Self {
            encoder: begin(commands, &pass)?,
            pass,
            pipelines,
            objects,
            defaults,
            size,
            primitive: objc2_metal::MTLPrimitiveType::Triangle,
            sizes: Vec::new(),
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
        self.sizes.clear();
    }

    fn bind(&mut self, module: &Module, group: u32, bound: &Group<'_>) {
        bind(
            &self.encoder,
            (self.objects, self.defaults),
            (&module.translated, group),
            bound,
        );
        if !module.translated.runtime_arrays.is_empty() {
            array_sizes(&mut self.sizes, self.objects, (&module.translated, group), bound);

            let (bytes, length) = size_bytes(&self.sizes);
            let slot = usize::from(module.translated.sizes);

            // SAFETY: the sizes' bytes, copied by Metal as the command is encoded, at the slot the translation gave them
            unsafe {
                self.encoder.setVertexBytes_length_atIndex(bytes, length, slot);
                self.encoder.setFragmentBytes_length_atIndex(bytes, length, slot);
            }
        }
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
        let attached: Vec<Retained<ProtocolObject<dyn MTLTexture>>> = (0..COLOR_ATTACHMENTS)
            // SAFETY: an attachment within the eight every render pass has
            .map_while(|index| unsafe { self.pass.colorAttachments().objectAtIndexedSubscript(index) }.texture())
            .collect();
        let samples = attached.first().map_or(1, |color| color.sampleCount());
        let formats = attached.iter().map(|color| color.pixelFormat()).collect();
        let clear = self.pipelines.stencil_clear(formats, samples)?;

        self.set_pipeline(&clear);
        self.draw((0, 3), 1);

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
                let sampler = defaults.sampler(slot, bound.wrap);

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
/// the kernel set's workgroup, and the sizes of the runtime-sized arrays its module reads the length of (`array_sizes`)
/// with the slot they are given at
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
                            .setSamplerState_atIndex(Some(self.defaults.sampler(slot, bound.wrap)), usize::from(at));
                    }
                }
            }
        }
        if translated.runtime_arrays.is_empty() {
            return;
        }

        self.sizes_slot = Some(translated.sizes);
        array_sizes(&mut self.sizes, self.objects, (translated, group), bound);
    }

    fn dispatch(&mut self, [x, y, z]: [u32; 3]) {
        if let Some(slot) = self.sizes_slot {
            let (bytes, length) = size_bytes(&self.sizes);

            // SAFETY: the sizes' bytes, copied by Metal as the dispatch is encoded
            unsafe {
                self.encoder.setBytes_length_atIndex(bytes, length, usize::from(slot));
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

/// Keeps in `sizes` the bytes of the buffers `bound` binds, as `group`, at the runtime-sized arrays the module
/// `translated` reads the length of (0 where none is bound), in the order of `Translated::runtime_arrays`
fn array_sizes(sizes: &mut Vec<u32>, objects: &Objects, (translated, group): (&Translated, u32), bound: &Group<'_>) {
    sizes.resize(translated.runtime_arrays.len(), 0);
    for (size, &(array_group, binding)) in sizes.iter_mut().zip(&translated.runtime_arrays) {
        if array_group == group {
            *size = bound_buffer(objects, bound, binding)
                .map_or(0, |(buffer, _)| u32::try_from(buffer.length()).unwrap_or(u32::MAX));
        }
    }
}

/// Where the bytes of `sizes` start and how many they are, as Metal copies them
const fn size_bytes(sizes: &[u32]) -> (NonNull<c_void>, usize) {
    (NonNull::from_ref(sizes).cast(), size_of_val(sizes))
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
        .unwrap_or_else(|| {
            let kind = translated.textures.get(&(group, binding));

            defaults.texture(*kind.unwrap_or_else(|| unreachable!("a texture's slot is a texture binding's")))
        })
}

/// The frame's pass: its samples resolved into `picture` (without samples, one a pixel, `picture` drawn into itself), cleared to `clear` (RGBA 0 to 1) and its depth to 1, or both
/// kept from the frame's pass before (None); stored after it when `kept`, for the frame's next pass, else let go: a GPU
/// drawing by tiles then writes only the picture to memory. Its stencil always cleared
#[must_use]
pub fn frame_pass(
    (samples, picture, depth): (Option<&MetalTexture>, &MetalTexture, &MetalTexture),
    clear: Option<[f64; 4]>,
    kept: bool,
) -> Retained<MTLRenderPassDescriptor> {
    let load = clear.map_or(MTLLoadAction::Load, |_| MTLLoadAction::Clear);
    let [red, green, blue, alpha] = clear.unwrap_or_default();
    let pass = MTLRenderPassDescriptor::new();
    // SAFETY: attachment 0, which every render pass has
    let attachment = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };

    attachment.setTexture(Some(samples.unwrap_or(picture)));
    attachment.setResolveTexture(samples.map(|_| &**picture));
    attachment.setLoadAction(load);
    attachment.setStoreAction(match (samples, kept) {
        (None, _) => MTLStoreAction::Store,
        (Some(_), true) => MTLStoreAction::StoreAndMultisampleResolve,
        (Some(_), false) => MTLStoreAction::MultisampleResolve,
    });
    attachment.setClearColor(MTLClearColor {
        red,
        green,
        blue,
        alpha,
    });

    let depth_attachment = pass.depthAttachment();

    depth_attachment.setTexture(Some(depth));
    depth_attachment.setLoadAction(load);
    depth_attachment.setClearDepth(1.0);
    depth_attachment.setStoreAction(if kept {
        MTLStoreAction::Store
    } else {
        MTLStoreAction::DontCare
    });

    let stencil_attachment = pass.stencilAttachment();

    stencil_attachment.setTexture(Some(depth));
    stencil_attachment.setLoadAction(MTLLoadAction::Clear);
    stencil_attachment.setClearStencil(0);
    stencil_attachment.setStoreAction(MTLStoreAction::DontCare);

    pass
}

/// A pass into a target of the memory: its colors cleared transparent and its depth (if any) to 1, kept for a later
/// pass to read (its depth not when `DepthOps::keep` is false: a layer's off the frame, tested in the pass alone, what is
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
    pipelines: &'e MetalPipelines,
    defaults: &'e Defaults,
    /// What the frame's own pass draws into; None for commands that are not a frame's
    pub(super) frame: Option<Frame<'e>>,
}

impl<'e> MetalCommands<'e> {
    /// The passes of `commands`, their targets in `memory`, what a group leaves empty bound with `defaults`
    pub(super) const fn new(
        commands: Retained<ProtocolObject<dyn MTLCommandBuffer>>,
        (memory, pipelines, defaults): (&'e Memory, &'e MetalPipelines, &'e Defaults),
    ) -> Self {
        Self {
            commands,
            memory,
            pipelines,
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
        let mut encoder = MetalPass::new(&self.commands, pass, (self.pipelines, &objects, self.defaults), size)?;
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

    /// A part's time is not measured: Metal's frames are timed whole
    fn frame_pass<R>(
        &mut self,
        clear: Option<[f64; 4]>,
        timed: Option<TimedPart>,
        draw: impl for<'p> FnOnce(&mut MetalPass<'p>) -> R,
    ) -> Result<R, String> {
        let frame = self.frame.as_mut().ok_or(NOT_A_FRAME)?;

        if frame.whole && clear.is_none() {
            return Err("a second pass of a frame drawn in one".to_owned());
        }
        frame.whole = timed.is_none();

        // Another pass follows, or this one goes on from the one before
        let kept = timed.is_some() || clear.is_none();
        let drawn_into = frame.textures.drawn_into(kept);
        let attachments = (drawn_into.samples.as_ref(), &frame.picture, &drawn_into.depth);
        let pass = frame_pass(attachments, clear, kept);
        let size = frame.size;

        self.draw(pass, size, draw)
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
