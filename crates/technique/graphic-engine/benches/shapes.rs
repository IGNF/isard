//! Benchmarks of what the feature and network layers' shapes are made of: a network cut in pieces, the triangulation of
//! fills, a street's pieces joined for its labels. `cargo bench -p isard-graphic-engine --bench shapes` (add a filter: `-- pieces`)

use criterion::{Criterion, criterion_group, criterion_main};
use glam::DVec2;
use isard_graphic_engine::scene::lines;
use isard_graphic_engine::scene::pieces::{self, Lines};
use isard_graphic_engine::scene::shapes::{self, Polygons};
use std::hint::black_box;

/// South-east of Paris (2.35° E, 48.85° N), in Mercator units of the world
const PARIS: DVec2 = DVec2::new(0.506_527_777_8, 0.344_056_265_7);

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

fn pieces_build(c: &mut Criterion) {
    // About 200,000 edges with their lines
    let (nodes, edges, start, points) = network(400, 250);
    let lines = Lines {
        start: &start,
        points: &points,
    };
    let mut group = c.benchmark_group("pieces");

    group.sample_size(20);
    group.bench_function("build 200k edges", |b| {
        b.iter(|| pieces::build(black_box(&nodes), &edges, Some(&lines), DVec2::new(0.5, 0.3)));
    });
    group.finish();
}

fn fill_triangulation(c: &mut Criterion) {
    // 2,500 squares with a hole, 300 m apart, south-east of Paris
    let step = 300.0 / 40_075_016.686;
    let o = PARIS;
    let (mut points, mut ring_start, mut polygon_start) = (Vec::new(), vec![0u32], vec![0u32]);

    for k in 0..2_500 {
        let p = o + DVec2::new(f64::from(k % 50), f64::from(k / 50)) * step;
        let s = step * 0.8;

        points.extend([p, p + DVec2::new(s, 0.0), p + DVec2::new(s, s), p + DVec2::new(0.0, s)]);
        ring_start.push(points.len() as u32);

        let q = p + DVec2::splat(s * 0.25);
        let h = s * 0.5;

        points.extend([q, q + DVec2::new(0.0, h), q + DVec2::new(h, h), q + DVec2::new(h, 0.0)]);
        ring_start.push(points.len() as u32);
        polygon_start.push(ring_start.len() as u32 - 1);
    }

    let polygons = Polygons {
        points: &points,
        ring_start: &ring_start,
        polygon_start: &polygon_start,
    };
    let (min, max) = (o, o + DVec2::splat(step * 50.0));
    let square = shapes::square_for(min, max);
    let mut group = c.benchmark_group("shapes 2.5k polygons");

    group.bench_function("triangulated", |b| b.iter(|| shapes::triangulate(black_box(&polygons))));
    group.bench_function("cut finer and chunked", |b| {
        b.iter(|| {
            let mut mesh = shapes::triangulate_in(black_box(&polygons), square);

            shapes::chunk(&mut mesh, square)
        });
    });
    group.finish();
}

/// `n` regular pentagons about 20 m wide, 30 m apart, south-east of Paris (the polygons of a building layer)
fn pentagons(n: u32) -> (Vec<DVec2>, Vec<u32>, Vec<u32>) {
    let step = 30.0 / 40_075_016.686;
    let o = PARIS;
    let side = f64::from(n).sqrt().ceil() as u32;
    let (mut points, mut ring_start, mut polygon_start) = (Vec::new(), vec![0u32], vec![0u32]);

    for k in 0..n {
        let c = o + DVec2::new(f64::from(k % side), f64::from(k / side)) * step;

        points.extend((0..5).map(|i| {
            let a = f64::from(i) * std::f64::consts::TAU / 5.0;

            c + DVec2::new(a.cos(), a.sin()) * step / 3.0
        }));
        ring_start.push(points.len() as u32);
        polygon_start.push(ring_start.len() as u32 - 1);
    }

    (points, ring_start, polygon_start)
}

fn fill_memory(c: &mut Criterion) {
    // 100,000 pentagons: 500,000 points. What a fill layer of them uploads, flat and in relief
    let (points, ring_start, polygon_start) = pentagons(100_000);
    let polygons = Polygons {
        points: &points,
        ring_start: &ring_start,
        polygon_start: &polygon_start,
    };
    let (min, max) = (points[0], *points.last().unwrap_or(&points[0]));
    let square = shapes::square_for(min.min(max), min.max(max));
    let mesh = shapes::triangulate_in(&polygons, square);
    let vertex = size_of::<shapes::Vertex>();
    let mb = |bytes: usize| bytes as f64 / 1e6;

    println!(
        "fill mesh of 100k pentagons: prism {} vertices, {} indices ({:.1} MB); flat {} vertices, {} indices ({:.1} MB)",
        mesh.vertices.len(),
        mesh.indices.len(),
        mb(mesh.vertices.len() * vertex + mesh.indices.len() * 4),
        mesh.top_vertices,
        mesh.top,
        mb(mesh.top_vertices * vertex + mesh.top * 4),
    );

    let mut group = c.benchmark_group("shapes 100k pentagons");

    group.sample_size(10);
    group.bench_function("triangulated and chunked", |b| {
        b.iter(|| {
            let mut mesh = shapes::triangulate_in(black_box(&polygons), square);

            shapes::chunk(&mut mesh, square)
        });
    });
    group.finish();
}

/// A street of a thousand pieces of ten points, given from its start (each piece put after the others) and from its end
/// (each put before them, the line joined so far copied)
fn street_joined(c: &mut Criterion) {
    let pieces = |last_first: bool| -> Vec<lines::Piece<()>> {
        (0..1000)
            .map(|k| if last_first { 999 - k } else { k })
            .map(|k| lines::Piece {
                text: "Rue".to_owned(),
                line: (0..=10).map(|i| DVec2::new(f64::from(k * 10 + i), 0.0)).collect(),
                label: (),
            })
            .collect()
    };
    let mut group = c.benchmark_group("street of 1000 pieces");

    for (name, last_first) in [("first to last", false), ("last to first", true)] {
        group.bench_function(name, |b| {
            b.iter_batched(|| pieces(last_first), lines::merge, criterion::BatchSize::SmallInput);
        });
    }
    group.finish();
}

criterion_group!(benches, street_joined, pieces_build, fill_triangulation, fill_memory);
criterion_main!(benches);
