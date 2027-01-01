//! The frame's own pass (`Commands::frame_pass`) and a pass into a target (`Commands::pass`) drawn by each backend: the
//! same draws give the same picture, in one pass or in a pass a measured part. Without a GPU of the backend's, a test
//! says so and passes.

#![cfg(any(feature = "wgpu", all(feature = "metal", target_vendor = "apple")))]

use isard_rhi::encode::{
    Attachments, Backend, ColorFormat, Commands, DepthOps, PassInto, Pipelines, RenderPass, TimedPart,
};
#[cfg(feature = "reflect")]
use isard_rhi::memory::{Group, Wrap};
use isard_rhi::memory::{Image, TargetFormat};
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

/// The pipelines of the test's draws: red, green and white, each pixel once; yellow behind what is drawn; red over the
/// frame's output
struct Draws<P: Pipelines> {
    red: P::Pipeline,
    green: P::Pipeline,
    white: P::Pipeline,
    yellow: P::Pipeline,
    last: P::Pipeline,
}

impl<P: Pipelines> Draws<P> {
    /// Into the frame's own pass
    fn new(pipelines: &P) -> Self {
        Self::into_colors(pipelines, ColorFormat::Frame, 4)
    }

    /// Into a pass of a target's colors
    fn for_targets(pipelines: &P) -> Self {
        Self::into_colors(pipelines, ColorFormat::Target(TargetFormat::Packed), 1)
    }

    fn into_colors(pipelines: &P, color: ColorFormat, samples: u32) -> Self {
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
        let into = |step: &Step, attachments: Attachments<'_>| {
            pipelines
                .pipeline(
                    &module,
                    Vertices {
                        buffers: &[],
                        topology: Topology::Triangles,
                        front: Winding::Counterclockwise,
                        cull: false,
                    },
                    attachments,
                    step,
                )
                .unwrap()
        };
        let frame = Attachments {
            colors: &[color],
            depth: Some(TargetFormat::Depth),
            samples,
        };
        let output = Attachments {
            depth: None,
            samples: 1,
            ..frame
        };
        let pipeline = |step: &Step| into(step, frame);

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
            last: into(
                &Step {
                    stencil: Stencil::None,
                    ..once("red", false)
                },
                output,
            ),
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

/// The frame drawn into an image, then red over the left half of its output; the image
fn into_an_image<'f, B: Backend>(backend: &'f B, output: B::Output<'f>) -> Image {
    let draws = Draws::new(backend.pipelines());
    let image = backend.frame_image();
    let mut commands = backend.begin(output).unwrap().unwrap();

    commands.frame_into(&image).unwrap();
    draws.frame(&mut commands, false);
    commands
        .output_pass(|pass| draw(pass, &draws.last, Some([0, 0, SIDE / 2, SIDE])))
        .unwrap();
    backend.submit(commands).unwrap();

    image
}

/// The output of `into_an_image` (RGBA8) holds what its last pass drew alone
fn assert_last_alone(output: &[u8]) {
    for (k, pixel) in output.as_chunks::<4>().0.iter().enumerate() {
        let left = k % (SIDE as usize) < SIDE as usize / 2;

        assert_eq!(*pixel, if left { [255, 0, 0, 255] } else { [0; 4] }, "pixel {k}");
    }
}

/// A pass into a target whose depth is let go after it, as the picking pass's is: red on the left half, then within the
/// first six columns the stencil cleared and yellow behind the red; the target's image
fn into_a_target<B: Backend>(backend: &B) -> Image {
    let draws = Draws::for_targets(backend.pipelines());
    let memory = backend.memory();
    let target = memory.target(TargetFormat::Packed, (SIDE, SIDE)).unwrap();
    let depth = memory.target(TargetFormat::Depth, (SIDE, SIDE)).unwrap();
    let mut commands = backend.commands().unwrap();
    let into = PassInto {
        colors: &[&target],
        layer: 0,
        load: false,
        keep_colors: true,
        viewport: None,
        depth: Some((&depth, DepthOps::default())),
        mips: &[],
    };

    commands
        .pass(&into, |pass| {
            pass.stencil_reference(1);
            draw(pass, &draws.red, Some([0, 0, 4, SIDE]));
            pass.scissor(Some([0, 0, 6, SIDE]));
            pass.clear_stencil().unwrap();
            pass.set_pipeline(&draws.yellow);
            pass.draw((0, 3), 1);
            pass.stencil_reference(1);
            draw(pass, &draws.white, Some([0, 0, 2, 2]));
        })
        .unwrap();
    backend.submit(commands).unwrap();

    target
}

