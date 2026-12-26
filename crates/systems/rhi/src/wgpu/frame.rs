//! A frame on wgpu (`encode::Backend`): its commands begun, its own pass into the canvas, the window or a texture given,
//! its commands sent and the frame shown.

use super::device::{Device, FrameTexture};
use super::encode::{WgpuCommands, WgpuPipelines};
use super::memory::Memory;
use super::timing::{FrameParts, Timing};
use crate::encode::{Attachments, Backend, ColorFormat, Pipelines, TimedPart};
use crate::memory::{Gpu, Image, TargetFormat};
use crate::pipeline::{Blend, Compare, STENCIL_CLEAR, Stencil, Step, Topology, Vertices, Winding};
use crate::reflect::Reflected;
use std::cell::Cell;
use std::rc::Rc;

/// wgpu as the renderer draws on it: a device, its memory, its pipelines
pub struct Wgpu {
    /// The device and what it draws into
    pub device: Device,
    /// Shared with the page's engine while its own layers and exports still hold them (`Wgpu::shared`)
    memory: Rc<Memory>,
    pipelines: Rc<WgpuPipelines>,
    /// Draws 0 into the stencil over the frame
    stencil_clear: super::encode::Pipeline,
    /// The frames begun
    frames: Cell<u64>,
    /// The parts' times, while asked for
    timing: Option<Timing<TimedPart>>,
}

/// Where a frame goes
#[derive(Clone, Copy)]
pub enum Output<'f> {
    /// The device's target: the canvas, the window, or its own texture without one
    Target,
    /// A texture of the frame's size, in the target's format
    View(&'f wgpu::TextureView),
}

impl Wgpu {
    /// The renderer's wgpu on `device`
    ///
    /// # Errors
    ///
    /// When a pipeline of its own cannot be made
    pub fn new(device: Device) -> Result<Self, String> {
        let pipelines = WgpuPipelines::new(&device.device, device.config.format);

        Ok(Self {
            memory: Rc::new(Memory::new(&device.device, &device.queue)),
            stencil_clear: stencil_clear(&pipelines, device.samples)?,
            pipelines: Rc::new(pipelines),
            frames: Cell::new(0),
            timing: None,
            device,
        })
    }

    /// Its memory and its pipelines, for what draws on the same device beside the renderer
    #[must_use]
    pub fn shared(&self) -> (Rc<Memory>, Rc<WgpuPipelines>) {
        (self.memory.clone(), self.pipelines.clone())
    }

    /// A view of `image` (a target of the memory) as a frame is drawn into it; None once it is freed
    #[must_use]
    pub fn attachment(&self, image: &Image) -> Option<wgpu::TextureView> {
        self.memory.objects().attachment(image)
    }

    /// Measures the time of the frames' parts on the GPU from now on, or no more; false when the device cannot
    pub fn set_timed(&mut self, on: bool) -> bool {
        self.timing = if on {
            self.timing.take().or_else(|| Timing::new(&self.device.device))
        } else {
            None
        };

        !on || self.timing.is_some()
    }

    fn encoder(&self, label: &str) -> wgpu::CommandEncoder {
        self.device
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some(label) })
    }

    /// The last frame measured: its number, its parts and their time (ms)
    #[must_use]
    pub fn times(&self) -> Option<(u64, Vec<(TimedPart, f64)>)> {
        self.timing.as_ref()?.last()
    }
}

/// The pipeline drawing 0 into the stencil of the frame, its colors and depth left as they are
fn stencil_clear(pipelines: &WgpuPipelines, samples: u32) -> Result<super::encode::Pipeline, String> {
    let reflected = Reflected {
        resources: Vec::new(),
        uses: ["vertex", "fragment"]
            .map(|entry| (entry.to_owned(), Vec::new()))
            .into(),
    };
    let screen = Vertices {
        buffers: &[],
        topology: Topology::Triangles,
        front: Winding::Counterclockwise,
        cull: false,
    };
    let frame = Attachments {
        colors: &[ColorFormat::Frame],
        depth: Some(TargetFormat::Depth),
        samples,
    };

    pipelines.pipeline(
        &pipelines.module(STENCIL_CLEAR, &reflected, &[])?,
        screen,
        frame,
        &Step {
            vertex: "vertex",
            fragment: "fragment",
            depth_write: false,
            compare: Compare::Always,
            // Leaves 0 behind it, drawn or not
            stencil: Stencil::Counted,
            colors: false,
            blend: Blend::Replace,
        },
    )
}

impl Backend for Wgpu {
    type Pipelines = WgpuPipelines;
    type Commands<'f> = WgpuCommands<'f, wgpu::CommandEncoder>;
    type Output<'f> = Output<'f>;

    fn memory(&self) -> &dyn Gpu {
        &*self.memory
    }

    fn pipelines(&self) -> &WgpuPipelines {
        &self.pipelines
    }

    fn size(&self) -> (u32, u32) {
        self.device.size()
    }

    fn samples(&self) -> u32 {
        self.device.samples
    }

    fn timed(&self) -> bool {
        self.timing.is_some()
    }

    fn resize_frame(&mut self, size: (u32, u32)) {
        self.device.resize_frame(size);
    }

