//! The feature layers' draw lists (circles, lines, fills: `isard_layers::feature_layers`) against their
//! characterization (`tests/fixtures/feature-draws.json`, recorded once on the lists the scene's layers made before
//! they moved to the target): the scenes of the native tests (`isard_test_scenes`), close and spread over kilometres so that some of
//! their squares are out of view, on flat ground and over a relief, opaque and translucent, a line in space, lines
//! sorted by their parts, fills of one color and of several, picked. The fixture stays at the root of `tests/fixtures`
//! as `vector-draws.json` does: it must outlive `legacy/crates/scene`. The test stays here while the scenes it draws
//! are the former base's (`isard_test_scenes`, which no crate of `crates/` may read), then moves to `isard-layers`. `ISARD_RECORD_FEATURE_DRAWS=1` records it again.

use glam::DVec2;
use isard_graphic_engine::renderer::draw::DrawList;
use isard_graphic_engine::renderer::frame::{self, FrameImages};
use isard_graphic_engine::renderer::pages::{Pool, SourcePages};
use isard_graphic_engine::scene::polylines::Polylines;
use isard_graphic_engine::scene::shapes::Polygons;
use isard_layers::Frame;
use isard_layers::feature_layers::circles::CircleLayer;
use isard_layers::feature_layers::fills::FillLayer;
use isard_layers::feature_layers::lines::LineLayer;
use isard_layers::relief::kept::{KEPT_SIDE, KeptAltitudes, KeptTile, RANGE_CELLS};
use isard_map::camera::tiles::TileId;
use isard_map::camera::visible::layer_camera;
use isard_map::camera::{Camera, View};
use isard_rhi::memory::{ArrayFormat, Gpu, Numbers, Object};
use isard_test_scenes::{
    CENTER, FILL_COLORS, FILL_POLYGONS, HEIGHT, LINES, RELIEF_POLYGON, SPACE_LINE, WIDTH, WORLD_METRES, circle_points,
    circle_style, fill_geometry, fill_style, line_geometry, line_style, mercator_center,
};
use serde_json::{Value as Json, json};

const FIXTURE: &str = "tests/fixtures/feature-draws.json";

/// A relief whose ground lies between two heights everywhere (one tile over the world, none of it on the GPU): what a
/// fill's prisms are held to
struct Relief {
    pool: Pool,
    altitudes: KeptAltitudes,
}

impl Relief {
    fn new(gpu: &dyn Gpu) -> Self {
        let mut altitudes = KeptAltitudes::new(0, 0);

        altitudes.install(
            TileId::new(0, 0, 0),
            KeptTile {
                heights: vec![800.0; KEPT_SIDE * KEPT_SIDE].into(),
                ranges: vec![[420.0, 1310.0]; RANGE_CELLS * RANGE_CELLS].into(),
            },
        );

        Self {
            pool: Pool::new(gpu, ArrayFormat::R32Float, 4, 1).expect("the relief's pool"),
            altitudes,
        }
    }
}

/// The native tests' camera at `zoom`
fn camera(zoom: f64) -> Camera {
    let mut camera = Camera::new(CENTER.0, CENTER.1, zoom);

    camera.set_view(CENTER.0, CENTER.1, zoom, 55.0, 20.0);
    camera.width = f64::from(WIDTH);
    camera.height = f64::from(HEIGHT);

    camera
}

/// A frame of `camera`, over `relief` when given, by day; `ground_depth`: the backend made the relief's ground from
/// the camera
fn frame<'a>(
    gpu: &'a dyn Gpu,
    (camera, view): (&'a Camera, &'a View),
    relief: Option<&'a Relief>,
    ground_depth: bool,
) -> Frame<'a> {
    Frame {
        gpu,
        camera: layer_camera(camera, view),
        view,
        sun: None,
        pixel_ratio: 2.0,
        relief: relief.map(|r| frame::Relief {
            pages: SourcePages {
                pool: &r.pool,
                max_z: 12,
                strength: [1.0, 1.0],
            },
            exaggeration: 1.5,
            altitudes: &r.altitudes,
        }),
        drape: None,
        night: 0.0,
        canvas: (WIDTH, HEIGHT),
        effect_ids: false,
        now: 0.0,
        float_targets: true,
        images: FrameImages {
            ground_depth: ground_depth.then_some(Object::Image(77)),
            ..FrameImages::default()
        },
    }
}

