//! The labels: the candidates of a dense tile (`labels::candidates`: the 1,397 labels of Liberty on a tile of Paris'
//! middle at zoom 16.2, as the characterization records them), the collision grid of the boxes taken on screen
//! (`isard-graphic-engine::renderer::collisions`) and a symbol layer's labels placed along their lines
//! (`labels::placement`); the task of that tile, without and with its labels shaped (`vector_tiles::task`, the glyph
//! ranges read before). `cargo bench -p isard-layers --bench labels`.

use criterion::{Criterion, criterion_group, criterion_main};
use flate2::read::GzDecoder;
use glam::DVec2;
use isard_graphic_engine::renderer::collisions::BoxGrid;
use isard_layers::labels::candidates::{LabelStyle, LabelTile, candidates};
use isard_layers::labels::placement::{Labels, Scene, build, text_style};
use isard_layers::maplibre_style::json::Json;
use isard_layers::mvt;
use isard_layers::vector_tiles::layer::TaskStyle;
use isard_layers::vector_tiles::task::{self, VectorTileTask};
use isard_map::camera::Camera;
use isard_map::camera::tiles::tile_key;
use isard_system::{Clock, Fetch, FetchError, Request};
use std::hint::black_box;
use std::io::Read;
use std::pin::pin;
use std::task::{Context, Poll, Waker};
use std::time::Duration;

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
    try_recorded(url).expect("recorded")
}

/// A file the visual tests recorded, by its URL, None if they did not
fn try_recorded(url: &str) -> Option<Vec<u8>> {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
    let manifest = std::fs::read_to_string(format!("{root}/tests/visual/fixtures/manifest.json")).expect("manifest");
    let manifest = Json::parse(&manifest).expect("JSON");
    let Some(Json::Object(entries)) = Some(&manifest) else {
        panic!("a manifest is an object");
    };
    let (key, _) = entries
        .iter()
        .find(|(_, e)| e.get("url").and_then(Json::as_str) == Some(url) && e.get("range").is_none())?;
    let mut bytes = Vec::new();

    GzDecoder::new(std::fs::File::open(format!("{root}/tests/visual/fixtures/{key}.gz")).expect("file"))
        .read_to_end(&mut bytes)
        .expect("gzip");

    Some(bytes)
}

/// The recordings as a network that answers at once
struct Recordings;

impl Fetch for Recordings {
    type Body = Vec<u8>;

    #[expect(clippy::unused_async_trait_impl, reason = "answered at once")]
    async fn fetch(&self, request: &Request) -> Result<Option<Vec<u8>>, FetchError> {
        Ok(try_recorded(&request.url))
    }
}

impl Clock for Recordings {
    fn now(&self) -> f64 {
        0.0
    }

    async fn sleep(&self, _: Duration) {}
}

/// A future whose every wait ends at once, polled to its end
fn block_on<F: Future>(future: F) -> F::Output {
    match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(output) => output,
        Poll::Pending => panic!("a recording never waits"),
    }
}

fn tile_task(c: &mut Criterion) {
    let json = String::from_utf8(recorded("https://tiles.openfreemap.org/styles/liberty")).expect("UTF-8");
    let style = Json::parse(&json).expect("JSON");
    let layers = style.get("layers").expect("layers").to_string();
    let glyphs = style.get("glyphs").and_then(Json::as_str).expect("glyphs");
    let tiles = "https://tiles.openfreemap.org/planet/20261011_080001_pt/{z}/{x}/{y}.pbf";
    let plain = TaskStyle::to_json(&layers, tiles, 14, isard_layers::city::RoofMode::Data);
    let labelled = TaskStyle::with_labels(
        &plain,
        &format!(r#"{{"glyphs":"{glyphs}","roofs":true,"layers":{layers}}}"#),
    );
    let task = VectorTileTask {
        version: 0,
        key: tile_key(14, 8297, 5634),
        deepest: 14,
        with_source: false,
        restyle: false,
        labels_alone: false,
    };
    let source = recorded("https://tiles.openfreemap.org/planet/20261011_080001_pt/14/8297/5634.pbf");

    for (name, json) in [("a tile's task", &plain), ("a tile's task with its labels", &labelled)] {
        let style = TaskStyle::read(json.as_bytes()).expect("a style");

        // Its glyph ranges read first by a labels task, as a worker has them after its first tiles
        let labels = VectorTileTask {
            labels_alone: true,
            ..task
        };

        block_on(task::download_and_run(
            &Recordings,
            &Recordings,
            &style,
            &labels.to_bytes(),
        ))
        .expect("a tile");
        c.bench_function(name, |b| {
            b.iter(|| black_box(task::run((&style, 0), &task, &source, &[]).expect("a tile")));
        });
    }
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

criterion_group!(
    benches,
    tile_task,
    tile_candidates,
    collision_placement,
    label_placement
);
criterion_main!(benches);
