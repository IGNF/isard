//! What picking the instances a view shows costs at every frame of a drag (`city::models::InstanceSpheres::visible`),
//! against working out their spheres again each time (`visible`, as the trees did until their spheres were kept): a
//! hundred thousand trees around Fontainebleau seen tilted at zoom 16.
//! `cargo bench -p isard-layers --bench models`.

use criterion::{Criterion, criterion_group, criterion_main};
use isard_layers::city::models::{Instance, InstanceSpheres, visible};
use isard_map::camera::Camera;
use std::hint::black_box;

fn trees(c: &mut Criterion) {
    let mut group = c.benchmark_group("models::visible");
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
    let spheres = InstanceSpheres::new(&instances, &altitude, 10.0);

    group.bench_function("spheres again each frame", |b| {
        b.iter(|| visible(black_box(&instances), &altitude, 10.0, (&view, 400.0)));
    });
    group.bench_function("spheres kept", |b| {
        b.iter(|| black_box(&spheres).visible((&view, 400.0)));
    });
    group.finish();
}

criterion_group!(benches, trees);
criterion_main!(benches);
