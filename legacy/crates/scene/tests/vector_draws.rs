//! A vector tile layer's draw list (`isard_graphic_engine::renderer::tiles::list_draws`) against its characterization
//! (`tests/fixtures/vector-draws.json`, recorded once on the list the scene's layer made before it moved to the
//! graphic engine), on the tiles of `tests/fixtures/vector-tile-geometry.json`: Paris and the Alps under Liberty, Paris
//! under PLAN IGN, the world and the sea under Positron, flat and in relief, some tiles' parts out of view, some lines
//! sorted by their parts. Here because it reads the recordings of the visual tests and builds the scene's tiles. The
//! fixture stays at the root of `tests/fixtures` as `vector-tiles-in-view.json` does: the characterization must outlive
//! `legacy/crates/scene`, and moves with this test to the crate that takes the tile over.

use isard_data::style::layer::{Kind, LayerAtZoom, LayerRule};
use isard_graphic_engine::renderer::draw::DrawList;
use isard_graphic_engine::renderer::tiles::{self, UploadedTile};
use isard_layers::city::RoofMode;
use isard_layers::city::extrusion::Roofs;
use isard_layers::maplibre_style::Style;
use isard_layers::maplibre_style::json::Json as StyleJson;
use isard_layers::vector_tiles::mesh::TileFills;
use isard_layers::vector_tiles::packed::{Packed, pack};
use isard_layers::vector_tiles::prepare::prepare;
use isard_layers::vector_tiles::rules::rules;
use isard_layers::vector_tiles::styles::TileAt;
use isard_rhi::memory::{Gpu, Numbers};
use isard_scene::cartography::vectors::tile::Tile;
use serde_json::{Value as Json, json};
use std::io::Read as _;

fn root() -> String {
    format!("{}/../../..", env!("CARGO_MANIFEST_DIR"))
}

/// A recording of the visual tests (`tests/visual/fixtures/*.gz`), ungzipped
fn gunzipped(file: &str) -> Vec<u8> {
    let raw = std::fs::read(format!("{}/{file}", root())).expect("a recording");
    let mut out = Vec::new();

    flate2::read::GzDecoder::new(raw.as_slice())
        .read_to_end(&mut out)
        .expect("gzipped");

    out
}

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

/// Tile `at` of `file` (a recording of source tile `source`) cut under `style`, its prisms built or not, uploaded
fn tile(
    gpu: &dyn Gpu,
    (style, raised): (&Style, Vec<bool>),
    (source, at, file): ([u32; 3], [u32; 3], &str),
    prism: bool,
) -> Tile {
    let at = TileAt {
        z: at[0] as u8,
        x: at[1],
        y: at[2],
        source_max_zoom: source[0] as u8,
        deepest: 18,
        covered: &[],
    };
    let prepared = prepare(style, &gunzipped(file), at, RoofMode::Data, prism).expect("a tile");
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

    Tile::new(gpu, uploaded, (&fills, packed.sublayer), (ready.extent(), raised)).expect("a tile")
}

/// The layer of the style layers of `style` holding `tiles`
fn layer(gpu: &dyn Gpu, style: &str, tiles: &[([u32; 3], [u32; 3], &str)], prism: bool) -> Layer {
    let drawn = drawn_layers(style);
    let parsed = Style::parse(&Json::Array(drawn.clone()).to_string()).expect("a style");
    let own: Vec<StyleJson> = drawn
        .iter()
        .map(|l| StyleJson::parse(&l.to_string()).expect("JSON"))
        .collect();
    let rules = rules(&own, &[]).expect("rules");
    let raised: Vec<bool> = rules.iter().map(|r| r.kind == Kind::Extrusion).collect();

    Layer {
        tiles: tiles
            .iter()
            .map(|&case| tile(gpu, (&parsed, raised.clone()), case, prism))
            .collect(),
        rules,
    }
}

