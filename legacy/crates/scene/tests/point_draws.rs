//! A point cloud's draws (`isard_scene::lidar::points::PointDraws`) against their characterization
//! (`tests/fixtures/point-draws.json`, recorded once on the scene's draws before they moved to the graphic engine):
//! the draw list (materials, handles, spans, passes), the look's uniforms, each node's slot and uniforms, the EDL's
//! uniforms and targets, on fixed nodes colored by RGB, by elevation and by intensity, with and without Eye-Dome
//! Lighting, the slots grown, the EDL turned off. Run with `RECORD=1` to write the fixture.

use glam::{DMat4, DVec3};
use isard_graphic_engine::renderer::draw::PICK_ID_MAX;
use isard_lidar::stream::ColorBy;
use isard_map::camera::Camera;
use isard_rhi::memory::{
    ArrayFormat, BlockFormat, BlockFormats, Buffer, BufferUse, Gpu, Image, ImageLevel, Numbers, Object, Read, Table,
    TableFormat, TargetFormat,
};
use isard_scene::lidar::points::{Draw, Look, NODE_UNIFORMS, PointDraws};
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::collections::HashMap;

fn root() -> String {
    format!("{}/../../..", env!("CARGO_MANIFEST_DIR"))
}

/// A memory without a GPU that keeps what is written into its buffers and the targets made in it
#[derive(Default)]
struct Recording {
    numbers: Numbers,
    buffers: RefCell<HashMap<u32, Vec<u8>>>,
    targets: RefCell<HashMap<u32, Json>>,
}

impl Recording {
    /// The floats written into buffer number `id` from `offset`, `bytes` of them
    fn floats(&self, id: u32, offset: usize, bytes: usize) -> Vec<f32> {
        let buffers = self.buffers.borrow();
        let written = buffers.get(&id).map_or(&[][..], Vec::as_slice);
        let end = (offset + bytes).min(written.len());

        written
            .get(offset..end)
            .unwrap_or_default()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect()
    }
}

impl Gpu for Recording {
    fn buffer(&self, usage: BufferUse, bytes: &[u8]) -> Buffer {
        self.numbers.buffer(usage, bytes)
    }

    fn uniforms(&self, size: u64) -> Buffer {
        self.numbers.uniforms(size)
    }

    fn write(&self, buffer: &Buffer, offset: u64, bytes: &[u8]) {
        let mut buffers = self.buffers.borrow_mut();
        let held = buffers.entry(buffer.id()).or_default();
        let at = offset as usize;

        if held.len() < at + bytes.len() {
            held.resize(at + bytes.len(), 0);
        }
        held[at..at + bytes.len()].copy_from_slice(bytes);
    }

    fn table(&self, format: TableFormat, entries: usize) -> Result<Table, String> {
        self.numbers.table(format, entries)
    }

    fn grid(&self, format: TableFormat, size: (u32, u32)) -> Result<Table, String> {
        self.numbers.grid(format, size)
    }

    fn write_rows(&self, table: &Table, row: u32, bytes: &[u8]) {
        self.numbers.write_rows(table, row, bytes);
    }

    fn atlas(&self, format: ArrayFormat, size: (u32, u32), layers: Option<u32>) -> Result<Image, String> {
        self.numbers.atlas(format, size, layers)
    }

    fn write_region(&self, atlas: &Image, layer: u32, origin: (u32, u32), size: (u32, u32), bytes: &[u8]) {
        self.numbers.write_region(atlas, layer, origin, size, bytes);
    }

    fn image(&self, rgba: &[u8], size: (u32, u32), mipmapped: bool) -> Result<Image, String> {
        self.numbers.image(rgba, size, mipmapped)
    }