/// Mercator units a metre at `center`
fn unit_at(center: DVec2) -> f64 {
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * center.y)).sinh().atan();

    1.0 / (WORLD_METRES * lat.cos())
}

/// A draw list as the fixture keeps it: its passes, each draw's material, mesh, bindings, split and spans
fn listed(list: &DrawList) -> Json {
    let draws: Vec<Json> = list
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
                "split": draw.split,
                "spans": spans,
            })
        })
        .collect();

    json!({ "passes": format!("{:?}", list.passes), "draws": draws })
}

/// `circles`' layer: its discs round the center, `spread` times `circle_points`' spacing, styled
fn circles(gpu: &dyn Gpu, spread: f64) -> CircleLayer {
    let center = mercator_center();
    let unit = unit_at(center) * spread;
    let points: Vec<f64> = circle_points()
        .into_iter()
        .flat_map(|(east, north)| [center.x + east * unit, center.y - north * unit])
        .collect();
    let feature: Vec<u32> = (0..35).collect();
    let style: Vec<f32> = (0..35).flat_map(circle_style).collect();
    let mut layer = CircleLayer::new(gpu, (&points, &feature), 35).expect("a circle layer");

    layer.features.set_style(gpu, &style);

    layer
}

/// `LINES` on the ground, `spread` times their size, styled (the second translucent unless `opaque`)
fn lines(gpu: &dyn Gpu, spread: f64, opaque: bool) -> LineLayer {
    let center = mercator_center();
    let ground: Vec<&[(f64, f64)]> = LINES.iter().map(|&(_, points, ..)| points).collect();
    let (points, start, feature) = line_geometry(center, unit_at(center) * spread, &ground);
    let geometry = Polylines {
        points: &points,
        start: &start,
        feature: &feature,
    };
    let mut layer = LineLayer::new(gpu, &geometry, (&[], false), LINES.len()).expect("a line layer");
    let style: Vec<f32> = LINES
        .iter()
        .flat_map(|&(_, _, width, [r, g, b, a])| line_style([r, g, b, if opaque { 1.0 } else { a }], width))
        .collect();

    layer.features.set_style(gpu, &style);

    layer
}

/// `SPACE_LINE`, in space above the sea
fn space_line(gpu: &dyn Gpu) -> LineLayer {
    let center = mercator_center();
    let rising: Vec<(f64, f64)> = SPACE_LINE.iter().map(|&(e, n, _)| (e, n)).collect();
    let (points, start, feature) = line_geometry(center, unit_at(center), &[&rising]);
    let heights: Vec<f64> = SPACE_LINE.iter().map(|&(.., h)| h).collect();
    let geometry = Polylines {
        points: &points,
        start: &start,
        feature: &feature,
    };
    let mut layer = LineLayer::new(gpu, &geometry, (&heights, true), 1).expect("a line layer");

    layer.features.set_style(gpu, &line_style([0.2, 0.4, 0.9, 1.0], 6.0));

    layer
}

/// `polygons` round the center, `spread` metres a unit, a feature each, styled `colors`
fn fills(gpu: &dyn Gpu, polygons: &[&[&[(f64, f64)]]], spread: f64, colors: &[[f32; 4]]) -> FillLayer {
    let center = mercator_center();
    let (points, ring_start, polygon_start) = fill_geometry(center, unit_at(center) * spread, polygons);
    let points = isard_graphic_engine::scene::points(&points);
    let shapes = Polygons {
        points: &points,
        ring_start: &ring_start,
        polygon_start: &polygon_start,
    };
    let feature: Vec<u32> = (0..polygons.len() as u32).collect();
    let mut layer = FillLayer::new(gpu, &shapes, &feature, polygons.len()).expect("a fill layer");
    let style: Vec<f32> = colors.iter().flat_map(|&color| fill_style(color)).collect();

    layer.features.set_style(gpu, &style);

    layer
}

