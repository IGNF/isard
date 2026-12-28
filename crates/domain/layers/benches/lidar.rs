//! What decoding a point cloud's node into the GPU's vertices costs, in points a second: COPC chunks of Paris (`LiDAR
//! HD`, point format 6) and Autzen (format 7, colors), an EPT node's whole LAZ file, a Potree 2.0 node stored `DEFAULT`
//! (the lion's attributes, 50,000 points written here) and the lion's `BROTLI` node 46: `points::copc_vertices`,
//! `laz_file_vertices`, `potree_vertices`. Its names are those the decoding was measured under before it moved
//! into this crate, so that criterion compares them. `cargo bench -p isard-layers --features laz,brotli --bench
//! lidar`.

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use glam::DVec3;
use isard_geodesy::body;
use isard_graphic_engine::renderer::meshes::vertices::points::STRIDE;
use isard_layers::lidar::copc::{Copc, Head, Info, Key, parse_page};
use isard_layers::lidar::frame::PositionGrid;
use isard_layers::lidar::points::{self, Layout};
use isard_layers::lidar::{ept, potree};
use std::hint::black_box;

/// Degrees of longitude and latitude a CRS unit moves by, the cube's center placed at `AT` (as the decoding's
/// characterization test)
const DEGREES_PER_UNIT: [f64; 2] = [0.0137e-3, 0.009e-3];
const AT: [f64; 2] = [2.35, 48.853];

/// Points of the Potree node stored `DEFAULT`
const DEFAULT_POINTS: usize = 50_000;

/// A grid of 9 nodes a side over a cube (minimum corner, side) of a cloud of `info`, placed by the linear projection
fn grid(info: &Info, (min, side): ([f64; 3], f64)) -> PositionGrid {
    let (lo, hi) = ([min[0], min[1]], [min[0] + side, min[1] + side]);
    let lonlat = |[x, y]: [f64; 2]| {
        [
            AT[0] + (x - info.center[0]) * DEGREES_PER_UNIT[0],
            AT[1] + (y - info.center[1]) * DEGREES_PER_UNIT[1],
        ]
    };
    let [lon, lat] = lonlat([lo[0] + side / 2.0, lo[1] + side / 2.0]);
    let anchor = body::to_ecef(lon, lat, 0.0);
    let nodes = PositionGrid::nodes(lo, hi, 9);

    PositionGrid {
        cubic: false,
        min: lo,
        max: hi,
        side: 9,
        vertical_scale: 1.0,
        base: nodes
            .iter()
            .map(|&xy| {
                let [lon, lat] = lonlat(xy);

                body::to_ecef(lon, lat, 0.0) - anchor
            })
            .collect::<Vec<DVec3>>(),
        up: nodes
            .iter()
            .map(|&xy| {
                let [lon, lat] = lonlat(xy);

                body::enu(lon, lat)[2]
            })
            .collect(),
    }
}

fn copc_head(bytes: &[u8]) -> Copc {
    match Copc::parse(bytes).expect("a COPC head") {
        Head::Ready(copc) => *copc,
        Head::More(_) => panic!("the whole head is there"),
    }
}

fn layout(copc: &Copc) -> Layout {
    Layout {
        format: copc.header.point_format,
        record_length: usize::from(copc.header.record_length),
        scale: copc.header.scale,
        offset: copc.header.offset,
    }
}

/// `count` records of the lion's attributes stored `DEFAULT`, their bytes varied
fn default_node(layout: &potree::Layout, count: usize) -> Vec<u8> {
    let record: usize = layout.attributes.iter().map(|&(_, size)| size).sum();

    (0..count * record)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 7) as u8)
        .collect()
}

fn decoding(c: &mut Criterion) {
    let mut group = c.benchmark_group("lidar::decode");
    let paris = copc_head(include_bytes!("../data/lidar/paris_header.bin"));
    let page = parse_page(include_bytes!("../data/lidar/paris_page.bin")).expect("a page");
    let chunks: [(&str, Key, &[u8]); 2] = [
        (
            "copc paris 4-4-10-1",
            Key {
                depth: 4,
                x: 4,
                y: 10,
                z: 1,
            },
            include_bytes!("../data/lidar/paris_4-4-10-1.laz"),
        ),
        (
            "copc paris 5-23-24-1",
            Key {
                depth: 5,
                x: 23,
                y: 24,
                z: 1,
            },
            include_bytes!("../data/lidar/paris_5-23-24-1.laz"),
        ),
    ];

    for (name, key, chunk) in chunks {
        let count = page
            .iter()
            .find(|e| e.key == key)
            .and_then(|e| u32::try_from(e.count).ok())
            .expect("the node in the page");
        let grid = grid(&paris.info, key.cube(&paris.info));
        let layout = layout(&paris);

        group.throughput(Throughput::Elements(u64::from(count)));
        group.bench_function(name, |b| {
            b.iter(|| points::copc_vertices(black_box(chunk), &paris.laz, &layout, &grid, count).expect("a chunk"));
        });
    }

    let autzen = copc_head(include_bytes!("../data/lidar/autzen_header.bin"));
    let autzen_grid = grid(&autzen.info, Key::ROOT.cube(&autzen.info));
    let autzen_layout = layout(&autzen);
    let autzen_chunk: &[u8] = include_bytes!("../data/lidar/autzen_5-16-2-1.laz");

    group.throughput(Throughput::Elements(121));
    group.bench_function("copc autzen 5-16-2-1", |b| {
        b.iter(|| {
            points::copc_vertices(black_box(autzen_chunk), &autzen.laz, &autzen_layout, &autzen_grid, 121)
                .expect("a chunk")
        });
    });

    let usgs = ept::parse(include_bytes!("../data/lidar/ept_usgs.json")).expect("an EPT");
    let usgs_grid = grid(&usgs.info, Key::ROOT.cube(&usgs.info));
    let file: &[u8] = include_bytes!("../data/lidar/ept_usgs_2-0-2-2.laz");
    let file_points = points::laz_file_vertices(file, &usgs_grid).expect("a LAZ file").len() / STRIDE;

    group.throughput(Throughput::Elements(file_points as u64));
    group.bench_function("laz file ept 2-0-2-2", |b| {
        b.iter(|| points::laz_file_vertices(black_box(file), &usgs_grid).expect("a LAZ file"));
    });

    let lion = potree::parse(include_bytes!("../data/lidar/potree_lion_metadata.json")).expect("a Potree 2.0");
    let lion_grid = grid(&lion.info, Key::ROOT.cube(&lion.info));
    let default_layout = potree::Layout {
        brotli: false,
        ..lion.layout.clone()
    };
    let default_bytes = default_node(&default_layout, DEFAULT_POINTS);

    group.throughput(Throughput::Elements(DEFAULT_POINTS as u64));
    group.bench_function("potree default 50000", |b| {
        b.iter(|| {
            points::potree_vertices(
                black_box(&default_bytes),
                &default_layout,
                &lion_grid,
                DEFAULT_POINTS as u32,
            )
            .expect("a node")
        });
    });

    let node46: &[u8] = include_bytes!("../data/lidar/potree_lion_node46.bin");

    group.throughput(Throughput::Elements(9));
    group.bench_function("potree brotli lion 46", |b| {
        b.iter(|| points::potree_vertices(black_box(node46), &lion.layout, &lion_grid, 9).expect("a node"));
    });
    group.finish();
}

criterion_group!(benches, decoding);
criterion_main!(benches);