/// The picture of `into_a_target`: the depth, the scissor and the colors outlive the stencil's clearing
fn assert_into_a_target(picture: &[u8]) {
    let pixel = |x: usize, y: usize| picture[(y * SIDE as usize + x) * 4..][..4].to_vec();

    assert_eq!(pixel(0, 0), [255; 4], "white over the stencil cleared");
    assert_eq!(pixel(3, 6), [255, 0, 0, 255], "yellow hidden by the depth of the red");
    assert_eq!(pixel(5, 6), [255, 255, 0, 255], "yellow within the scissor");
    assert_eq!(pixel(7, 6), [0; 4], "nothing out of the scissor");
}

/// A fragment that is white where the array bound holds three numbers, and reads a depth and a volume its group leaves
/// empty
#[cfg(feature = "reflect")]
const LENGTH: &str = "
@group(0) @binding(1) var<storage, read> values: array<u32>;
@group(0) @binding(2) var sun: texture_depth_2d;
@group(0) @binding(3) var volume: texture_3d<i32>;
@vertex fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
  return vec4<f32>(f32((i << 1u) & 2u) * 2.0 - 1.0, f32(i & 2u) * 2.0 - 1.0, 0.5, 1.0);
}
@fragment fn fragment() -> @location(0) vec4<f32> {
  let empty = textureLoad(sun, vec2<i32>(0), 0) + f32(textureLoad(volume, vec3<i32>(0), 0).x);

  return vec4<f32>(f32(arrayLength(&values) == 3u), min(empty, 0.0), 0.0, 1.0);
}";

/// `LENGTH` drawn over a target with an array of three numbers; the target's image
#[cfg(feature = "reflect")]
fn length_drawn<B: Backend>(backend: &B) -> Image {
    let values = backend.memory().buffer(isard_rhi::memory::BufferUse::Storage, &[0; 12]);

    over_a_target(backend, LENGTH, &[(None, Group::tables(&[Some(values.object())]))])
}

/// A fragment that reads the centers of an image's texels, the image 2 × 2: from u = -0.75 and v = -0.75 in the top
/// left corner, half an image further at each pixel
#[cfg(feature = "reflect")]
const WRAPPED: &str = "
@group(0) @binding(1) var image: texture_2d<f32>;
@group(0) @binding(2) var linear: sampler;
@vertex fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
  return vec4<f32>(f32((i << 1u) & 2u) * 2.0 - 1.0, f32(i & 2u) * 2.0 - 1.0, 0.5, 1.0);
}
@fragment fn fragment(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
  return textureSample(image, linear, at.xy * 0.5 - 1.0);
}";

/// The texels of `WRAPPED`'s image
#[cfg(feature = "reflect")]
const TEXELS: [[[u8; 4]; 2]; 2] = [
    [[255, 0, 0, 255], [0, 255, 0, 255]],
    [[0, 0, 255, 255], [255, 255, 255, 255]],
];

/// How the image is read in the top half of the target, then in the bottom half
#[cfg(feature = "reflect")]
const WRAPS: [[Wrap; 2]; 2] = [[Wrap::Repeat, Wrap::Mirror], [Wrap::Clamp, Wrap::Repeat]];

/// `WRAPPED` drawn over a target, the same image wrapped as `WRAPS`; the target's image
#[cfg(feature = "reflect")]
fn wrapped_drawn<B: Backend>(backend: &B) -> Image {
    let image = backend
        .memory()
        .image(TEXELS.as_flattened().as_flattened(), (2, 2), false)
        .unwrap();
    let group = Group::tables(&[Some(image.object())]);
    let [top, bottom] = WRAPS.map(|wrap| group.wrapped(wrap));

    over_a_target(
        backend,
        WRAPPED,
        &[
            (Some([0, 0, SIDE, SIDE / 2]), top),
            (Some([0, SIDE / 2, SIDE, SIDE / 2]), bottom),
        ],
    )
}

