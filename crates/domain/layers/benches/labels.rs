//! The labels: the candidates of a dense tile (`labels::candidates`: the 1,397 labels of Liberty on a tile of Paris'
//! middle at zoom 16.2, as the characterization records them), the collision grid of the boxes taken on screen
//! (`isard-graphic-engine::renderer::collisions`) and a symbol layer's labels placed along their lines
//! (`labels::placement`). `cargo bench -p isard-layers --bench labels`.

use criterion::{Criterion, criterion_group, criterion_main};
use flate2::read::GzDecoder;
use glam::DVec2;
use isard_graphic_engine::renderer::collisions::BoxGrid;
use isard_layers::labels::candidates::{LabelStyle, LabelTile, candidates};
use isard_layers::labels::placement::{Labels, Scene, build, text_style};
use isard_layers::maplibre_style::json::Json;
use isard_layers::vector_tiles::mvt;
use isard_map::camera::Camera;
use std::hint::black_box;
use std::io::Read;

fn camera(zoom: f64) -> Camera {
    let mut c = Camera::new(2.35, 48.85, zoom);

    c.width = 1920.0;
    c.height = 1080.0;

    c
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
    let mut grid = BoxGrid::new(1920.0, 1080.0);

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
    let cameras = [camera(16.0), camera(16.001)];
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
    let mut grid = BoxGrid::new(1920.0, 1080.0);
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

/// A file the visual tests recorded, by its URL
fn recorded(url: &str) -> Vec<u8> {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
    let manifest = std::fs::read_to_string(format!("{root}/tests/visual/fixtures/manifest.json")).expect("manifest");
    let manifest = Json::parse(&manifest).expect("JSON");
    let Some(Json::Object(entries)) = Some(&manifest) else {
        panic!("a manifest is an object");
    };
    let (key, _) = entries
        .iter()
        .find(|(_, e)| e.get("url").and_then(Json::as_str) == Some(url) && e.get("range").is_none())
        .expect("recorded");
    let mut bytes = Vec::new();

    GzDecoder::new(std::fs::File::open(format!("{root}/tests/visual/fixtures/{key}.gz")).expect("file"))
        .read_to_end(&mut bytes)
        .expect("gzip");

    bytes
}

fn tile_candidates(c: &mut Criterion) {
    let style =
        Json::parse(&String::from_utf8(recorded("https://tiles.openfreemap.org/styles/liberty")).expect("UTF-8"))
            .expect("JSON");
    let style = LabelStyle::from_json(&style);
    let bytes = recorded("https://tiles.openfreemap.org/planet/20261011_080001_pt/14/8297/5634.pbf");
    let layers = mvt::decode(&bytes, |name| style.reads(name)).expect("a tile");
    let tile = LabelTile {
        z: 14,
        x: 8297,
        y: 5634,
        zoom: 16.2,
        roofs: true,
    };

    // The glyphs not known: every character measured at the average width, as a range not loaded yet
    c.bench_function("label candidates of a tile", |b| {
        b.iter(|| black_box(candidates(&style, &layers, &tile, |_, _| None)));
    });
}

criterion_group!(benches, tile_candidates, collision_placement, label_placement);
criterion_main!(benches);
