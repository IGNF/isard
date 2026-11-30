//! Benchmarks of the hot paths of `isard-core`: tile selection, the pieces of a network, label placement, the
//! triangulation of fills, the geoid added to a tile of altitudes. `cargo bench -p isard-core` (add a filter: `cargo
//! bench -p isard-core -- select`)

use criterion::{Criterion, criterion_group, criterion_main};
use glam::DVec2;
use isard_core::cartography::symbols::collision::Grid;
use isard_core::cartography::symbols::{Labels, Scene, build, text_style};
use isard_core::mesh::pieces;
use isard_core::view::camera::Camera;
use isard_graphic_engine::scene::pieces::Lines;
use isard_graphic_engine::scene::shapes;
use isard_graphic_engine::scene::shapes::Polygons;
use std::hint::black_box;

fn camera(zoom: f64, pitch: f64, globe: bool) -> Camera {
    let mut c = Camera::new(2.35, 48.85, zoom);

    c.width = 1920.0;
    c.height = 1080.0;
    c.pitch = pitch;
    c.globe = globe;

    c
}

fn tile_selection(c: &mut Criterion) {
    let mut group = c.benchmark_group("tiles::select");

    for (name, camera) in [
        ("flat z14", camera(14.0, 0.0, false)),
        ("tilted z15 70°", camera(15.0, 70.0, false)),
        ("globe z3", camera(3.0, 30.0, true)),
    ] {
        let view = camera.view();

        group.bench_function(name, |b| {
            b.iter(|| isard_core::view::tiles::select(black_box(&view), 0, 19, 362.0));
        });
    }
    group.finish();
}

/// A Lambert-93 view's raster in its own grid: its tiles selected, then the window over each tile of the ground (what
/// a frame of the raster pass does for such a layer)
fn grid_windows(c: &mut Criterion) {
    use isard_core::cartography::grid::Grid;
    use isard_core::view::tiles::{Previous, select_lifted};
    use isard_geodesy::projection::Projection;

    let mut camera = camera(15.0, 60.0, false);

    camera.plane = Projection::from_epsg(2154);

    let view = camera.view();
    let grid = Grid::new(
        Projection::from_epsg(2154).unwrap(),
        DVec2::new(0.0, 12_000_000.0),
        209_715.2 * 256.0,
    );
    let none = (&isard_core::view::camera::ReliefTops::default(), &Previous::default());
    let ground = select_lifted(&view, (0, 19), 362.0, f64::INFINITY, none);

    c.bench_function("grid::select and windows, Lambert-93 z15 60°", |b| {
        b.iter(|| {
            let plan: Vec<_> = grid
                .select(black_box(&view), (6, 20), 362.0, f64::INFINITY, none)
                .into_iter()
                .map(|s| s.tile)
                .collect();

            ground
                .iter()
                .filter_map(|s| {
                    let footprint = grid.footprint(s.tile)?;
                    let level = grid.finest_over(footprint, &plan)?;

                    isard_core::cartography::window::window(footprint.0, footprint.1, level, |_| {
                        isard_core::raster::cache::Sample::NONE
                    })
                })
                .map(|w| w.texels().len())
                .sum::<usize>()
        });
    });
}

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
        b.iter(|| {
            isard_graphic_engine::scene::pieces::build(black_box(&nodes), &edges, Some(&lines), DVec2::new(0.5, 0.3))
        });
    });

    let built = isard_graphic_engine::scene::pieces::build(&nodes, &edges, Some(&lines), DVec2::new(0.5, 0.3));
    let mut camera = Camera::new(0.0, 0.0, 17.0);

    camera.width = 1920.0;
    camera.height = 1080.0;
    camera.center = DVec2::new(0.5004, 0.3002);
    camera.pitch = 60.0;

    let view = camera.view();

    group.bench_function("visible", |b| {
        b.iter(|| pieces::visible(&built.grid, &built.start, black_box(&view), (0.0, 0.0), 0.0));
    });
    group.finish();
}

/// A pseudo-random sequence in [0, 1), the same at every run
fn noise(count: usize) -> Vec<f64> {
    let mut state = 0x2545_f491_4f6c_dd1du64;

    (0..count)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;

            (state >> 11) as f64 / (1u64 << 53) as f64
        })
        .collect()
}

