//! A frame on Metal (`encode::Backend`): its commands begun, its own pass resolved into a window's drawable or a texture
//! of its own, its commands sent and the drawable shown; the time the GPU takes for it.

use super::device::Device;
use super::encode::{COLOR, Defaults, MetalCommands, MetalPipelines, texture};
use super::memory::{Memory, MetalTexture};
use super::pipeline::DEPTH;
use crate::encode::Backend;
use crate::memory::{Gpu, Image};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::{
    MTLBlitCommandEncoder, MTLBuffer, MTLCommandBuffer, MTLCommandBufferStatus, MTLCommandEncoder, MTLCommandQueue,
    MTLDevice, MTLDrawable, MTLGPUFamily, MTLOrigin, MTLPixelFormat, MTLResourceOptions, MTLSize, MTLStorageMode,
    MTLTexture, MTLTextureType, MTLTextureUsage,
};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::VecDeque;

/// Samples a pixel of an antialiased frame
const SAMPLES: u32 = 4;

/// A window's frames' colors (a `CAMetalLayer`'s pixels)
pub const WINDOW_COLOR: MTLPixelFormat = MTLPixelFormat::BGRA8Unorm;

/// A frame's command buffer
type Sent = Retained<ProtocolObject<dyn MTLCommandBuffer>>;

/// Metal as the renderer draws on it: a device, its queue and memory, its pipelines, the textures of a frame
pub struct Metal {
    device: Device,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    memory: Memory,
    /// The samplers and the empty textures a group leaving a binding empty takes
    defaults: Defaults,
    pipelines: MetalPipelines,
    textures: FrameTextures,
    timing: Timing,
}

/// Where a frame goes
#[derive(Clone, Copy)]
pub enum Output<'f> {
    /// A texture of its own, read back after (`Metal::read_target`)
    Target,
    /// A window's drawable, of the frame's size, and its texture (`WINDOW_COLOR`): shown once the frame is sent
    Drawable(&'f ProtocolObject<dyn MTLTexture>, &'f ProtocolObject<dyn MTLDrawable>),
}

/// What a frame's pass draws into: its samples, resolved into the frame's picture (None: one a pixel, drawn into the
/// picture itself), and its depth and stencil
pub(super) struct DrawnInto {
    pub(super) samples: Option<MetalTexture>,
    pub(super) depth: MetalTexture,
}

/// The textures of the frames of a size, `samples` a pixel
pub(super) struct FrameTextures {
    device: Device,
    color: MTLPixelFormat,
    size: (u32, u32),
    samples: u32,
    /// What a frame drawn in one pass draws into, let go after it: in the tiles' memory alone on an Apple GPU, where
    /// nothing is held for it (<https://developer.apple.com/documentation/metal/mtlstoragemode/memoryless>)
    let_go: OnceCell<DrawnInto>,
    /// What a frame drawn in several passes draws into, stored from one to the next: made for the first such frame
    /// (one whose parts are timed)
    kept: OnceCell<DrawnInto>,
    /// The picture of a frame without a window, made for the first one
    target: OnceCell<MetalTexture>,
}

impl FrameTextures {
    fn new(device: &Device, color: MTLPixelFormat, size: (u32, u32), samples: u32) -> Self {
        Self {
            device: device.clone(),
            color,
            size,
            samples,
            let_go: OnceCell::new(),
            kept: OnceCell::new(),
            target: OnceCell::new(),
        }
    }

    /// What a pass of the frame draws into: `kept` for the frame's next pass, or let go after it
    pub(super) fn drawn_into(&self, kept: bool) -> &DrawnInto {
        // Only an Apple GPU has a memory of its tiles
        let in_tiles = !kept && self.device.metal().supportsFamily(MTLGPUFamily::Apple1);
        let storage = if in_tiles {
            MTLStorageMode::Memoryless
        } else {
            MTLStorageMode::Private
        };
        let kind = if self.samples > 1 {
            MTLTextureType::Type2DMultisample
        } else {
            MTLTextureType::Type2D
        };
        let made = |format| {
            let kind = (format, kind, MTLTextureUsage::RenderTarget);

            texture(self.device.metal(), kind, self.size, (self.samples, storage))
        };

        let textures = if kept { &self.kept } else { &self.let_go };

        textures.get_or_init(|| DrawnInto {
            samples: (self.samples > 1).then(|| made(self.color)),
            depth: made(DEPTH),
        })
    }
}

impl Metal {
    /// Metal on the system's device, for frames of `size` without a window (RGBA8); none without Metal
    #[must_use]
    pub fn headless(size: (u32, u32)) -> Option<Self> {
        Self::new(COLOR, size)
    }

    /// Metal on the system's device, for a window's frames of `size`; none without Metal
    #[must_use]
    pub fn windowed(size: (u32, u32)) -> Option<Self> {
        Self::new(WINDOW_COLOR, size)
    }