/// The picture of `wrapped_drawn`: each pixel the texel its wrap leads to
#[cfg(feature = "reflect")]
fn assert_wrapped(picture: &[u8]) {
    // The texel of two read by each pixel along an axis: the image's own are at pixels 2 and 3
    let texel = |wrap, pixel: usize| match wrap {
        Wrap::Clamp => [0, 0, 0, 1, 1, 1, 1, 1][pixel],
        Wrap::Repeat => [0, 1, 0, 1, 0, 1, 0, 1][pixel],
        Wrap::Mirror => [1, 0, 0, 1, 1, 0, 0, 1][pixel],
    };

    for (k, drawn) in picture.as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = (k % SIDE as usize, k / SIDE as usize);
        let [u, v] = WRAPS[y / (SIDE as usize / 2)];
        let expected = TEXELS[texel(v, y)][texel(u, x)];

        // Filtered between texels, at the center of one: a level of rounding at most
        assert!(
            drawn.iter().zip(expected).all(|(&a, b)| a.abs_diff(b) <= 1),
            "pixel {x}, {y}: {drawn:?}, not {expected:?}"
        );
    }
}

/// `wgsl` (its `vertex` and `fragment`) drawn over a target with each group in turn, within its scissor; the target's
/// image
#[cfg(feature = "reflect")]
fn over_a_target<B: Backend>(backend: &B, wgsl: &str, groups: &[(Option<[u32; 4]>, Group<'_>)]) -> Image {
    let (pipelines, memory) = (backend.pipelines(), backend.memory());
    let module = pipelines
        .module(wgsl, &isard_rhi::reflect::reflect(wgsl).unwrap(), &[])
        .unwrap();
    let screen = Vertices {
        buffers: &[],
        topology: Topology::Triangles,
        front: Winding::Counterclockwise,
        cull: false,
    };
    let target = Attachments {
        colors: &[ColorFormat::Target(TargetFormat::Packed)],
        depth: None,
        samples: 1,
    };
    let step = Step {
        vertex: "vertex",
        fragment: "fragment",
        depth_write: false,
        compare: Compare::Always,
        stencil: Stencil::None,
        colors: true,
        blend: Blend::Replace,
    };
    let pipeline = pipelines.pipeline(&module, screen, target, &step).unwrap();
    let image = memory.target(TargetFormat::Packed, (SIDE, SIDE)).unwrap();
    let mut commands = backend.commands().unwrap();
    let into = PassInto {
        colors: &[&image],
        layer: 0,
        load: false,
        keep_colors: true,
        viewport: None,
        depth: None,
        mips: &[],
    };

    commands
        .pass(&into, |pass| {
            for (scissor, group) in groups {
                pass.scissor(*scissor);
                pass.set_pipeline(&pipeline);
                pass.bind(&module, 0, group);
                pass.draw((0, 3), 1);
            }
        })
        .unwrap();
    backend.submit(commands).unwrap();

    image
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
    use isard_rhi::memory::{BlockFormat, ImageLevel};
    use isard_rhi::wgpu::device::Device;
    use isard_rhi::wgpu::frame::{Output, Wgpu};
    use std::task::{Context, Poll, Waker};

    /// wgpu drawing frames of 8 × 8, four samples a pixel; None without an adapter (never in CI)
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
            .inspect_err(|error| {
                // In CI a failure, where every test would pass undrawn
                assert!(std::env::var_os("CI").is_none(), "no wgpu adapter: {error}");
                eprintln!("skipped: no wgpu adapter ({error})");
            })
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
    fn a_frame_drawn_into_an_image_leaves_its_output_to_the_last_pass() {
        let Some(backend) = backend() else {
            return;
        };

        into_an_image(&backend, Output::Target);
        assert_last_alone(&backend.device.read_target().unwrap());
    }

    /// `image` read back once the GPU has drawn it
    fn read_back(backend: &Wgpu, image: &Image) -> Vec<u8> {
        let read = backend.memory().read(image, (0, 0, SIDE, SIDE));

        backend.submit(backend.commands().unwrap()).unwrap();
        backend.device.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        backend.memory().take(&read).unwrap().unwrap()
    }

    #[test]
    fn a_stencil_cleared_in_a_target_s_pass_keeps_its_depth_and_its_scissor() {
        let Some(backend) = backend() else {
            return;
        };

        assert_into_a_target(&read_back(&backend, &into_a_target(&backend)));
    }

    #[cfg(feature = "reflect")]
    #[test]
    fn a_draw_reads_the_length_of_its_array() {
        let Some(backend) = backend() else {
            return;
        };

        assert_eq!(read_back(&backend, &length_drawn(&backend))[..4], [255, 0, 0, 255]);
    }

    #[cfg(feature = "reflect")]
    #[test]
    fn an_image_is_read_past_its_edges_as_its_group_wraps_it() {
        let Some(backend) = backend() else {
            return;
        };

        assert_wrapped(&read_back(&backend, &wrapped_drawn(&backend)));
    }

    /// Whether the GPU refuses commands drawing into `view`: its texture is destroyed
    fn refused(backend: &Wgpu, view: &wgpu::TextureView) -> bool {
        let device = &backend.device.device;
        let errors = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());

        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations::default(),
            })],
            ..Default::default()
        }));
        backend.device.queue.submit([encoder.finish()]);

        match std::pin::pin!(errors.pop()).poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(error) => error.is_some(),
            Poll::Pending => unreachable!("natively the errors are there at once"),
        }
    }

    #[test]
    fn an_image_given_back_is_destroyed_by_the_release_though_a_view_of_it_is_held() {
        let Some(backend) = backend() else {
            return;
        };
        let image = backend
            .memory()
            .target(TargetFormat::Packed, (SIDE, SIDE))
            .expect("a target");
        let view = backend.attachment(&image).expect("a live image");

        drop(image);
        assert!(!refused(&backend, &view), "kept until the release");
        backend.memory().release();
        assert!(refused(&backend, &view));
    }

    #[test]
    fn the_frames_former_targets_are_destroyed_when_its_size_changes() {
        let Some(mut backend) = backend() else {
            return;
        };
        let samples = backend.device.msaa.clone().expect("four samples a pixel");

        backend.device.resize_frame((SIDE, SIDE));
        assert!(!refused(&backend, &samples), "the same size: kept");
        backend.device.resize_frame((2 * SIDE, SIDE));
        assert!(refused(&backend, &samples));
    }

    #[test]
    fn an_image_given_back_before_a_frame_leaves_its_mipmaps_out_of_the_next_commands() {
        let Some(backend) = backend() else {
            return;
        };
        let image = backend
            .memory()
            .image(&[255; 4 * 4 * 4], (4, 4), true)
            .expect("an image");

        // No frame drawn meanwhile (a hidden canvas): the commands sent next do not name it, or the device's report
        // panics
        drop(image);
        backend.memory().release();
        backend.submit(backend.commands().unwrap()).unwrap();
    }

    #[test]
    fn an_image_of_plain_colors_has_any_size() {
        let Some(backend) = backend() else {
            return;
        };
        let pixels = [255; 6 * 6 * 4];
        let level = |size| {
            [ImageLevel {
                size,
                data: &pixels[..],
            }]
        };

        // Read by no pass: wgpu says at once what it refuses of its texture, and the device's report panics
        assert!(backend.memory().compressed(BlockFormat::Rgba8, &level((6, 6))).is_ok());
        assert!(backend.memory().compressed(BlockFormat::Rgba8, &level((9, 4))).is_ok());
    }

    #[test]
    fn targets_past_the_gpu_s_layers_are_an_error() {
        let Some(backend) = backend() else {
            return;
        };
        let targets = |layers| {
            backend
                .memory()
                .target_layers(TargetFormat::Colors, (4, 4), layers, false)
        };

        assert!(targets(1).is_ok());
        assert!(targets(100_000).is_err());
    }

    #[test]
    fn a_buffer_of_a_few_bytes_keeps_them() {
        let Some(backend) = backend() else {
            return;
        };
        let memory = backend.memory();
        let buffer = memory.buffer(isard_rhi::memory::BufferUse::Instances, &[1, 2, 3]);
        let read = memory.read_buffer(&buffer);

        backend.submit(backend.commands().unwrap()).unwrap();
        backend.device.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        assert_eq!(memory.take(&read), Some(Ok(vec![1, 2, 3, 0])));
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
    use isard_rhi::metal::frame::{Metal, Output};

    #[test]
    fn a_frame_is_drawn_the_same_in_one_pass_or_two() {
        let Some(backend) = Metal::headless((SIDE, SIDE)) else {
            eprintln!("no Metal device");
            return;
        };
        let draws = Draws::new(backend.pipelines());

        for measured in [false, true] {
            let mut commands = backend.begin(Output::Target).unwrap().unwrap();

            draws.frame(&mut commands, measured);
            backend.submit(commands).unwrap();
            assert_drawn(&backend.read_target().unwrap());
        }
    }

    #[test]
    fn a_frame_drawn_into_an_image_leaves_its_output_to_the_last_pass() {
        let Some(backend) = Metal::headless((SIDE, SIDE)) else {
            eprintln!("no Metal device");
            return;
        };
        let image = into_an_image(&backend, Output::Target);

        assert_last_alone(&backend.read_target().unwrap());

        let drawn = backend.memory().read(&image, (0, 0, SIDE, SIDE));

        backend.submit(backend.commands().unwrap()).unwrap();
        backend.finish().unwrap();
        assert_drawn(&backend.memory().take(&drawn).unwrap().unwrap());
    }

    /// `image` read back once the GPU has drawn it
    fn read_back(backend: &Metal, image: &Image) -> Vec<u8> {
        let read = backend.memory().read(image, (0, 0, SIDE, SIDE));

        backend.submit(backend.commands().unwrap()).unwrap();
        backend.finish().unwrap();
        backend.memory().take(&read).unwrap().unwrap()
    }

    #[test]
    fn a_stencil_cleared_in_a_target_s_pass_keeps_its_depth_and_its_scissor() {
        let Some(backend) = Metal::headless((SIDE, SIDE)) else {
            eprintln!("no Metal device");
            return;
        };

        assert_into_a_target(&read_back(&backend, &into_a_target(&backend)));
    }

    #[cfg(feature = "reflect")]
    #[test]
    fn a_draw_reads_the_length_of_its_array() {
        let Some(backend) = Metal::headless((SIDE, SIDE)) else {
            eprintln!("no Metal device");
            return;
        };

        assert_eq!(read_back(&backend, &length_drawn(&backend))[..4], [255, 0, 0, 255]);
    }

    #[cfg(feature = "reflect")]
    #[test]
    fn an_image_is_read_past_its_edges_as_its_group_wraps_it() {
        let Some(backend) = Metal::headless((SIDE, SIDE)) else {
            eprintln!("no Metal device");
            return;
        };

        assert_wrapped(&read_back(&backend, &wrapped_drawn(&backend)));
    }

    #[test]
    fn a_write_made_while_a_frame_is_recorded_is_seen_by_it() {
        let Some(backend) = Metal::headless((SIDE, SIDE)) else {
            eprintln!("no Metal device");
            return;
        };
        let uniforms = backend.memory().uniforms(16);
        let commands = backend.begin(Output::Target).unwrap().unwrap();

        backend.memory().write(&uniforms, 0, &[7; 16]);

        let read = backend.memory().read_buffer(&uniforms);

        backend.submit(commands).unwrap();
        backend.finish().unwrap();
        assert_eq!(backend.memory().take(&read), Some(Ok(vec![7; 16])));
    }

    #[test]
    fn a_frame_drawn_in_one_pass_takes_no_other() {
        let Some(backend) = Metal::headless((SIDE, SIDE)) else {
            eprintln!("no Metal device");
            return;
        };
        let mut commands = backend.begin(Output::Target).unwrap().unwrap();

        commands.frame_pass(Some(BLUE), None, |_| ()).unwrap();
        assert!(commands.frame_pass(None, None, |_| ()).is_err());
        backend.submit(commands).unwrap();
    }

    #[test]
    fn the_frames_are_timed_once_asked_for() {
        let Some(backend) = Metal::headless((SIDE, SIDE)) else {
            eprintln!("no Metal device");
            return;
        };
        let draws = Draws::new(backend.pipelines());
        let frame = || {
            let mut commands = backend.begin(Output::Target).unwrap().unwrap();

            draws.frame(&mut commands, false);
            backend.submit(commands).unwrap();
            backend.finish().unwrap();
        };

        frame();
        assert_eq!(backend.time(), None);
        backend.set_timed(true);
        frame();

        let (number, ms) = backend.time().unwrap();

        assert_eq!(number, 1);
        assert!((0.0..1000.0).contains(&ms), "{ms}");
    }
}
