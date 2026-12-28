//! Which feature layers a view shows: a fill past the antimeridian, a circle reaching into the view from a point out of
//! it, on flat ground.

use glam::DVec2;
use isard_graphic_engine::scene::shapes::Polygons;
use isard_layers::Frame;
use isard_layers::feature_layers::circles::CircleLayer;
use isard_layers::feature_layers::fills::FillLayer;
use isard_layers::feature_layers::style::{FeatureStyle, StyledFeatures};
use isard_map::camera::visible::layer_camera;
use isard_map::camera::{Camera, View};
use isard_rhi::memory::Numbers;

/// A camera of 1280 × 800 CSS pixels over the equator, from above
fn camera(lon: f64, zoom: f64) -> Camera {
    let mut camera = Camera::new(lon, 0.0, zoom);

    (camera.width, camera.height) = (1280.0, 800.0);

    camera
}

/// The frame of `camera`, whose view is `view`
fn frame<'a>(gpu: &'a Numbers, camera: &Camera, view: &'a View) -> Frame<'a> {
    Frame {
        camera: layer_camera(camera, view),
        ..Frame::of_view(gpu, view, 0.0)
    }
}

/// Longitudes and latitudes near the equator in Mercator (0-1)
fn mercator(lon: f64, lat: f64) -> DVec2 {
    DVec2::new(lon / 360.0 + 0.5, 0.5 - lat / 360.0)
}

/// Whether a fill between two meridians, a degree high, is drawn from `lon`
fn fill_drawn([west, east]: [f64; 2], lon: f64) -> bool {
    let gpu = Numbers::default();
    let points = [[west, 0.0], [east, 0.0], [east, 1.0], [west, 1.0]].map(|[x, y]| mercator(x, y));
    let polygons = Polygons {
        points: &points,
        ring_start: &[0, 4],
        polygon_start: &[0, 1],
    };
    let mut layer = FillLayer::new(&gpu, &polygons, &[0], 1).expect("a fill layer");
    let camera = camera(lon, 8.0);

    layer.prepare(&frame(&gpu, &camera, &camera.view()))
}

#[test]
fn a_fill_past_the_antimeridian_is_drawn_from_its_other_side() {
    // Zoom 8: 3.5° wide
    assert!(fill_drawn([179.0, 179.5], -179.5));
    assert!(fill_drawn([-179.5, -179.0], 179.5));
    assert!(!fill_drawn([170.0, 171.0], -179.5));
}

/// Whether a circle of `radius` CSS pixels whose center is `past` pixels right of the view's side is drawn
fn circle_drawn(radius: f64, past: f64) -> bool {
    let gpu = Numbers::default();
    let camera = camera(2.0, 10.0);
    // 512 CSS pixels at zoom 0 for the whole world
    let x = mercator(2.0, 0.0).x + (640.0 + past) / (512.0 * 1024.0);
    let mut layer = CircleLayer::new(&gpu, (&[x, 0.5], &[0]), 1).expect("a circle layer");
    let style = FeatureStyle::parse("circles", &format!(r#"{{ "color": "red", "radius": {radius} }}"#));
    let mut features = StyledFeatures::new(1);
    let (floats, _) = features.set_style(style.expect("a style"), 0.0);

    layer.features.set_style(&gpu, &floats);

    layer.prepare(&frame(&gpu, &camera, &camera.view()))
}

#[test]
fn a_circle_is_drawn_while_its_disc_reaches_into_the_view() {
    assert!(circle_drawn(200.0, 150.0));
    assert!(!circle_drawn(5.0, 150.0));
}