/// A layer's case: what `prepare` returned, its list, whether it draws translucent
fn case(prepared: bool, list: &DrawList, translucent: bool) -> Json {
    json!({ "prepared": prepared, "list": listed(list), "translucent": translucent })
}

/// The draw lists of the characterization's cases, by name
#[expect(clippy::too_many_lines, reason = "one case after another, read in order")]
fn cases() -> Json {
    let gpu = Numbers::default();
    let relief = Relief::new(&gpu);
    let close = camera(15.6);
    let close_view = close.view();
    let far = camera(11.0);
    let far_view = far.view();
    let flat = frame(&gpu, (&close, &close_view), None, false);
    let raised = frame(&gpu, (&close, &close_view), Some(&relief), false);
    let mut out = serde_json::Map::new();
    let mut add = |name: &str, value: Json| {
        out.insert(name.to_owned(), value);
    };

    // Circles: close, spread over kilometres (some squares out of view), lying on the ground, out of their zooms
    let mut layer = circles(&gpu, 1.0);
    let prepared = layer.prepare(&flat);

    add("circles", case(prepared, layer.list(), layer.features.translucent()));

    let mut layer = circles(&gpu, 60.0);
    let prepared = layer.prepare(&flat);

    add(
        "circles spread",
        case(prepared, layer.list(), layer.features.translucent()),
    );
    layer.on_ground = true;
    layer.blur = 0.5;

    let prepared = layer.prepare(&raised);

    add(
        "circles spread on the ground over the relief",
        case(prepared, layer.list(), false),
    );
    layer.features.layer.min_zoom = 16.0;

    let prepared = layer.prepare(&flat);

    add("circles under their zooms", case(prepared, layer.list(), false));

    // Lines: opaque, translucent, spread, over the relief unsorted then sorted, in space, dashed, seen from far
    let mut layer = lines(&gpu, 1.0, true);
    let prepared = layer.prepare(&flat);

    add(
        "lines opaque",
        case(prepared, layer.list(), layer.features.translucent()),
    );

    let mut layer = lines(&gpu, 1.0, false);
    let prepared = layer.prepare(&flat);

    add(
        "lines translucent",
        case(prepared, layer.list(), layer.features.translucent()),
    );
    layer.dash = [2.0, 1.0, 0.0, 0.0];
    layer.features.layer = layer
        .features
        .layer
        .with_opacity(Some(&[10.0, 12.0, 14.0, 16.0, 1.0, 0.8, 0.6, 0.4]));

    let prepared = layer.prepare(&flat);

    add(
        "lines dashed fading",
        case(prepared, layer.list(), layer.features.translucent()),
    );

    let mut layer = lines(&gpu, 40.0, true);
    let prepared = layer.prepare(&flat);
    let (min, max) = layer.extent();

    add("lines spread", case(prepared, layer.list(), false));
    add("lines spread extent", json!([min.x, min.y, max.x, max.y]));

    let prepared = layer.prepare(&raised);

    add("lines spread over the relief", case(prepared, layer.list(), false));
    add("lines spread sortable", json!(layer.sortable()));

    // Sorted by their parts: a quarter of each square's pieces in each bucket, as a backend would lay them
    let by_square = match layer.laid() {
        isard_graphic_engine::scene::pieces::Laid::BySquare(start) => start.to_vec(),
        isard_graphic_engine::scene::pieces::Laid::ByBucket(_) => unreachable!("not sorted yet"),
    };
    let starts: [Vec<u32>; 4] = [0, 1, 2, 3].map(|b| by_square.iter().map(|&s| s / 4 * b + s % 4).collect());
    let (_, serial) = layer.pieces();

    layer.set_sorted(&gpu, (serial, 3), (&[], starts));

    let prepared = layer.prepare(&raised);

    add(
        "lines spread sorted over the relief",
        case(prepared, layer.list(), false),
    );
    add("lines spread sorted at", json!(layer.sorted_at()));

    let prepared = layer.prepare(&flat);

    add(
        "lines spread sorted on flat ground",
        case(prepared, layer.list(), false),
    );

    let far_frame = frame(&gpu, (&far, &far_view), None, false);
    let prepared = layer.prepare(&far_frame);

    add("lines spread from far", case(prepared, layer.list(), false));

    let mut layer = space_line(&gpu);
    let prepared = layer.prepare(&flat);

    add(
        "line in space",
        case(prepared, layer.list(), layer.features.translucent()),
    );
    add("line in space sortable", json!(layer.sortable()));

    let prepared = layer.prepare(&raised);

    add("line in space over the relief", case(prepared, layer.list(), false));

    // Fills: two colors on flat ground, over the relief (the prisms), one color over the relief, a pixel's feature
    let mut layer = fills(&gpu, &FILL_POLYGONS, 1.0, &FILL_COLORS);
    let prepared = layer.prepare(&flat);
    let center = mercator_center();
    let unit = unit_at(center);
    let picks: Vec<Option<u32>> = [(0.0, 0.0), (-150.0, -150.0), (100.0, 0.0), (1000.0, 1000.0)]
        .iter()
        .map(|&(east, north)| layer.pick(DVec2::new(center.x + east * unit, center.y - north * unit), 15.6))
        .collect();

    add("fills", case(prepared, layer.list(), layer.features.translucent()));
    add("fills picked", json!(picks));
    add("fills varied colors", json!(layer.features.varied_colors()));

    let prepared = layer.prepare(&raised);

    add("fills over the relief", case(prepared, layer.list(), false));
    add(
        "fills over the relief wants ground depth",
        json!(layer.wants_ground_depth(15.6)),
    );

    let with_ground = frame(&gpu, (&close, &close_view), Some(&relief), true);
    let prepared = layer.prepare(&with_ground);

    add(
        "fills over the relief with its ground",
        case(prepared, layer.list(), false),
    );

    let prepared = layer.prepare(&flat);

    add(
        "fills on flat ground after the relief",
        case(prepared, layer.list(), false),
    );

    let mut layer = fills(&gpu, &[&RELIEF_POLYGON], 1000.0, &[[0.95, 0.6, 0.1, 0.6]]);
    let prepared = layer.prepare(&raised);

    add(
        "fill of one color over the relief",
        case(prepared, layer.list(), layer.features.translucent()),
    );
    add("fill of one color varied colors", json!(layer.features.varied_colors()));

    let prepared = layer.prepare(&far_frame);

    add("fill of one color from far", case(prepared, layer.list(), false));
    layer.features.layer.visible = false;

    let prepared = layer.prepare(&flat);

    add("fill hidden", case(prepared, layer.list(), false));

    Json::Object(out)
}

#[test]
fn the_feature_layers_list_their_recorded_draws() {
    let path = format!("{}/../../../{FIXTURE}", env!("CARGO_MANIFEST_DIR"));
    let cases = cases();

    if std::env::var_os("ISARD_RECORD_FEATURE_DRAWS").is_some() {
        let text = serde_json::to_string_pretty(&cases).expect("JSON");

        std::fs::write(&path, text + "\n").expect("the fixture written");

        return;
    }

    let recorded: Json = serde_json::from_str(&std::fs::read_to_string(&path).expect("the fixture")).expect("JSON");

    for (name, expected) in recorded.as_object().expect("cases") {
        assert_eq!(&cases[name], expected, "{name}");
    }
    assert_eq!(
        cases.as_object().map(serde_json::Map::len),
        recorded.as_object().map(serde_json::Map::len)
    );
}
