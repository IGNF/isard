//! A frame on Metal: its textures, the views' uniforms of its nodes, each node's pass begun on Metal
//! (`isard_rhi::metal::encode::MetalPass`) and its lists encoded by the renderer's walk, the one every backend takes
//! (`isard_graphic_engine::renderer::encode`); then the page's effects, the compute kernels' dispatches, the picking
//! pass and the GPU's timing, which still live here until the renderer's frame function drives them (slice 5 of the
//! migration, `docs/contribute/target.md`). Nothing of wgpu.

use isard_core::draw::{effect, effect::EffectDraw};
use isard_core::pick::Block;
use isard_core::view::camera::View;
use isard_graphic_engine::renderer::compute::{DispatchList, Dispatched, Kernel, WORKGROUP};
use isard_graphic_engine::renderer::draw::{DrawList, Pass, Resources};
use isard_graphic_engine::renderer::encode::{self, Encoding, MaterialPipelines, NodeViews, StencilUse, encode_list};
use isard_graphic_engine::renderer::graph::{Drawn, Listed as FrameList, Part};
use isard_graphic_engine::renderer::view::{Clip, NO_CLIP, ViewUniforms, cuts};
use isard_graphic_engine::shaders::Shader;
use isard_rhi::memory::{Buffer, Gpu, Group, Image, Object, TargetFormat};
use isard_rhi::metal::device::Device;
use isard_rhi::metal::encode::{COLOR, Defaults, MetalPass, MetalPipelines, bind, texture};
use isard_rhi::metal::memory::{Memory, MetalTexture, Objects};
use isard_rhi::metal::pipeline::{DEPTH, Pipeline, pipeline};
use isard_rhi::metal::shaders::{Slot, Translated, translate};
use isard_rhi::pipeline::{Topology, Vertices, Winding};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBlitCommandEncoder, MTLBuffer, MTLClearColor, MTLCommandBuffer, MTLCommandBufferStatus, MTLCommandEncoder,
    MTLCommandQueue, MTLComputeCommandEncoder, MTLComputePipelineState, MTLDevice, MTLDrawable, MTLLibrary,
    MTLLoadAction, MTLOrigin, MTLPixelFormat, MTLRenderCommandEncoder, MTLRenderPassDescriptor, MTLResourceOptions,
    MTLSize, MTLStoreAction, MTLTexture, MTLTextureType, MTLTextureUsage,
};
use std::cell::RefCell;

/// Samples a pixel of the frame (`isard-wgpu`'s antialiased frame)
const SAMPLES: u32 = 4;

/// The frame's copy into a window's drawable (`Renderer::present`): the copy translated, its pipeline, the view's and the
/// effect's uniforms it binds
type Presenting = (Translated, Pipeline, (Buffer, Buffer));

/// A list and what its handles name, as a pass draws them
type Listed<'a> = (&'a DrawList, &'a dyn Resources);

