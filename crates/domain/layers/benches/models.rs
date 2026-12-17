//! What a model layer's instances cost the CPU when the view changes (`city::models::blocks::InstanceBlocks::visible`:
//! the blocks a camera shows, their runs of the instances' buffer), and when the instances themselves change (the
//! blocks cut and the floats packed again): a hundred thousand trees around Fontainebleau seen tilted at zoom 16.
//! `cargo bench -p isard-layers --bench models`.

use criterion::{Criterion, criterion_group, criterion_main};
use isard_layers::city::models::blocks::InstanceBlocks;
use isard_layers::city::models::{Instance, instance_data};
use isard_map::camera::Camera;
use std::hint::black_box;

/// The Earth's circumference at the equator (metres)
const CIRCUMFERENCE: f64 = 40_075_016.685_578_5;

fn trees(c: &mut Criterion) {
    let mut group = c.benchmark_group("models");
    // 100,000 trees on a 316 × 316 grid some 3 m apart, around the view's center
    let instances: Vec<Instance> = (0..100_000)
        .map(|i| Instance {
            lon: 2.6615 + f64::from(i % 316 - 158) * 4e-5,
            lat: 48.4045 + f64::from(i / 316 - 158) * 3e-5,
            altitude: 0.0,
            heading: f64::from(i % 360),
            pitch: 0.0,
            roll: 0.0,
            scale: 1.0,
        })
        .collect();
    let mut camera = Camera::new(2.6615, 48.4045, 16.3);

    camera.width = 1280.0;
    camera.height = 800.0;
    camera.pitch = 72.0;

    let view = camera.view();
    let altitude = |_: usize| 0.0;
    let blocks = InstanceBlocks::new(&instances, &altitude, 10.0, CIRCUMFERENCE);

    group.bench_function("view changed: blocks picked", |b| {
        b.iter(|| black_box(&blocks).visible(&[(&view, 400.0)]));
    });
    group.bench_function("instances changed: blocks cut, floats packed", |b| {
        b.iter(|| {
            let blocks = InstanceBlocks::new(black_box(&instances), &altitude, 10.0, CIRCUMFERENCE);

            instance_data(&instances, blocks.order(), glam::DVec3::ZERO, blocks.origin(), |_| None)
        });
    });
    group.finish();
}

criterion_group!(benches, trees);
criterion_main!(benches);
