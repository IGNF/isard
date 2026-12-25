//! The frame's own pass (`Commands::frame_pass`) drawn by each backend: the same draws give the same picture, in one
//! pass or in a pass a measured part. Without a GPU of the backend's, a test says so and passes.

#![cfg(any(feature = "wgpu", all(feature = "metal", target_vendor = "apple")))]

use isard_rhi::encode::{Attachments, ColorFormat, Commands, Pipelines, RenderPass, TimedPart};
use isard_rhi::memory::TargetFormat;
use isard_rhi::pipeline::{Blend, Compare, Stencil, Step, Topology, Vertices, Winding};
use isard_rhi::reflect::Reflected;

/// The side of the frame drawn (pixels)
const SIDE: u32 = 8;
const BLUE: [f64; 4] = [0.0, 0.0, 1.0, 1.0];
const FIRST: TimedPart = TimedPart { kind: 0, item: None };
const SECOND: TimedPart = TimedPart { kind: 2, item: Some(7) };

/// A triangle over the frame, near or far, in one color
const WGSL: &str = "
fn corner(i: u32, z: f32) -> vec4<f32> {
  return vec4<f32>(f32((i << 1u) & 2u) * 2.0 - 1.0, f32(i & 2u) * 2.0 - 1.0, z, 1.0);
}
@vertex fn near(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> { return corner(i, 0.5); }
@vertex fn far(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> { return corner(i, 0.9); }
@fragment fn red() -> @location(0) vec4<f32> { return vec4<f32>(1.0, 0.0, 0.0, 1.0); }
@fragment fn green() -> @location(0) vec4<f32> { return vec4<f32>(0.0, 1.0, 0.0, 1.0); }
@fragment fn white() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }
@fragment fn yellow() -> @location(0) vec4<f32> { return vec4<f32>(1.0, 1.0, 0.0, 1.0); }";

/// The pipelines of the test's draws: red, green and white, each pixel once; yellow behind what is drawn
struct Draws<P: Pipelines> {
    red: P::Pipeline,
    green: P::Pipeline,
    white: P::Pipeline,
    yellow: P::Pipeline,
}

impl<P: Pipelines> Draws<P> {
    fn new(pipelines: &P) -> Self {
        let entries = ["near", "far", "red", "green", "white", "yellow"];
        let reflected = Reflected {
            resources: Vec::new(),
            uses: entries.map(|entry| (entry.to_owned(), Vec::new())).into(),
        };
        let module = pipelines.module(WGSL, &reflected, &[]).unwrap();
        let once = |fragment, depth_write| Step {
            vertex: "near",
            fragment,
            depth_write,
            compare: Compare::Always,
            stencil: Stencil::Once,
            colors: true,
            blend: Blend::Replace,
        };
        let pipeline = |step: &Step| {
            pipelines
                .pipeline(
                    &module,
                    Vertices {
                        buffers: &[],
                        topology: Topology::Triangles,
                        front: Winding::Counterclockwise,
                        cull: false,
                    },
                    Attachments {
                        colors: &[ColorFormat::Frame],
                        depth: Some(TargetFormat::Depth),
                        samples: 4,
                    },
                    step,
                )
                .unwrap()
        };

        Self {
            red: pipeline(&once("red", true)),
            green: pipeline(&once("green", false)),
            white: pipeline(&once("white", false)),
            yellow: pipeline(&Step {
                vertex: "far",
                compare: Compare::LessEqual,
                stencil: Stencil::None,
                ..once("yellow", false)
            }),
        }
    }

    /// Red on the left, its depth written; green where the stencil lets it, on the right; the stencil cleared, white in
    /// the top left corner
    fn first(&self, pass: &mut impl RenderPass<P>) {
        pass.stencil_reference(1);
        draw(pass, &self.red, Some([0, 0, 4, SIDE]));
        draw(pass, &self.green, None);
        pass.clear_stencil().unwrap();
        pass.stencil_reference(1);
        draw(pass, &self.white, Some([0, 0, 2, 2]));
    }

    /// Yellow on the bottom half, behind the red
    fn second(&self, pass: &mut impl RenderPass<P>) {
        draw(pass, &self.yellow, Some([0, 4, SIDE, 4]));
    }

    /// The frame, in one pass or in two measured
    fn frame(&self, commands: &mut impl Commands<P>, measured: bool) {
        if measured {
            commands
                .frame_pass(Some(BLUE), Some(FIRST), |pass| self.first(pass))
                .unwrap();
            commands
                .frame_pass(None, Some(SECOND), |pass| self.second(pass))
                .unwrap();
        } else {
            commands
                .frame_pass(Some(BLUE), None, |pass| {
                    self.first(pass);
                    self.second(pass);
                })
                .unwrap();
        }
    }
}

/// The triangle drawn with `pipeline`, within `scissor`
fn draw<P: Pipelines>(pass: &mut impl RenderPass<P>, pipeline: &P::Pipeline, scissor: Option<[u32; 4]>) {
    pass.scissor(scissor);
    pass.set_pipeline(pipeline);
    pass.draw((0, 3), 1);
}

/// The picture (RGBA8, rows from the top) is the one `Draws` says
fn assert_drawn(picture: &[u8]) {
    let pixel = |x: usize, y: usize| picture[(y * SIDE as usize + x) * 4..][..4].to_vec();

    assert_eq!(pixel(0, 0), [255; 4], "white over the stencil cleared");
    assert_eq!(pixel(3, 0), [255, 0, 0, 255], "red");
    assert_eq!(
        pixel(6, 0),
        [0, 255, 0, 255],
        "green where red has not marked the stencil"
    );
    assert_eq!(pixel(0, 6), [255, 0, 0, 255], "yellow hidden by the depth of the red");
    assert_eq!(pixel(6, 6), [255, 255, 0, 255], "yellow");
}

#[cfg(feature = "wgpu")]
mod on_wgpu {
    use super::*;
    use isard_rhi::encode::Backend;
    use isard_rhi::wgpu::device::Device;
    use isard_rhi::wgpu::frame::{Output, Wgpu};
    use std::task::{Context, Poll, Waker};

    /// wgpu drawing frames of 8 × 8, four samples a pixel; None without an adapter
    fn backend() -> Option<Wgpu> {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();

        descriptor.backends = wgpu::Backends::PRIMARY;

        let instance = wgpu::Instance::new(descriptor);
        let device = Device::new(
            &instance,
            None,
            (SIDE, SIDE),
            (true, wgpu::Limits::downlevel_defaults()),
            |error| panic!("{error}"),
        );
        // Natively the adapter and the device are there at once
        let Poll::Ready(device) = std::pin::pin!(device).poll(&mut Context::from_waker(Waker::noop())) else {
            unreachable!("a native device is not waited for");
        };

        device
            .inspect_err(|error| eprintln!("no wgpu adapter: {error}"))
            .ok()
            .map(|device| Wgpu::new(device).unwrap())
    }

    /// The frame drawn into a texture of the memory's, read back
    fn picture(backend: &Wgpu, draws: &Draws<<Wgpu as Backend>::Pipelines>, measured: bool) -> Vec<u8> {
        let memory = backend.memory();
        let picture = memory.target(TargetFormat::Packed, (SIDE, SIDE)).unwrap();
        let view = backend.attachment(&picture).unwrap();
        let mut commands = backend.begin(Output::View(&view)).unwrap().unwrap();

        draws.frame(&mut commands, measured);

        let read = memory.read(&picture, (0, 0, SIDE, SIDE));

        backend.submit(commands).unwrap();
        backend.device.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();

        memory.take(&read).unwrap().unwrap()
    }

    #[test]
    fn a_frame_is_drawn_in_one_pass() {
        let Some(backend) = backend() else {
            return;
        };
        let draws = Draws::new(backend.pipelines());

        assert_drawn(&picture(&backend, &draws, false));
        assert_eq!(backend.times(), None);

        // Its samples are let go: no second pass
        let mut commands = backend.begin(Output::Target).unwrap().unwrap();

        commands.frame_pass(Some(BLUE), None, |_| ()).unwrap();
        assert!(commands.frame_pass(None, None, |_| ()).is_err());
        backend.submit(commands).unwrap();
    }

    #[test]
    fn a_frame_measured_is_drawn_in_a_pass_a_part() {
        let Some(mut backend) = backend() else {
            return;
        };

        if !backend.set_timed(true) {
            eprintln!("no timestamps on this device");
            return;
        }

        let draws = Draws::new(backend.pipelines());

        assert_drawn(&picture(&backend, &draws, true));
        // The first frame's times are read as the next one begins
        assert_drawn(&picture(&backend, &draws, true));

        let (frame, times) = backend.times().unwrap();

        assert_eq!(frame, 1);
        assert_eq!(times.iter().map(|&(part, _)| part).collect::<Vec<_>>(), [FIRST, SECOND]);
        assert!(times.iter().all(|&(_, ms)| (0.0..1000.0).contains(&ms)), "{times:?}");
    }
}

#[cfg(all(feature = "metal", target_vendor = "apple"))]
mod on_metal {
    use super::*;
    use isard_rhi::memory::Gpu;
    use isard_rhi::metal::device::Device;
    use isard_rhi::metal::encode::{COLOR, Defaults, MetalCommands, MetalPipelines, texture};
    use isard_rhi::metal::memory::Memory;
    use isard_rhi::metal::pipeline::DEPTH;
    use objc2_metal::{MTLCommandBuffer, MTLCommandQueue, MTLTextureType, MTLTextureUsage};

    #[test]
    fn a_frame_is_drawn_the_same_in_one_pass_or_two() {
        let Some(device) = Device::new() else {
            eprintln!("no Metal device");
            return;
        };
        let queue = device.queue();
        let memory = Memory::new(&device, &queue);
        let defaults = Defaults::new(device.metal()).unwrap();
        let draws = Draws::new(&MetalPipelines {
            device: device.clone(),
            frame: COLOR,
        });
        let target = MTLTextureUsage::RenderTarget;
        let made = |format, kind, samples| texture(device.metal(), (format, kind, target), (SIDE, SIDE), samples);
        let samples = made(COLOR, MTLTextureType::Type2DMultisample, 4);
        let resolved = made(COLOR, MTLTextureType::Type2D, 1);
        let depth = made(DEPTH, MTLTextureType::Type2DMultisample, 4);
        let picture = memory.keep(resolved.clone());

        for measured in [false, true] {
            let commands = queue.commandBuffer().unwrap();
            let objects = memory.objects();
            let mut frame = MetalCommands::new(&commands, (&objects, &defaults))
                .into_frame([&samples, &resolved, &depth], (SIDE, SIDE));

            draws.frame(&mut frame, measured);
            drop(objects);

            let read = memory.read(&picture, (0, 0, SIDE, SIDE));

            memory.encode_reads(&commands);
            commands.commit();
            commands.waitUntilCompleted();
            assert_drawn(&memory.take(&read).unwrap().unwrap());
        }
    }
}