    /// The same, its frames `antialias`ed (as they are made) or drawn with one sample a pixel
    #[must_use]
    pub fn antialiased(mut self, antialias: bool) -> Self {
        let samples = if antialias { SAMPLES } else { 1 };

        self.textures = FrameTextures::new(&self.device, self.pipelines.frame, self.textures.size, samples);

        self
    }

    fn new(color: MTLPixelFormat, (width, height): (u32, u32)) -> Option<Self> {
        let device = Device::new()?;
        let queue = device.queue();

        Some(Self {
            memory: Memory::new(&device, &queue),
            defaults: Defaults::new(device.metal())?,
            pipelines: MetalPipelines::new(device.clone(), color),
            textures: FrameTextures::new(&device, color, (width.max(1), height.max(1)), SAMPLES),
            timing: Timing::default(),
            device,
            queue,
        })
    }

    /// The device it draws with: a window's layer is made on it
    #[must_use]
    pub const fn device(&self) -> &Device {
        &self.device
    }

    /// The last frame drawn into `Output::Target`, its rows from the top, four bytes a pixel in the frame's order; waits
    /// for the GPU
    ///
    /// # Errors
    ///
    /// When no frame was drawn there, or Metal cannot copy it
    pub fn read_target(&self) -> Result<Vec<u8>, String> {
        let target = self.textures.target.get().ok_or("no frame drawn to read back")?;
        let (width, height) = (target.width(), target.height());
        let bytes = width * 4 * height;
        let read = self
            .device
            .metal()
            .newBufferWithLength_options(bytes, MTLResourceOptions::StorageModeShared)
            .ok_or("a buffer to read the frame into")?;
        let commands = self.command_buffer()?;
        let blit = commands.blitCommandEncoder().ok_or("a blit encoder")?;

        // SAFETY: the target, `width` × `height`, into a buffer as large
        unsafe {
            blit.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage(
                target,
                0,
                0,
                MTLOrigin { x: 0, y: 0, z: 0 },
                MTLSize {
                    width,
                    height,
                    depth: 1,
                },
                &read,
                0,
                width * 4,
                bytes,
            );
        }
        blit.endEncoding();
        commands.commit();
        commands.waitUntilCompleted();

        // SAFETY: the buffer holds `bytes` bytes, shared with the CPU, the GPU done with it
        Ok(unsafe { std::slice::from_raw_parts(read.contents().cast::<u8>().as_ptr(), bytes) }.to_vec())
    }

    /// Waits until the GPU is done with what was sent
    ///
    /// # Errors
    ///
    /// When Metal makes no command buffer
    pub fn finish(&self) -> Result<(), String> {
        let commands = self.command_buffer()?;

        commands.commit();
        commands.waitUntilCompleted();

        Ok(())
    }

    /// Measures the time of the frames on the GPU from now on, or no more
    pub fn set_timed(&self, on: bool) {
        self.timing.on.set(on);
        if !on {
            self.timing.pending.borrow_mut().clear();
        }
    }

    /// The last frame measured: its number and its time on the GPU (ms), read without waiting
    #[must_use]
    pub fn time(&self) -> Option<(u64, f64)> {
        self.timing.measured()
    }

    fn command_buffer(&self) -> Result<Sent, String> {
        self.queue
            .commandBuffer()
            .ok_or_else(|| "Metal makes no command buffer".to_owned())
    }

    /// A texture a frame's pass resolves into, and an effect reads
    fn picture(&self) -> MetalTexture {
        let usage = MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead;
        let kind = (self.pipelines.frame, MTLTextureType::Type2D, usage);

        texture(
            self.device.metal(),
            kind,
            self.textures.size,
            (1, MTLStorageMode::Private),
        )
    }
}

impl Backend for Metal {
    type Pipelines = MetalPipelines;
    type Commands<'f> = MetalCommands<'f>;
    type Output<'f> = Output<'f>;

    fn memory(&self) -> &dyn Gpu {
        &self.memory
    }

    fn pipelines(&self) -> &MetalPipelines {
        &self.pipelines
    }

    fn size(&self) -> (u32, u32) {
        self.textures.size
    }

    fn samples(&self) -> u32 {
        self.textures.samples
    }

    fn resize_frame(&mut self, size: (u32, u32)) {
        if size != self.textures.size && size.0 > 0 && size.1 > 0 {
            self.textures = FrameTextures::new(&self.device, self.pipelines.frame, size, self.textures.samples);
        }
    }

    fn frame_image(&self) -> Image {
        self.memory.keep(self.picture())
    }

    fn commands(&self) -> Result<MetalCommands<'_>, String> {
        // What was written into the memory goes before what reads it
        self.memory.flush();