fn collision_placement(c: &mut Criterion) {
    // 5,000 labels of 40 to 160 × 14 px over a 1920 × 1080 screen
    let r = noise(15_000);
    let boxes: Vec<[f64; 4]> = r
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&[x, y, w]| {
            let (x, y) = (x * 1920.0, y * 1080.0);

            [x, y, x + 40.0 + w * 120.0, y + 14.0]
        })
        .collect();
    let mut grid = Grid::new(1920.0, 1080.0);

    c.bench_function("collision 5k labels", |b| {
        b.iter(|| {
            grid.reset(1920.0, 1080.0);

            boxes.iter().filter(|&&r| grid.place(black_box(r))).count()
        });
    });
}

fn label_placement(c: &mut Criterion) {
    // 5,000 texts along lines (40 to 160 × 14 px) over a 1920 × 1080 screen at zoom 16, fifty names among them each
    // shown once within 125 px, placed anew each time (the zoom a little apart from one time to the next, else the
    // placement before is taken again)
    let cameras = [camera(16.0, 0.0, false), camera(16.001, 0.0, false)];
    let views = cameras.each_ref().map(Camera::view);
    let r = noise(20_000);
    let (mut anchors, mut boxes, mut styles) = (Vec::new(), Vec::new(), Vec::new());

    for (i, &[x, y, w, _]) in r.as_chunks::<4>().0.iter().enumerate() {
        let at = cameras[0].center + DVec2::new((x - 0.5) * 1920.0, (y - 0.5) * 1080.0) / cameras[0].world_size();
        let half = (40.0 + w * 120.0) as f32 / 2.0;
        let mut style = text_style([0.0, 0.0, 0.0, 1.0], [1.0; 4], 1.0);

        // Along a line running east: flags TEXT and TEXT_ALONG, its direction
        style[9] = (64 | 256) as f32;
        style[10] = 1.0;
        // Its text's number and repeat distance
        style[37] = (i % 50 + 1) as f32;
        style[38] = 125.0;
        anchors.extend([at.x, at.y]);
        boxes.extend([-half, -7.0, half, 7.0]);
        styles.extend(style);
    }

    let mut labels = Labels::default();
    let mut grid = Grid::new(1920.0, 1080.0);
    let mut turn = 0;

    labels.set(build(&anchors, &boxes, &styles, &[], &[]).labels, 1, 0);
    c.bench_function("label placement 5k", |b| {
        b.iter(|| {
            let scene = Scene {
                camera: &cameras[turn],
                view: &views[turn],
                relief: None,
                copies: &[],
            };

            turn = 1 - turn;
            grid.reset(1920.0, 1080.0);
            black_box(labels.place_step(&scene, &mut grid, &mut || false));
            labels.commit();
        });
    });
}

fn fill_triangulation(c: &mut Criterion) {
    // 2,500 squares with a hole, 300 m apart, south-east of Paris
    let step = 300.0 / 40_075_016.686;
    let o = isard_core::view::camera::mercator(2.35, 48.85);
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
    let o = isard_core::view::camera::mercator(2.35, 48.85);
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

/// A relief tile's altitudes raised to the ellipsoid (`to_ellipsoid`: the geoid at each of its pixels), in a grid, in
/// one of the Antilles' with an island's over it, and far from all
fn geoid_tiles(c: &mut Criterion) {
    use isard_core::raster::TILE;
    use isard_core::relief::to_ellipsoid;
    use isard_core::view::tiles::TileId;

    let mut group = c.benchmark_group("relief::to_ellipsoid");
    let mut heights = vec![0.0_f32; (TILE * TILE) as usize];

    for (name, tile) in [
        ("Paris z12", TileId::new(12, 2074, 1409)),
        ("Guadeloupe z9", TileId::new(9, 168, 232)),
        ("Atlantic z12", TileId::new(12, 1706, 1550)),
    ] {
        group.bench_function(name, |b| b.iter(|| to_ellipsoid(black_box(tile), &mut heights)));
    }
    group.finish();
}

criterion_group!(
    benches,
    tile_selection,
    grid_windows,
    pieces_build,
    collision_placement,
    label_placement,
    fill_triangulation,
    fill_memory,
    geoid_tiles
);
criterion_main!(benches);
