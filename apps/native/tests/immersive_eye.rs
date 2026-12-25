//! An immersive session's eye laid into the session's layer (`renderer::immersive`) by each backend through the one
//! renderer (`renderer::frame::nodes`): the eye's image over the layer, a controller's ray and its mark on the ground
//! over it, compared with `data/pictures/immersive-eye.png`. Without a GPU of the backend's, a test says so and passes.
//! `ISARD_UPDATE_PICTURES=1` writes the picture again.

#[path = "scenes/comparison.rs"]
#[expect(dead_code, reason = "the picture here has a place of its own")]
mod comparison;

use comparison::{HEIGHT, MAX_DIFF, THRESHOLD, WIDTH, color_delta};
use glam::DMat4;
use isard_graphic_engine::renderer::draw::Pass;
use isard_graphic_engine::renderer::frame::nodes::Renderer;
use isard_graphic_engine::renderer::graph::{Drawn, Part, Target};
use isard_graphic_engine::renderer::immersive::LaidEye;
use isard_graphic_engine::renderer::material::{EyeLayer, RAY_VERTEX_BYTES};
use isard_graphic_engine::renderer::view::NO_CLIP;
use isard_map::camera::Camera;
use isard_map::camera::eyes::{RAY_VERTEX, ray_vertices};
use isard_rhi::encode::Backend;
use isard_rhi::memory::TargetFormat;
use std::path::PathBuf;

/// The side of the eye's image (pixels), stretched over the layer
const EYE: u32 = 48;

/// The eye's image: red on the left, green on the right, blue added in the lower half
fn eye_pixels() -> Vec<u8> {
    let half = EYE / 2;

    (0..EYE)
        .flat_map(|y| (0..EYE).map(move |x| (x < half, y >= half)))
        .flat_map(|(left, low)| {
            [
                if left { 255 } else { 0 },
                if left { 0 } else { 255 },
                if low { 255 } else { 0 },
                255,
            ]
        })
        .collect()
}

/// The eye and a ray ending on the ground, laid over a layer of `WIDTH` by `HEIGHT`: RGBA8, rows from the top. `wait`:
/// for the GPU
fn laid<B: Backend>(backend: &B, wait: impl Fn(&B)) -> Vec<u8> {
    let gpu = backend.memory();
    let image = gpu.image(&eye_pixels(), (EYE, EYE), false).unwrap();
    // RGBA8 read back
    let layer = gpu.target(TargetFormat::Packed, (WIDTH, HEIGHT)).unwrap();
    let projection = glam::dcamera::rh::proj::opengl::perspective(90_f64.to_radians(), 1.0, 0.01, 100.0);
    let rays = ray_vertices(
        (projection, DMat4::IDENTITY),
        &[0.1, -0.15, -0.2, -0.2, -0.3, -0.6, 1.0],
    );
    let mut eye = LaidEye::default();
    // No material here reads the view
    let view = Camera::new(0.0, 0.0, 0.0).view();

    eye.prepare(gpu, &image, EyeLayer::Rgba8, &rays);

    // Copied by the commands drawing it
    let read = gpu.read(&layer, (0, 0, WIDTH, HEIGHT));

    Renderer::default()
        .draw_off_frame(
            backend,
            &[Drawn {
                view: &view,
                off_camera: false,
                clip: NO_CLIP,
                target: Some(Target::new(vec![&layer], None)),
                parts: vec![Part {
                    node: "eye",
                    pass: Pass::Offscreen,
                    lists: vec![eye.listed()],
                    copies: &[],
                }],
            }],
        )
        .unwrap();

    (0..1000)
        .find_map(|_| {
            wait(backend);
            gpu.take(&read)
        })
        .expect("the layer read back")
        .unwrap()
}

/// `drawn` on `backend` is the picture kept
fn assert_picture(backend: &str, drawn: &[u8]) {
    let kept = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data/pictures/immersive-eye.png");

    if std::env::var_os("ISARD_UPDATE_PICTURES").is_some() {
        write_png(&kept, drawn);
    }
    write_png(
        &PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{backend}-immersive-eye.png")),
        drawn,
    );

    let file = std::io::BufReader::new(std::fs::File::open(&kept).unwrap());
    let mut reader = png::Decoder::new(file).read_info().unwrap();
    let mut expected = vec![0; reader.output_buffer_size().unwrap()];

    reader.next_frame(&mut expected).unwrap();
    assert_eq!(expected.len(), drawn.len(), "another size");

    let apart = drawn
        .as_chunks::<4>()
        .0
        .iter()
        .zip(expected.as_chunks::<4>().0)
        .filter(|(a, b)| color_delta(**a, **b) > 35_215.0 * THRESHOLD * THRESHOLD)
        .count() as f64
        / f64::from(WIDTH * HEIGHT);

    // The ray and its mark alone cover 0.7 % of it: a picture without them is refused
    assert!(apart <= MAX_DIFF / 10.0, "{:.3} % of the pixels apart", apart * 100.0);
}

fn write_png(path: &PathBuf, pixels: &[u8]) {
    let mut encoder = png::Encoder::new(std::fs::File::create(path).unwrap(), WIDTH, HEIGHT);

    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(pixels).unwrap();
}

#[test]
fn a_ray_s_vertices_are_the_material_s() {
    assert_eq!(RAY_VERTEX * size_of::<f32>(), RAY_VERTEX_BYTES as usize);
}

#[cfg(target_vendor = "apple")]
#[test]
fn an_eye_is_laid_the_ray_over_it_on_metal() {
    let Some(backend) = isard_rhi::metal::frame::Metal::headless((WIDTH, HEIGHT)) else {
        eprintln!("skipped: no Metal device");
        return;
    };

    assert_picture(
        "metal",
        &laid(&backend, |_| std::thread::sleep(std::time::Duration::from_millis(10))),
    );
}

#[test]
fn an_eye_is_laid_the_ray_over_it_on_wgpu() {
    use isard_rhi::wgpu::device::Device;
    use isard_rhi::wgpu::frame::Wgpu;

    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();

    descriptor.backends = wgpu::Backends::PRIMARY;

    let instance = wgpu::Instance::new(descriptor);
    let device = isard_system::native::block_on(Device::new(
        &instance,
        None,
        (WIDTH, HEIGHT),
        (true, wgpu::Limits::downlevel_defaults()),
        |error| panic!("{error}"),
    ));
    let backend = match device {
        Ok(device) => Wgpu::new(device).unwrap(),
        Err(error) => return eprintln!("skipped: no wgpu adapter ({error})"),
    };

    assert_picture(
        "wgpu",
        &laid(&backend, |wgpu| {
            wgpu.device.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        }),
    );
}