/// `layer`'s draw list at `zoom`, its tiles' parts in view as `in_view`, over the relief or not; over the relief, the
/// lines of the tiles of `sorted` sorted by their parts (four buckets of each sublayer's pieces)
fn draws(layer: &mut Layer, zoom: f64, relief: bool, in_view: &[(bool, bool, bool)], sorted: &[usize]) -> Json {
    let at: Vec<LayerAtZoom> = layer
        .rules
        .iter()
        .map(|r| tiles::sublayer_at(r, zoom, (true, false)))
        .collect();

    for (k, tile) in layer.tiles.iter_mut().enumerate() {
        tile.shown = in_view[k];
        if sorted.contains(&k) {
            let buckets = tile
                .uploaded
                .line_ranges
                .iter()
                .map(|&(first, end)| {
                    let quarter = (end - first) / 4;

                    [0, 1, 2, 3].map(|b| {
                        (
                            first + b * quarter,
                            if b == 3 { end - first - 3 * quarter } else { quarter },
                        )
                    })
                })
                .collect();

            tile.sorted = Some((0, buckets));
        }
    }

    // As the scene's layer works them out: a translucent color too (a feature's at either end of its tile's zooms)
    let shows: Vec<(bool, bool)> = at
        .iter()
        .enumerate()
        .map(|(s, at)| {
            let translucent = at.shows
                && matches!(at.kind, Kind::Line | Kind::Fill | Kind::Extrusion)
                && (at.opacity < 1.0 || layer.tiles.iter().any(|t| t.translucent(s)));

            (at.shows, translucent)
        })
        .collect();
    let (mut list, mut parts) = (DrawList::default(), Vec::new());
    let tiles_drawn = layer.tiles.iter().enumerate().map(|(node, t)| t.drawn(node as u32));

    tiles::list_draws(
        (&mut list, &mut parts),
        (&at, &shows),
        &tiles_drawn,
        (relief, tiles::TILE_PASSES),
    );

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
    let mut flat = layer(&gpu, liberty, &liberty_tiles, false);
    let mut relief = layer(&gpu, liberty, &liberty_tiles, true);
    let mut plan = layer(
        &gpu,
        plan,
        &[
            (source, source, paris_plan),
            (source, [18, 132_776, 90_184], paris_plan),
        ],
        true,
    );
    let mut empty = layer(
        &gpu,
        positron,
        &[
            ([1, 0, 0], [1, 0, 0], world),
            ([1, 1, 0], [1, 1, 0], world),
            ([14, 8320, 5945], [16, 33281, 23782], sea),
        ],
        false,
    );

    json!({
        "Liberty, Paris and the Alps, flat, zoom 16, the Alps' lines alone in view":
            draws(&mut flat, 16.0, false, &[all, all, all, (false, true, false)], &[]),
        "Liberty, Paris and the Alps, flat, zoom 12.5": draws(&mut flat, 12.5, false, &[all; 4], &[]),
        "Liberty, Paris and the Alps, relief, zoom 16, level 16's lines sorted":
            draws(&mut relief, 16.0, true, &[all, all, (true, false, true), all], &[1]),
        "PLAN IGN, Paris, relief, zoom 17.3": draws(&mut plan, 17.3, true, &[all; 2], &[]),
        "Positron, the world and the sea, flat, zoom 16": draws(&mut empty, 16.0, false, &[all; 3], &[]),
    })
}

#[test]
fn the_draw_list_is_the_one_recorded() {
    let path = format!("{}/tests/fixtures/vector-draws.json", root());
    let fixture: Json = serde_json::from_str(&std::fs::read_to_string(&path).expect("fixture")).expect("JSON");
    let cases = cases();
    let recorded = fixture["cases"].as_object().expect("cases");

    assert_eq!(recorded.len(), cases.as_object().map_or(0, serde_json::Map::len));
    for (name, recorded) in recorded {
        assert!(
            &cases[name] == recorded,
            "{name}: the draw list differs from the one recorded"
        );
    }
}