    fn frame_image(&self) -> Image {
        self.memory.keep_image(self.device.frame_image())
    }

    fn commands(&self) -> Result<Self::Commands<'_>, String> {
        let mut encoder = self.encoder("commands");

        // The mipmaps of the images given since the last commands, before anything reads them
        self.memory.encode_mips(&mut encoder);

        Ok(WgpuCommands::owned(encoder, (&self.memory, &self.pipelines), None))
    }

    fn begin<'f>(&'f self, output: Output<'f>) -> Result<Option<Self::Commands<'f>>, String> {
        let (view, shown) = match output {
            Output::View(view) => (view.clone(), None),
            Output::Target => match self.device.frame_texture() {
                Some(texture) => (texture.view.clone(), Some(texture)),
                None => return Ok(None),
            },
        };
        if let Some(timing) = &self.timing {
            timing.poll(self.device.queue.get_timestamp_period());
        }
        self.frames.set(self.frames.get() + 1);

        let frame = Frame {
            device: &self.device,
            stencil_clear: &self.stencil_clear.pipeline,
            output: view.clone(),
            view,
            shown,
            parts: self.timing.as_ref().map(Timing::frame),
            whole: false,
        };

        let mut encoder = self.encoder("frame");

        self.memory.encode_mips(&mut encoder);

        Ok(Some(WgpuCommands::owned(
            encoder,
            (&self.memory, &self.pipelines),
            Some(frame),
        )))
    }

    fn submit(&self, commands: Self::Commands<'_>) -> Result<(), String> {
        let WgpuCommands { mut encoder, frame, .. } = commands;
        let (shown, parts) = frame.map_or((None, None), |frame| (frame.shown, frame.parts));
        let timing = self.timing.as_ref().zip(parts);
        let times = timing.and_then(|(timing, parts)| {
            let times = timing.finish(&self.device.device, &mut encoder, (self.frames.get(), parts.parts))?;

            Some((timing, times))
        });

        self.memory.encode_reads(&mut encoder);
        self.device.queue.submit([encoder.finish()]);
        self.memory.map_reads();
        if let Some((timing, times)) = times {
            timing.map(&times);
        }
        if let Some(shown) = shown {
            shown.present(&self.device.queue);
        }

        Ok(())
    }
}

/// A frame begun: what its own pass draws into, and its parts measured
pub(super) struct Frame<'f> {
    device: &'f Device,
    stencil_clear: &'f wgpu::RenderPipeline,
    /// Its picture: its output, or an image the page's effects read
    view: wgpu::TextureView,
    /// Where it goes
    output: wgpu::TextureView,
    /// The canvas's texture, shown once the frame is sent
    shown: Option<FrameTexture>,
    /// Its parts, when they are measured
    parts: Option<FrameParts<'f, TimedPart>>,
    /// Drawn in one pass, its samples let go: no other pass may follow
    whole: bool,
}

impl<'f> Frame<'f> {
    pub(super) fn size(&self) -> (u32, u32) {
        self.device.size()
    }

    /// Its own pass draws into `picture` from now on
    pub(super) fn draw_into(&mut self, picture: wgpu::TextureView) {
        self.view = picture;
    }

    pub(super) fn output(&self) -> &wgpu::TextureView {
        &self.output
    }

    /// The timestamps of a pass beside the frame's own, measured as `part`; None in a frame that is not measured
    pub(super) fn timestamps(&mut self, part: TimedPart) -> Option<wgpu::RenderPassTimestampWrites<'f>> {
        self.parts.as_mut()?.next(part)
    }

    pub(super) fn stencil_clear(&self) -> &'f wgpu::RenderPipeline {
        self.stencil_clear
    }

    /// Begins the frame's pass (`Commands::frame_pass`). Not measured, its depth is let go, and its samples once they
    /// are resolved into the picture
    pub(super) fn pass(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        clear: Option<[f64; 4]>,
        timed: Option<TimedPart>,
    ) -> Result<wgpu::RenderPass<'static>, String> {
        if self.whole && clear.is_none() {
            return Err("a second pass of a frame drawn in one".to_owned());
        }

        let kept = self.parts.is_some();
        let samples = self.device.msaa.as_ref();
        let store = |kept| {
            if kept {
                wgpu::StoreOp::Store
            } else {
                wgpu::StoreOp::Discard
            }
        };
        let timestamp_writes = self
            .parts
            .as_mut()
            .zip(timed)
            .and_then(|(parts, part)| parts.next(part));

        self.whole = !kept;

        Ok(encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("frame"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: samples.unwrap_or(&self.view),
                    depth_slice: None,
                    resolve_target: samples.map(|_| &self.view),
                    ops: wgpu::Operations {
                        load: clear.map_or(wgpu::LoadOp::Load, |[r, g, b, a]| {
                            wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a })
                        }),
                        // Single sampled, it is the picture itself
                        store: store(kept || samples.is_none()),
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.device.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: clear.map_or(wgpu::LoadOp::Load, |_| wgpu::LoadOp::Clear(1.0)),
                        store: store(kept),
                    }),
                    stencil_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0),
                        store: wgpu::StoreOp::Discard,
                    }),
                }),
                timestamp_writes,
                ..Default::default()
            })
            .forget_lifetime())
    }
}