        Ok(MetalCommands::new(
            self.command_buffer()?,
            (&self.memory, &self.pipelines, &self.defaults),
        ))
    }

    fn begin<'f>(&'f self, output: Output<'f>) -> Result<Option<MetalCommands<'f>>, String> {
        let (output, drawable) = match output {
            Output::Target => (self.textures.target.get_or_init(|| self.picture()).clone(), None),
            Output::Drawable(texture, drawable) => (Retained::from(texture), Some(drawable)),
        };
        let frame = Frame {
            textures: &self.textures,
            picture: output.clone(),
            output,
            drawable,
            size: self.textures.size,
            whole: false,
        };

        Ok(Some(self.commands()?.of_frame(frame)))
    }

    fn submit(&self, commands: MetalCommands<'_>) -> Result<(), String> {
        let MetalCommands { commands, frame, .. } = commands;

        self.memory.encode_reads(&commands);
        // What was written since the commands began goes before them too, as wgpu's queue sends it
        self.memory.flush();
        if let Some(drawable) = frame.as_ref().and_then(|frame| frame.drawable) {
            commands.presentDrawable(drawable);
        }
        commands.commit();
        if frame.is_some() {
            self.timing.sent(commands);
        }

        Ok(())
    }
}

/// A frame begun: what its own pass draws into
pub(super) struct Frame<'f> {
    pub(super) textures: &'f FrameTextures,
    /// What its samples are resolved into: its output, or an image the page's effects read
    pub(super) picture: MetalTexture,
    /// Where it goes
    pub(super) output: MetalTexture,
    /// The window's drawable, shown once the frame is sent
    drawable: Option<&'f ProtocolObject<dyn MTLDrawable>>,
    pub(super) size: (u32, u32),
    /// Drawn in one pass, its samples let go: no other pass may follow
    pub(super) whole: bool,
}

/// The time of the frames on the GPU, whole, while asked for
#[derive(Default)]
struct Timing {
    on: Cell<bool>,
    /// The frames sent so far to be measured
    frames: Cell<u64>,
    /// Those the GPU is not done with, their number and their commands, in the order they were sent: several when it
    /// is more than a frame behind
    pending: RefCell<VecDeque<(u64, Sent)>>,
    last: Cell<Option<(u64, f64)>>,
}

impl Timing {
    /// A frame's `commands` sent: measured once the GPU is done with them
    fn sent(&self, commands: Sent) {
        if !self.on.get() {
            return;
        }
        self.measured();
        self.frames.set(self.frames.get() + 1);
        self.pending.borrow_mut().push_back((self.frames.get(), commands));
    }

    /// The last frame measured, from its commands' start to their end; one whose commands failed is not
    fn measured(&self) -> Option<(u64, f64)> {
        let mut pending = self.pending.borrow_mut();

        while let Some((frame, commands)) = pending.front() {
            match commands.status() {
                MTLCommandBufferStatus::Completed => {
                    let ms = (commands.GPUEndTime() - commands.GPUStartTime()) * 1000.0;

                    self.last.set(Some((*frame, ms)));
                }
                MTLCommandBufferStatus::Error => {}
                _ => break,
            }
            pending.pop_front();
        }

        self.last.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encode::{Commands, TimedPart};
    use objc2_metal::MTLResource;

    #[test]
    fn a_frame_drawn_in_one_pass_holds_no_memory_for_its_samples() {
        let Some(metal) = Metal::headless((256, 256)) else {
            eprintln!("no Metal device");
            return;
        };
        let apple = metal.device.metal().supportsFamily(MTLGPUFamily::Apple1);
        let storage = |kept| {
            let into = metal.textures.drawn_into(kept);

            [into.samples.as_ref().expect("samples"), &into.depth].map(|texture| texture.storageMode())
        };
        let let_go = if apple {
            MTLStorageMode::Memoryless
        } else {
            MTLStorageMode::Private
        };

        assert_eq!(storage(false), [let_go; 2]);
        assert_eq!(storage(true), [MTLStorageMode::Private; 2], "stored for the next pass");
    }

    #[test]
    fn a_frame_without_antialiasing_is_drawn_into_its_picture() {
        let Some(metal) = Metal::headless((8, 8)).map(|metal| metal.antialiased(false)) else {
            eprintln!("no Metal device");
            return;
        };

        assert_eq!(metal.samples(), 1);
        // In one pass, then in two
        for timed in [None, Some(TimedPart { kind: 0, item: None })] {
            let mut commands = metal.begin(Output::Target).unwrap().unwrap();

            commands.frame_pass(Some([0.0, 0.0, 1.0, 1.0]), timed, |_| ()).unwrap();
            if timed.is_some() {
                commands.frame_pass(None, timed, |_| ()).unwrap();
            }
            metal.submit(commands).unwrap();
            assert_eq!(metal.read_target().unwrap()[..4], [0, 0, 255, 255]);
        }
    }

    #[test]
    fn a_frame_is_measured_while_the_gpu_is_still_behind_on_the_next() {
        let Some(metal) = Metal::headless((8, 8)) else {
            eprintln!("no Metal device");
            return;
        };
        let [done, waiting] = [(); 2].map(|()| metal.command_buffer().unwrap());

        done.commit();
        done.waitUntilCompleted();
        metal.set_timed(true);
        metal.timing.sent(done);
        // Never committed: the GPU is not done with it
        metal.timing.sent(waiting);

        assert_eq!(metal.time().map(|(frame, _)| frame), Some(1));
    }
}
