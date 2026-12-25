//! The poles' images on Metal (`Material::Caps`, `renderer::polar_caps`): the globe seen from above the north pole,
//! then from below the south one, their images over its sphere, compared with the pictures kept in `data/`, drawn by
//! Metal and read by eye. Without Metal, a test says so and passes. `ISARD_UPDATE_PICTURES=1` writes the pictures
//! again.

#![cfg(target_vendor = "apple")]

use isard_graphic_engine::renderer::ground::Grid;
use isard_graphic_engine::renderer::polar_caps::PolarCaps;
use isard_layers::backdrop::{Backdrop, depth};
use isard_map::camera::Camera;
use isard_metal::draw::Renderer;
use isard_rhi::memory::{ArrayFormat, Gpu};
use std::path::PathBuf;
use std::rc::Rc;

const SIZE: (u32, u32) = (320, 240);
const BLACK: [f64; 4] = [0.0, 0.0, 0.0, 1.0];
/// The side of the poles' images (pixels)
const IMAGE: u32 = 256;
/// The most two colors' channels are apart, one picture to another drawn on another GPU
const APART: u8 = 8;
/// The share of the pixels allowed further apart (the caps' edge)
const MAX_DIFF: f64 = 0.002;

/// A pole's image: a quarter in each color, clockwise from the top left, and nothing in the middle: how it lies on the
/// globe, and that it is seen through
fn quarters(colors: [[u8; 4]; 4]) -> Vec<u8> {
    let half = IMAGE / 2;

    (0..IMAGE)
        .flat_map(|y| (0..IMAGE).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            let middle = x.abs_diff(half).max(y.abs_diff(half)) < IMAGE / 16;

            match (middle, x < half, y < half) {
                (true, ..) => [0; 4],
                (_, true, true) => colors[0],
                (_, false, true) => colors[1],
                (_, false, false) => colors[2],
                (_, true, false) => colors[3],
            }
        })
        .collect()
}

/// The globe seen above `latitude`, both poles' images over its sphere, at an opacity and a saturation
fn picture(renderer: &Renderer, latitude: f64, look: (f32, f32)) -> Vec<u8> {
    let gpu = renderer.memory();
    let grid = Rc::new(Grid::new(gpu));
    let images = gpu.array(ArrayFormat::Rgba8, IMAGE, 2).unwrap();
    let (red, green, blue, yellow) = (
        [220, 40, 40, 255],
        [40, 180, 60, 255],
        [40, 80, 220, 255],
        [240, 220, 40, 255],
    );

    gpu.write_array(&images, 0, &quarters([red, green, blue, yellow]));
    gpu.write_array(&images, 1, &quarters([yellow, blue, green, red]));

    let mut camera = Camera::new(0.0, latitude, -0.6);

    camera.globe = true;
    (camera.width, camera.height) = (f64::from(SIZE.0), f64::from(SIZE.1));

    let view = camera.view();
    let mut backdrop = Backdrop::new(gpu, grid.clone());
    let mut caps = PolarCaps::new(gpu, grid, images);

    backdrop.prepare(gpu, &view, depth(&view, None));
    caps.prepare(gpu, look, [true, true]);

    let over = caps.over(backdrop.draws.globe_uniforms());

    renderer
        .draw(
            &view,
            &[(backdrop.draws.list(), &backdrop.draws), (caps.list(), &over)],
            BLACK,
            SIZE,
        )
        .unwrap()
}

/// `drawn` is the picture `name` kept
fn assert_picture(name: &str, drawn: &[u8]) {
    let kept = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("data/pictures/{name}.png"));

    if std::env::var_os("ISARD_UPDATE_PICTURES").is_some() {
        write_png(&kept, drawn);
    }
    write_png(
        &PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("metal-{name}.png")),
        drawn,
    );

    let file = std::io::BufReader::new(std::fs::File::open(&kept).unwrap());
    let mut reader = png::Decoder::new(file).read_info().unwrap();
    let mut expected = vec![0; reader.output_buffer_size().unwrap()];

    reader.next_frame(&mut expected).unwrap();
    assert_eq!(expected.len(), drawn.len(), "{name}: another size");

    let apart = drawn
        .as_chunks::<4>()
        .0
        .iter()
        .zip(expected.as_chunks::<4>().0)
        .filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > APART))
        .count() as f64
        / f64::from(SIZE.0 * SIZE.1);

    assert!(apart <= MAX_DIFF, "{name}: {:.2} % of the pixels apart", apart * 100.0);
}

fn write_png(path: &PathBuf, pixels: &[u8]) {
    let mut encoder = png::Encoder::new(std::fs::File::create(path).unwrap(), SIZE.0, SIZE.1);

    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(pixels).unwrap();
}

#[test]
fn the_poles_images_lie_on_the_globe() {
    let Some(renderer) = Renderer::new() else {
        eprintln!("skipped: no Metal device");
        return;
    };

    assert_picture("polar-cap-north", &picture(&renderer, 85.0, (1.0, 1.0)));
    // Half seen through, half its saturation
    assert_picture("polar-cap-south", &picture(&renderer, -85.0, (0.5, 0.5)));
}
