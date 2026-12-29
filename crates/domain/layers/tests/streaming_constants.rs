//! What the streaming's constants change, counted on the tiles that real views of a raster source want. The figures are
//! those the constants' docs quote (`isard_graphic_engine::streaming`). They count tiles and requests, and time nothing.

use isard_graphic_engine::streaming::{COVER_LEVELS, Motion, Streaming};
use isard_map::camera::Camera;
use isard_map::camera::tiles::{ReliefTops, StreamedTiles, TileMeasure, key_tile};
use isard_map::ground::pyramid::{RASTER_PIXELS, XyzSource};

/// A flat map `width` by `height` CSS pixels large over Lyon, at `zoom` and `pitch` (degrees)
fn camera((width, height): (f64, f64), zoom: f64, pitch: f64) -> Camera {
    let mut camera = Camera::new(4.8, 45.7, zoom);

    camera.width = width;
    camera.height = height;
    camera.pitch = pitch;

    camera
}

/// The streaming of a raster source just after its first update at `camera`, nothing loaded
fn streamed(camera: &Camera, cover_levels: u32) -> Streaming<()> {
    let view = camera.view();
    let source = XyzSource {
        first_level: 0,
        deepest: 19,
        refine_pixels: RASTER_PIXELS,
    };
    let measure = StreamedTiles {
        measure: TileMeasure::new(&view, ReliefTops::flat(), f64::INFINITY),
        key_tile,
        refine_pixels: RASTER_PIXELS,
        first_level: source.first_level,
    };
    let mut streaming = Streaming::new(glam::DVec3::ZERO, 1.0, usize::MAX);

    streaming.max_requests = usize::MAX;
    streaming.policy.cover_levels = cover_levels;
    streaming.update(&source, &measure, Motion::ARRIVED, 0.0);

    streaming
}

#[test]
fn a_level_higher_for_the_covers_asks_for_fewer_of_them() {
    let camera = camera((1920.0, 1080.0), 14.3, 60.0);
    let wanted = streamed(&camera, 0).wanted().len();
    let covers = [1, 2, 3, 4].map(|levels| streamed(&camera, levels).take_work().load.len() - wanted);

    assert_eq!(wanted, 79);
    assert_eq!(covers, [27, 17, 9, 5]);
    assert_eq!(covers[COVER_LEVELS as usize - 1], 17);
}

#[test]
fn the_most_nodes_selected_is_reached_only_on_a_4k_screen_at_the_steepest_pitch() {
    let most = |size, pitch| {
        (0..40)
            .map(|tenth| {
                streamed(&camera(size, 12.0 + f64::from(tenth) * 0.1, pitch), 0)
                    .wanted()
                    .len()
            })
            .max()
    };

    assert_eq!(most((1920.0, 1080.0), 70.0), Some(141));
    assert_eq!(most((2560.0, 1440.0), 70.0), Some(216));
    assert_eq!(most((3840.0, 2160.0), 60.0), Some(276));
    // Stopped at 400, plus the last node refined, whose four children take its place
    assert_eq!(most((3840.0, 2160.0), 70.0), Some(403));
}

/// Of the tiles that meet the square of 256 CSS pixels at the center of a 1920 by 1080 map, over a hundred places and
/// zooms, how many are among the first four asked for, and how many there are
fn at_the_center(pitch: f64) -> (usize, usize) {
    (0..100).fold((0, 0), |(first, all), step| {
        let mut camera = camera((1920.0, 1080.0), 14.0 + f64::from(step % 20) * 0.05, pitch);

        camera.center.x += f64::from(step) * 3.8e-6;

        let center = camera.center;
        let half = 128.0 / (512.0 * camera.zoom.exp2());
        let streaming = streamed(&camera, 0);
        let ranks: Vec<usize> = streaming
            .wanted()
            .iter()
            .enumerate()
            .filter(|&(_, &node)| {
                let (z, x, y) = key_tile(streaming.tree().key(node));
                let side = 0.5f64.powi(i32::from(z));
                let meets = |tile: u32, at: f64| {
                    let start = f64::from(tile) * side;

                    start < at + half && start + side > at - half
                };

                meets(x, center.x) && meets(y, center.y)
            })
            .map(|(rank, _)| rank)
            .collect();

        (
            first + ranks.iter().filter(|&&rank| rank < 4).count(),
            all + ranks.len(),
        )
    })
}

#[test]
fn the_four_urgent_requests_are_most_of_the_tiles_at_the_screens_center() {
    assert_eq!(at_the_center(0.0), (383, 462));
    assert_eq!(at_the_center(60.0), (381, 498));
}