/// Samples a pixel of a pass's attachments: its target's one, the frame's `SAMPLES`
const fn samples(drawn: &Drawn<'_, View>) -> u32 {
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

/// The pass of a node drawing into `target`: its layer, what it does with its depth (`offscreen`)
fn node_pass(
    objects: &Objects,
    target: &isard_graphic_engine::renderer::graph::Target,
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
    depth: Option<(
        &ProtocolObject<dyn MTLTexture>,
        isard_graphic_engine::renderer::graph::DepthOps,
    )>,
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
    /// The samplers and the empty textures a group leaving a binding empty takes
    defaults: Defaults,
    /// The pipelines' maker on the device, the frame's colors `COLOR`
    backend: MetalPipelines,
    /// The materials' pipelines made so far
    pipelines: RefCell<MaterialPipelines<MetalPipelines>>,
    /// The compute kernels' module (the 3D Tiles' splats': one for every kernel), plain and cut by the clipping volume
    /// (`CLIPPED` 1: `Kernel::clipped`), each made with the first kernel of it, and the pipelines of the kernels
    /// dispatched so far, plain or cut
    kernel_modules: RefCell<[Option<(Translated, Library)>; 2]>,
    kernels: RefCell<Vec<((Kernel, bool), KernelPipeline)>>,
    /// The view's uniforms the kernels read (group 0)
    compute_view: RefCell<Option<Buffer>>,
}

impl Renderer {
    /// A renderer on the system's device; none without Metal
    #[must_use]
    pub fn new() -> Option<Self> {
        let device = Device::new()?;
        let queue = device.queue();
        let memory = Memory::new(&device, &queue);
        let defaults = Defaults::new(device.metal())?;
        let backend = MetalPipelines {
            device: device.clone(),
            frame: COLOR,
        };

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
            defaults,
            backend,
            pipelines: RefCell::default(),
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

    /// `nodes` drawn in turn (the frame's graph's order, `isard_graphic_engine::renderer::graph`): each its lists from its view in its
    /// pass, into its target, or into the frame of `size` cleared to `clear` (RGBA 0 to 1); the frame's colors, RGBA8,
    /// row after row, read back once drawn
    ///
    /// # Errors
    ///
    /// A module Metal does not take, or a pipeline it does not make
    pub fn draw_nodes(
        &self,
        nodes: &[Drawn<'_, View>],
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
    pub fn draw_off_frame(&self, nodes: &[Drawn<'_, View>]) -> Result<(), String> {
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
        nodes: &[Drawn<'_, View>],
        (clear, size): ([f64; 4], (u32, u32)),
        (target, drawable): (&ProtocolObject<dyn MTLTexture>, &ProtocolObject<dyn MTLDrawable>),
    ) -> Result<(), String> {
        const COPY: &str = "fn effect(p: vec2<f32>, uv: vec2<f32>) -> vec4<f32> {\n  return color(uv);\n}";

        if self.presenting.borrow().is_none() {
            let translated = translate(&Shader::Effect(COPY).source(), &[])?;
            let library = self.device.library(&translated.source)?;
            let screen = Vertices {
                buffers: &[],
                topology: Topology::Triangles,
                front: Winding::Counterclockwise,
                cull: false,
            };
            let pipeline = pipeline(
                &self.device,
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
        let objects = self.memory.objects();

        bind(
            &encoder,
            (&objects, &self.defaults),
            (translated, 0),
            &Group::new(view, &[]),
        );
        bind(
            &encoder,
            (&objects, &self.defaults),
            (translated, 1),
            &Group::new(uniforms, &[Some(frame)]),
        );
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
        nodes: &[Drawn<'_, View>],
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
                self.pipelines
                    .borrow_mut()
                    .make(&self.backend, (material, Pass::Pick), (1, false))?;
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
                isard_graphic_engine::renderer::graph::DepthOps {
                    load: false,
                    keep: true,
                },
            )),
        );
        let objects = self.memory.objects();
        let mut encoder = MetalPass::new(&commands, pass, (&objects, &self.defaults), size)?;
        let mut stencil = StencilUse::default();
        let views = self.pick_views.borrow();
        let pipelines = self.pipelines.borrow();
        // The relief's depth drawn with the first layer's view, each layer with its own
        let drawn = ground
            .iter()
            .map(|ground| (ground, &views[0]))
            .chain(layers.iter().zip(views.iter()));

        for ((list, resources), view) in drawn {
            let encoding = Encoding {
                pipelines: &pipelines,
                samples: 1,
                clipped: false,
                view,
            };

            encode_list(&mut encoder, &mut stencil, (list, *resources), (Pass::Pick, &encoding))?;
        }
        encoder.end();
        drop(objects);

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
                bytemuck::bytes_of(&isard_core::draw::view::view_uniforms(view, (ordinal, false), clip)),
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
    fn prepare_node(&self, node: &Drawn<'_, View>, view: &Buffer) -> Result<(), String> {
        self.memory.write(
            view,
            0,
            bytemuck::bytes_of(&isard_core::draw::view::view_uniforms(
                node.view,
                (0, node.off_camera),
                &node.clip,
            )),
        );
        self.write_copy_views(node);
        // A picking pass's layers each with its ordinal (the features' ids the effects read)
        for part in node.parts.iter().filter(|p| p.pass == Pass::Pick) {
            let layers = part
                .lists
                .iter()
                .filter(|l| encode::draws_colors(l.list, Pass::Pick))
                .count();

            self.write_pick_views((node.view, &node.clip), layers)?;
        }
        // The pipelines first: they write nothing, the frame's copies then go before its commands
        for part in &node.parts {
            for FrameList { list, .. } in &part.lists {
                for (material, _) in list.runs() {
                    self.pipelines.borrow_mut().make(
                        &self.backend,
                        (material, part.pass),
                        (samples(node), cuts(&node.clip)),
                    )?;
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
        nodes: &[Drawn<'_, View>],
        effects: &[EffectDraw<'_>],
        clear: [f64; 4],
        (width, height): (u32, u32),
    ) -> Result<Encoded, String> {
        self.frame_textures((width, height))?;
        self.counts.set((0, 0));
        self.pipelines.borrow_mut().sweep_custom();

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
            let mut encoder = MetalPass::new(&commands, pass, (&objects, &self.defaults), (width, height))?;
            let views = NodeViews {
                view,
                picks: &self.pick_views.borrow(),
                copies: &self.copy_views.borrow(),
            };

            encode::encode_node(&mut encoder, node, views, (&self.pipelines.borrow(), samples(node)))?;
            self.count(1, encoder.draws);
            encoder.end();
        }
        drop(objects);

        // The page's effects over the frame, from its colors, the view the frame's
        let frame_view = &views[nodes.iter().position(|n| n.target.is_none()).unwrap_or(0)];
        let output = self.encode_effects(&commands, effects, frame_view, (frame_image, effect_images))?;

        self.memory.encode_reads(&commands);

        Ok((commands, resolved, output))
    }

    /// The views' uniforms of the copies of the world `node`'s parts draw again on (the frame's), written
    fn write_copy_views(&self, node: &Drawn<'_, View>) {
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
                bytemuck::bytes_of(&isard_core::draw::view::view_uniforms(
                    copy,
                    (0, node.off_camera),
                    &node.clip,
                )),
            );
        }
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

        let translated = translate(&Shader::Effect(source).source(), &[])?;
        let library = self.device.library(&translated.source)?;
        let screen = Vertices {
            buffers: &[],
            topology: Topology::Triangles,
            front: Winding::Counterclockwise,
            cull: false,
        };
        let pipeline = pipeline(
            &self.device,
            &library,
            &translated,
            (screen, (1, &[COLOR]), false),
            &effect::STEP,
        )?;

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
            bind(
                &encoder,
                (&objects, &self.defaults),
                (translated, 0),
                &Group::new(view, &[]),
            );
            bind(
                &encoder,
                (&objects, &self.defaults),
                (translated, 1),
                &effect.group(input),
            );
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
            bytemuck::bytes_of(&isard_core::draw::view::view_uniforms(view, (0, false), clip)),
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
            let translated = translate(
                &kernel.shader().source(),
                &[("CLIPPED", if clipped { 1.0 } else { 0.0 })],
            )?;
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
                    let texture = object
                        .and_then(|o| objects.texture(o))
                        .unwrap_or_else(|| self.defaults.texture(translated.textures.get(&(group, binding))));

                    // SAFETY: a texture of the kind the binding reads
                    unsafe {
                        encoder.setTexture_atIndex(Some(texture), usize::from(at));
                    }
                }
                Slot::Sampler(at) | Slot::Comparison(at) | Slot::Nearest(at) => {
                    let sampler = self.defaults.sampler(slot);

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
}
