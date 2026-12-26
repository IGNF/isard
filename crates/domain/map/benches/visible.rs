//! Benchmark of the squares of a network in view, drawn each frame. `cargo bench -p isard-map --bench visible`

use criterion::{Criterion, criterion_group, criterion_main};
use glam::DVec2;
use isard_graphic_engine::scene::pieces::{self, Lines};
use isard_map::camera::Camera;
use isard_map::camera::visible;
use std::hint::black_box;

/// A grid of streets, `n` × `rows` nodes 2e-6 apart, each edge bent through a middle point
fn network(n: u32, rows: u32) -> (Vec<DVec2>, Vec<u32>, Vec<u32>, Vec<DVec2>) {
    let nodes: Vec<DVec2> = (0..n * rows)
        .map(|k| DVec2::new(0.5 + f64::from(k % n) * 2e-6, 0.3 + f64::from(k / n) * 2e-6))
        .collect();
    let mut edges = Vec::new();
    let (mut start, mut points) = (vec![0u32], Vec::new());

    for k in 0..n * rows {
        for b in [k + 1, k + n] {
            if (b == k + 1 && k % n + 1 < n) || (b == k + n && b < n * rows) {
                edges.extend([k, b]);

                let (pa, pb) = (nodes[k as usize], nodes[b as usize]);

                points.extend([pa, (pa + pb) / 2.0 + DVec2::splat(3e-7), pb]);
                start.push(points.len() as u32);
            }
        }
    }

    (nodes, edges, start, points)
}

fn pieces_in_view(c: &mut Criterion) {
    // About 200,000 edges with their lines
    let (nodes, edges, start, points) = network(400, 250);
    let lines = Lines {
        start: &start,
        points: &points,
    };
    let built = pieces::build(&nodes, &edges, Some(&lines), DVec2::new(0.5, 0.3));
    let mut camera = Camera::new(0.0, 0.0, 17.0);

    camera.width = 1920.0;
    camera.height = 1080.0;
    camera.center = DVec2::new(0.5004, 0.3002);
    camera.pitch = 60.0;

    let view = camera.view();

    let mut group = c.benchmark_group("pieces");

    group.sample_size(20);
    group.bench_function("visible", |b| {
        b.iter(|| visible::visible(&built.grid, &built.start, black_box(&view), (0.0, 0.0), 0.0));
    });
    group.finish();
}

criterion_group!(benches, pieces_in_view);
criterion_main!(benches);
