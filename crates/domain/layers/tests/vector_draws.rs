//! A vector tile layer's draw list (`isard_graphic_engine::renderer::tiles::list_draws`) against its characterization
//! (`tests/fixtures/vector-draws.json`, recorded once on the list the scene's layer made before it moved to the
//! graphic engine), on the tiles of `tests/fixtures/vector-tile-geometry.json`: Paris and the Alps under Liberty, Paris
//! under PLAN IGN, the world and the sea under Positron, some tiles' parts out of view (over the relief the fills and
//! lines are drawn into the ground's pages by the same list, off the frame).
//! The fixture stays at the root of `tests/fixtures` as `vector-tiles-in-view.json` does.

mod common;

use common::{gunzipped, root};
use isard_data::style::layer::{Kind, LayerAtZoom, LayerRule};
use isard_graphic_engine::renderer::draw::{DrawList, Material};
use isard_graphic_engine::renderer::tiles::{self, UploadedTile};
use isard_layers::city::RoofMode;
use isard_layers::city::extrusion::Roofs;
use isard_layers::maplibre_style::Style;
use isard_layers::maplibre_style::json::Json as StyleJson;
use isard_layers::vector_tiles::drawn::tile::Tile;
use isard_layers::vector_tiles::mesh::TileFills;
use isard_layers::vector_tiles::packed::{Packed, pack};
use isard_layers::vector_tiles::rules::rules;
use isard_layers::vector_tiles::styles::TileAt;
use isard_layers::vector_tiles::task::prepare;
use isard_rhi::memory::{Gpu, Numbers};
use serde_json::{Value as Json, json};

/// The style layers of `style` drawn as geometry
fn drawn_layers(style: &str) -> Vec<Json> {
    let style: Json = serde_json::from_slice(&gunzipped(style)).expect("style");

    style["layers"]
        .as_array()
        .expect("layers")
        .iter()
        .filter(|l| ["fill", "line", "circle", "fill-extrusion"].contains(&l["type"].as_str().unwrap_or_default()))
        .cloned()
        .collect()
}

/// A layer as its draw list reads it: its sublayers' rules, its tiles in order (each its node's)
struct Layer {
    rules: Vec<LayerRule>,
    tiles: Vec<Tile>,
}

/// Tile `at` of `file` (a recording of source tile `source`) cut under `style`, uploaded
fn tile(gpu: &dyn Gpu, style: &Style, (source, at, file): ([u32; 3], [u32; 3], &str)) -> Tile {
    let at = TileAt {
        z: at[0] as u8,
        x: at[1],
        y: at[2],
        source_max_zoom: source[0] as u8,
        deepest: 18,
        covered: &[],
    };
    let prepared = prepare(style, &gunzipped(file), at, RoofMode::Data).expect("a tile");
    let words = pack(&prepared, &isard_layers::labels::tile::TileLabels::default(), None);
    let packed = Packed::read(&words).expect("packed");
    let ready = packed.ready().expect("ready");
    let points = isard_graphic_engine::scene::points(packed.fill_points);
    let fills = TileFills {
        polygons: isard_graphic_engine::scene::shapes::Polygons {
            points: &points,
            ring_start: packed.ring_start,
            polygon_start: packed.polygon_start,
        },
        feature: packed.fill_feature,
        start: packed.fill_start,
        raised: &[],
        tile: None,
        roofs: Roofs::default(),
    };
    let uploaded = UploadedTile::upload(gpu, &ready).expect("uploaded");

    Tile::new(gpu, uploaded, (&fills, packed.sublayer), ready.extent()).expect("a tile")
}

/// The layer of the style layers of `style` holding `tiles`
fn layer(gpu: &dyn Gpu, style: &str, tiles: &[([u32; 3], [u32; 3], &str)]) -> Layer {
    let drawn = drawn_layers(style);
    let parsed = Style::parse(&Json::Array(drawn.clone()).to_string()).expect("a style");
    let own: Vec<StyleJson> = drawn
        .iter()
        .map(|l| StyleJson::parse(&l.to_string()).expect("JSON"))
        .collect();
    let rules = rules(&own, &[]).expect("rules");

    Layer {
        tiles: tiles.iter().map(|&case| tile(gpu, &parsed, case)).collect(),
        rules,
    }
}