    fn compressed(&self, format: BlockFormat, levels: &[ImageLevel<'_>]) -> Result<Image, String> {
        self.numbers.compressed(format, levels)
    }

    fn block_formats(&self) -> BlockFormats {
        self.numbers.block_formats()
    }

    fn write_array(&self, array: &Image, layer: u32, bytes: &[u8]) {
        self.numbers.write_array(array, layer, bytes);
    }

    fn target(&self, format: TargetFormat, size: (u32, u32)) -> Result<Image, String> {
        let image = self.numbers.target(format, size)?;

        self.targets
            .borrow_mut()
            .insert(image.id(), json!({ "format": format!("{format:?}"), "size": [size.0, size.1] }));

        Ok(image)
    }

    fn target_layers(&self, format: TargetFormat, size: (u32, u32), layers: u32) -> Result<Image, String> {
        self.numbers.target_layers(format, size, layers)
    }

    fn read(&self, image: &Image, region: (u32, u32, u32, u32)) -> Read {
        self.numbers.read(image, region)
    }

    fn read_buffer(&self, buffer: &Buffer) -> Read {
        self.numbers.read_buffer(buffer)
    }

    fn take(&self, read: &Read) -> Option<Result<Vec<u8>, String>> {
        self.numbers.take(read)
    }

    fn release(&self) {
        self.numbers.release();
    }
}

/// The frame's numbers: the camera's size (CSS pixels), the pixel ratio, the canvas (device pixels), the view's near
/// and far
struct FrameNumbers {
    size: (f64, f64),
    pixel_ratio: f64,
    canvas: (u32, u32),
    near: f64,
    far: f64,
}

/// `count` nodes of `points[k]` points each, at fixed places: node `k` turned and moved from the others, its picking
/// handles after the previous nodes' (as the layer numbers them, capped at `PICK_ID_MAX`)
fn nodes(points: &[u32]) -> Vec<Draw> {
    // A perspective of 0.6 radians vertically, 1.5 wide for 1 high, from 2 m to 50 km (right-handed, depth 0 to 1)
    let (focal, near, far) = (1.0 / 0.3_f64.tan(), 2.0, 50_000.0);
    let projection = DMat4::from_cols_array(&[
        focal / 1.5,
        0.0,
        0.0,
        0.0,
        0.0,
        focal,
        0.0,
        0.0,
        0.0,
        0.0,
        far / (near - far),
        -1.0,
        0.0,
        0.0,
        near * far / (near - far),
        0.0,
    ]);
    let eye = DMat4::from_translation(DVec3::new(-120.0, 40.0, -600.0)) * DMat4::from_rotation_x(-0.9);
    let mut first = 0u32;

    points
        .iter()
        .enumerate()
        .map(|(k, &count)| {
            let k = k as f64;
            let local = DMat4::from_translation(DVec3::new(10.0 * k, -5.0 * k, 2.5 * k))
                * DMat4::from_rotation_z(0.3 * k);
            let handle = first;

            first = first.saturating_add(count).min(PICK_ID_MAX);

            Draw {
                matrix: projection * eye * local,
                local,
                up: DVec3::new(0.2, 0.1 * k, 1.0).normalize(),
                base: 35.5 + 4.0 * k,
                spacing: 0.75 + 0.5 * k,
                first: handle,
                count,
            }
        })
        .collect()
}

/// The look of `color_by` within `range`, sized from 2 to 5 pixels, adaptive and round or neither
const fn look(color_by: ColorBy, range: [f64; 2], adaptive_and_round: bool) -> Look {
    Look {
        color_by,
        size: 2.0,
        max_size: 5.0,
        adaptive: adaptive_and_round,
        round: adaptive_and_round,
        range,
    }
}

/// What `draws` holds once prepared with `count` nodes: its list, its uniforms, its EDL's targets
fn recorded(gpu: &Recording, draws: &PointDraws, count: usize) -> Json {
    let list = draws.list();
    let listed: Vec<Json> = list
        .draws()
        .iter()
        .map(|draw| {
            let spans: Vec<[u32; 4]> = list
                .spans(draw)
                .iter()
                .map(|s| [s.first, s.end, s.vertices.0, s.vertices.1])
                .collect();

            json!({
                "material": format!("{:?}", draw.material),
                "mesh": draw.mesh.0,
                "bindings": draw.bindings.0,
                "spans": spans,
            })
        })
        .collect();
    // One slot past the nodes drawn and past those the buffer holds: which groups there are
    let groups: Vec<Json> = (0..=count.next_power_of_two())
        .map(|k| match draws.group(k) {
            Some(group) => {
                let offset = group.offset.unwrap_or(0) as usize;
                let node = group
                    .uniforms
                    .map(|buffer| gpu.floats(buffer.id(), offset, NODE_UNIFORMS as usize));

                json!({ "offset": offset, "node": node })
            }
            None => Json::Null,
        })
        .collect();
    // The look's uniforms: the nodes' groups bind them first after the slot
    let look = draws.group(0).and_then(|group| match group.objects[0] {
        Some(Object::Buffer(id)) => Some(gpu.floats(id, 0, 48)),
        _ => None,
    });
    let edl = draws.edl_group().map(|group| {
        let uniforms = group.uniforms.map(|buffer| gpu.floats(buffer.id(), 0, 16));
        let targets = gpu.targets.borrow();
        let target = draws.target().map(|target| {
            let colors: Vec<Json> = target.colors.iter().map(|c| targets[&c.id()].clone()).collect();

            json!({ "colors": colors, "depth": target.depth.map(|d| targets[&d.id()].clone()) })
        });

        json!({ "uniforms": uniforms, "target": target })
    });

    json!({
        "passes": format!("{:?}", list.passes),
        "draws": listed,
        "look": look,
        "groups": groups,
        "edl": edl,
    })
}

/// `draws` prepared for `frame` with `look`, nodes of `points` points each, and EDL (strength, radius in device
/// pixels) when given: what it then holds
fn prepared(
    gpu: &Recording,
    draws: &mut PointDraws,
    frame: &FrameNumbers,
    (look, points): (&Look, &[u32]),
    edl: Option<(f64, f64)>,
) -> Json {
    let camera = Camera::new(2.35, 48.85, 15.0);
    let mut view = camera.view();

    view.near = frame.near;
    view.far = frame.far;

    let mut layer_camera = isard_map::camera::visible::layer_camera(&camera, &view);

    layer_camera.size = frame.size;

    let scene_frame = isard_scene::Frame {
        gpu,
        camera: layer_camera,
        view: &view,
        sun: None,
        pixel_ratio: frame.pixel_ratio,
        relief: None,
        drape: None,
        night: 0.0,
        canvas: frame.canvas,
        effect_ids: false,
        now: 0.0,
        float_targets: true,
        images: isard_graphic_engine::renderer::frame::FrameImages::default(),
    };

    draws.prepare(&scene_frame, look, &nodes(points), edl);

    recorded(gpu, draws, points.len())
}

/// The draws of the characterization's cases, by name
fn cases() -> Json {
    let gpu = Recording::default();
    let frame = FrameNumbers {
        size: (800.0, 600.0),
        pixel_ratio: 1.0,
        canvas: (800, 600),
        near: 2.0,
        far: 5000.0,
    };
    let retina = FrameNumbers {
        size: (640.0, 400.0),
        pixel_ratio: 2.0,
        canvas: (1280, 800),
        near: 0.5,
        far: 120_000.0,
    };
    let rgb = look(ColorBy::Rgb, [0.0, 1.0], true);
    let classes = look(ColorBy::Classification, [0.0, 1.0], true);
    let elevation = look(ColorBy::Elevation, [10.0, 50.0], false);
    let intensity = look(ColorBy::Intensity, [100.0, 100.0], true);
    let fresh = || PointDraws::new(&gpu).expect("the tables");
    let mut grown = fresh();
    let three_then_five = (
        prepared(&gpu, &mut grown, &frame, (&classes, &[10, 20, 30]), None),
        prepared(&gpu, &mut grown, &frame, (&classes, &[10, 20, 30, 40, 50]), None),
    );
    let mut turned_off = fresh();
    let lit_then_unlit = (
        prepared(&gpu, &mut turned_off, &retina, (&rgb, &[7, 9]), Some((1.0, 2.8))),
        prepared(&gpu, &mut turned_off, &retina, (&rgb, &[7, 9]), None),
    );

    json!({
        "three nodes by RGB, adaptive and round, unlit": prepared(&gpu, &mut fresh(), &frame, (&rgb, &[100, 2000, 5]), None),
        "two nodes by elevation from 10 to 50 m, fixed and square, lit at a pixel ratio of 2":
            prepared(&gpu, &mut fresh(), &retina, (&elevation, &[300, 400]), Some((1.0, 2.8))),
        "one node by intensity, an empty range": prepared(&gpu, &mut fresh(), &frame, (&intensity, &[64]), None),
        "no node, lighting asked": prepared(&gpu, &mut fresh(), &frame, (&rgb, &[]), Some((1.0, 1.4))),
        "the handles capped at 24 bits": prepared(&gpu, &mut fresh(), &frame, (&rgb, &[PICK_ID_MAX - 3, 10, 10]), None),
        "five nodes by class after three: the slots grown": three_then_five.1,
        "three nodes by class before five": three_then_five.0,
        "lit then unlit: the targets let go": lit_then_unlit.1,
        "lit before unlit": lit_then_unlit.0,
    })
}

/// Whether `a` and `b` are the same, their numbers compared as the `f32` they were (the JSON reader may round a float
/// read back one bit away in `f64`)
fn same(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Number(a), Json::Number(b)) => a.as_f64().map(|v| v as f32) == b.as_f64().map(|v| v as f32),
        (Json::Array(a), Json::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        (Json::Object(a), Json::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(key, a)| b.get(key).is_some_and(|b| same(a, b)))
        }
        _ => a == b,
    }
}

#[test]
fn the_draws_are_the_ones_recorded() {
    let path = format!("{}/tests/fixtures/point-draws.json", root());
    let cases = cases();

    if std::env::var_os("RECORD").is_some() {
        let fixture = json!({
            "$comment": "The draws of a point cloud's nodes (list, look's and nodes' uniforms, EDL's uniforms and targets) on fixed nodes, recorded once on the scene's draws (isard_scene::lidar::points) before they moved to the graphic engine. A characterization, never edited by hand",
            "cases": cases,
        });

        std::fs::write(&path, serde_json::to_string_pretty(&fixture).expect("JSON")).expect("written");
    }

    let fixture: Json = serde_json::from_str(&std::fs::read_to_string(&path).expect("fixture")).expect("JSON");
    let recorded = fixture["cases"].as_object().expect("cases");

    assert_eq!(recorded.len(), cases.as_object().map_or(0, serde_json::Map::len));
    for (name, recorded) in recorded {
        assert!(same(&cases[name], recorded), "{name}: the draws differ from the ones recorded");
    }
}