/// `layer`'s draw list at `zoom`, its tiles' parts in view as `in_view`
fn draws(layer: &mut Layer, zoom: f64, in_view: &[(bool, bool, bool)]) -> Json {
    let at: Vec<LayerAtZoom> = layer.rules.iter().map(|r| tiles::sublayer_at(r, zoom, true)).collect();

    for (k, tile) in layer.tiles.iter_mut().enumerate() {
        tile.shown = in_view[k];
    }

    // As the layer works them out (`drawn::shown_translucent`): a translucent color too, the sublayer's or its features'
    let shows: Vec<(bool, bool)> = at
        .iter()
        .enumerate()
        .map(|(s, at)| {
            let translucent = at.shows
                && matches!(at.kind, Kind::Line | Kind::Fill | Kind::Extrusion)
                && (at.opacity < 1.0
                    || at.color.map_or_else(
                        || layer.tiles.iter().any(|t| t.translucent(s)),
                        |[.., alpha]| alpha < 1.0,
                    ));

            (at.shows, translucent)
        })
        .collect();
    let tiles_drawn = layer.tiles.iter().enumerate().map(|(node, t)| t.drawn(node as u32));
    // The list of the frame, then the list into a page of the ground all the tiles reach into
    let [frame, page] = [tiles::Into::Frame, tiles::Into::Page { first: 0 }].map(|into| {
        let (mut list, mut parts) = (DrawList::default(), Vec::new());

        tiles::list_draws((&mut list, &mut parts), (&at, &shows), &tiles_drawn, into);
        each_fill_in_its_color(&list, &at, &layer.tiles);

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
                    "split": draw.split,
                    "spans": spans,
                })
            })
            .collect();
        let parts: Vec<[usize; 4]> = parts
            .iter()
            .map(|[own, more]| [own.start, own.end, more.start, more.end])
            .collect();

        json!({ "passes": format!("{:?}", list.passes), "draws": listed, "parts": parts })
    });

    json!({ "frame": frame, "page": page })
}

/// Checks that the sublayers whose fills one draw of `list` holds are of the color of that draw's own sublayer: a draw
/// reads one color for all of them (`FeatureUniforms::with_layer_color`)
fn each_fill_in_its_color(list: &DrawList, at: &[LayerAtZoom], tiles: &[Tile]) {
    for draw in list.draws() {
        if !matches!(draw.material, Material::TileFills { .. }) {
            continue;
        }

        let tile = tiles[draw.mesh.0 as usize].drawn(draw.mesh.0);
        let own = at[draw.bindings.0 as usize / 2].color;

        for span in list.spans(draw) {
            for (s, at) in at.iter().enumerate() {
                let (first, end) = tile.uploaded.sublayer_fills(s);

                if first < end && span.first <= first && end <= span.end {
                    assert_eq!(at.color, own, "sublayer {s} drawn in another's color");
                }
            }
        }
    }
}

/// The draw lists of the characterization's cases, by name
fn cases() -> Json {
    let gpu = Numbers::default();
    let liberty = "tests/visual/fixtures/1ccbbe201f3da17e3387.gz";
    let plan = "tests/visual/fixtures/ef7edac9aac7e5fdffd3.gz";
    let positron = "tests/visual/fixtures/e313979dcb8dc34d5fa0.gz";
    let paris = "tests/visual/fixtures/b2d19b54710781f19f62.gz";
    let paris_plan = "tests/visual/fixtures/89b67950a7878321de96.gz";
    let alps = "tests/visual/fixtures/e6f9d25cca85d76cdef3.gz";
    let world = "tests/visual/fixtures/1bd82b99cb537302d8b6.gz";
    let sea = "tests/visual/fixtures/061d47c20ed88a75358c.gz";
    let source = [14, 8298, 5636];
    let liberty_tiles = [
        (source, source, paris),
        (source, [16, 33194, 22546], paris),
        (source, [18, 132_768, 90_176], paris),
        ([12, 2123, 1474], [12, 2123, 1474], alps),
    ];
    let all = (true, true, true);
    let mut flat = layer(&gpu, liberty, &liberty_tiles);
    let mut plan = layer(
        &gpu,
        plan,
        &[
            (source, source, paris_plan),
            (source, [18, 132_776, 90_184], paris_plan),
        ],
    );
    let mut empty = layer(
        &gpu,
        positron,
        &[
            ([1, 0, 0], [1, 0, 0], world),
            ([1, 1, 0], [1, 1, 0], world),
            ([14, 8320, 5945], [16, 33281, 23782], sea),
        ],
    );

    json!({
        "Liberty, Paris and the Alps, flat, zoom 16, the Alps' lines alone in view":
            draws(&mut flat, 16.0, &[all, all, all, (false, true, false)]),
        "Liberty, Paris and the Alps, flat, zoom 12.5": draws(&mut flat, 12.5, &[all; 4]),
        "PLAN IGN, Paris, flat, zoom 17.3": draws(&mut plan, 17.3, &[all; 2]),
        "Positron, the world and the sea, flat, zoom 16": draws(&mut empty, 16.0, &[all; 3]),
    })
}

#[test]
fn the_draw_list_is_the_one_recorded() {
    let path = format!("{}/tests/fixtures/vector-draws.json", root());
    let fixture: Json = serde_json::from_str(&std::fs::read_to_string(&path).expect("fixture")).expect("JSON");
    let cases = cases();

    // Recorded again on purpose (`ISARD_UPDATE=1`), as the shaders' reflection is
    if std::env::var_os("ISARD_UPDATE").is_some() {
        let mut updated = fixture.clone();

        updated["cases"] = cases.clone();
        std::fs::write(&path, serde_json::to_string(&updated).expect("JSON")).expect("fixture written");
    }

    let recorded = fixture["cases"].as_object().expect("cases");

    assert_eq!(recorded.len(), cases.as_object().map_or(0, serde_json::Map::len));
    for (name, recorded) in recorded {
        assert!(
            &cases[name] == recorded,
            "{name}: the draw list differs from the one recorded"
        );
    }
}
