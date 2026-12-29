//! The Web Mercator tiles made from vector tiles of another grid (`vector_tiles::regrid`), against those the former
//! TypeScript code made, recorded in `tests/fixtures/regrid.json` (`packages/typescript/src/cartography/regrid.ts` as
//! it was before this module replaced it, by `scripts/test/regrid-fixture.ts`): for Lambert-93 with and without
//! limits, a polar grid, `WorldCRS84Quad` and the `AdV_25832` grid of the `ogc-grid` example, the same source tiles
//! asked in the same order, and the same features in the tile made of them. Every source tile holds the same features
//! (the fixture's `sourceLayers`). Both project through `isard_geodesy` (the page's geodesy module then), itself
//! checked against PROJ (`tests/fixtures/crs.json`).
//!
//! What may differ, and why:
//!
//! - a coordinate by one tile unit (`TOLERANCE`): the page's geodesy module computes its sines and cosines with
//!   `libm`, so a point may fall on the other side of a half before it is rounded;
//! - a ring's last point: the tile made is bytes now, and the reader gives each ring closed (its first point again),
//!   where the former code gave its rings as it cut them. The test leaves that point out;
//! - the points along a side that is straight in the source's CRS and bends in Web Mercator: the former code gave its
//!   two ends alone, up to 93 units off where all of France is in one tile; the points added are tested in the module
//!   (`a_long_side_bends_as_in_the_source_s_crs`). The test asks for the recorded corners in their order, and for
//!   the grids of a country (a side of a polar or a world grid bends by more), for outlines that stay close;
//! - the point a ring starts at: one with a corner at the pole itself now starts there (Greenland's tile);
//! - a feature's id: the former code dropped it, this one keeps it (intended: a pick and a feature state name a
//!   feature by it). The test asks for the source feature's id.

use isard_layers::mvt::writer::LayerWriter;
use isard_layers::mvt::{self, GeometryType, TileFeature, Value};
use isard_layers::vector_tiles::regrid::Regrid;
use isard_layers::xyz::tile_matrix_set::TileMatrixSet;
use serde_json::Value as Json;

/// How far a coordinate of a tile made may be from the recorded one, tile units (4096 across a tile): the rounding
/// of a point computed with another sine and cosine
const TOLERANCE: i64 = 1;

/// The coordinates inside a tile made and its buffer (128 units), its edge left out
const BUFFERED: std::ops::Range<i64> = -127..4224;

/// How far an outline goes at most from the recorded one, whose sides are straight, tile units: measured where all of
/// France is in one tile (93)
const BEND: f64 = 100.0;

/// The distance of a point to the nearest side of `outline`
fn distance_to(outline: &[[f64; 2]], [x, y]: [f64; 2]) -> f64 {
    outline
        .iter()
        .zip(outline.iter().skip(1))
        .map(|(a, b)| {
            let side = [b[0] - a[0], b[1] - a[1]];
            let along = ((x - a[0]) * side[0] + (y - a[1]) * side[1])
                / (side[0] * side[0] + side[1] * side[1]).max(f64::MIN_POSITIVE);
            let along = along.clamp(0.0, 1.0);

            (a[0] + side[0] * along - x).hypot(a[1] + side[1] * along - y)
        })
        .fold(f64::INFINITY, f64::min)
}

fn geometry_type(recorded: &Json) -> GeometryType {
    match recorded.as_u64() {
        Some(1) => GeometryType::Point,
        Some(2) => GeometryType::Line,
        Some(3) => GeometryType::Polygon,
        _ => GeometryType::Unknown,
    }
}

/// A recorded property as the reader gives it
fn value(recorded: &Json) -> Value<'_> {
    match recorded {
        Json::String(text) => Value::String(text),
        other => Value::Number(other.as_f64().expect("a number")),
    }
}

/// The source tile of the fixture (`sourceLayers`), written as a vector tile's bytes
fn source_tile(layers: &Json, extent: u32) -> Vec<u8> {
    let mut tile = Vec::new();

    for layer in layers.as_array().expect("layers") {
        let mut writer = LayerWriter::default();

        for feature in layer["features"].as_array().expect("features") {
            let properties = feature["properties"].as_object().expect("properties");
            let lists: Vec<Vec<[i32; 2]>> = feature["geometry"]
                .as_array()
                .expect("point lists")
                .iter()
                .map(|list| points_of(list).iter().map(|p| p.map(|v| v as i32)).collect())
                .collect();

            writer.feature(
                feature["id"].as_u64(),
                geometry_type(&feature["type"]),
                properties.iter().map(|(key, v)| (key.as_str(), value(v))),
                &lists,
            );
        }
        writer.finish(layer["name"].as_str().expect("a name"), extent, &mut tile);
    }

    tile
}

/// A recorded point list (x, y, x, y…) as points
fn points_of(list: &Json) -> Vec<[i64; 2]> {
    let numbers: Vec<i64> = list
        .as_array()
        .expect("a point list")
        .iter()
        .map(|n| n.as_i64().expect("a whole number"))
        .collect();

    numbers.as_chunks::<2>().0.to_vec()
}

/// The id the source tile gives the feature of these properties in layer `name`
fn source_id(layers: &Json, name: &str, properties: &Json) -> Option<u64> {
    layers.as_array()?.iter().find(|layer| layer["name"] == name)?["features"]
        .as_array()?
        .iter()
        .find(|feature| feature["properties"] == *properties)?["id"]
        .as_u64()
}

/// Whether a feature made is the recorded one, the difference said otherwise
fn compare(feature: TileFeature<'_>, recorded: &Json, id: Option<u64>, bend: f64) -> Result<(), String> {
    let properties: Vec<(&str, Value<'_>)> = feature.properties().collect();
    let recorded_properties: Vec<(&str, Value<'_>)> = recorded["properties"]
        .as_object()
        .expect("properties")
        .iter()
        .map(|(key, v)| (key.as_str(), value(v)))
        .collect();

    if feature.geometry_type() != geometry_type(&recorded["type"]) {
        return Err(format!(
            "a {:?}, recorded type {}",
            feature.geometry_type(),
            recorded["type"]
        ));
    }
    if properties != recorded_properties {
        return Err(format!("properties {properties:?}, recorded {recorded_properties:?}"));
    }
    if feature.id() != id {
        return Err(format!("id {:?}, its source feature's {id:?}", feature.id()));
    }

    let lists: Vec<&[[i32; 2]]> = feature.geometry().collect();
    let recorded_lists = recorded["geometry"].as_array().expect("point lists");

    if lists.len() != recorded_lists.len() {
        return Err(format!(
            "{} point lists, recorded {}",
            lists.len(),
            recorded_lists.len()
        ));
    }

    for (list, recorded_list) in lists.iter().zip(recorded_lists) {
        let recorded_points = points_of(recorded_list);
        // A ring read from a tile's bytes ends where it starts; the former code's rings were never written
        let list = match list.split_last() {
            Some((last, ring)) if feature.geometry_type() == GeometryType::Polygon && ring.first() == Some(last) => {
                ring
            }
            _ => list,
        };
        let near = |(p, q): (&[i32; 2], &[i64; 2])| {
            (i64::from(p[0]) - q[0]).abs() <= TOLERANCE && (i64::from(p[1]) - q[1]).abs() <= TOLERANCE
        };
        // The recorded corners, those cut on the buffer's edge aside: a side that bends meets it elsewhere
        let corners: Vec<[i64; 2]> = recorded_points
            .iter()
            .copied()
            .filter(|point| point.iter().all(|v| BUFFERED.contains(v)))
            .collect();
        // Each found in turn, points added between them along a side that bends
        let same_from = |start: usize| {
            let mut points = list.iter().cycle().skip(start).take(list.len());

            corners.iter().all(|corner| points.any(|point| near((point, corner))))
        };
        // A ring may start at any of its points, a line at its own
        let starts = if feature.geometry_type() == GeometryType::Polygon {
            list.len().max(1)
        } else {
            1
        };

        if list.len() < corners.len() || !(0..starts).any(same_from) {
            return Err(format!("points {list:?}, recorded {recorded_points:?}"));
        }

        // Every point of each near the other's outline: those cut on the buffer's edge, those added along a bend
        let mut made: Vec<[f64; 2]> = list.iter().map(|p| p.map(f64::from)).collect();
        let mut former: Vec<[f64; 2]> = recorded_points.iter().map(|p| p.map(|v| v as f64)).collect();

        if feature.geometry_type() == GeometryType::Polygon {
            made.extend(made.first().copied());
            former.extend(former.first().copied());
        }
        if feature.geometry_type() != GeometryType::Point {
            let furthest = made
                .iter()
                .map(|&point| distance_to(&former, point))
                .chain(former.iter().map(|&point| distance_to(&made, point)))
                .fold(0.0, f64::max);

            if furthest > bend {
                return Err(format!(
                    "{furthest:.1} units from the recorded outline: {list:?}, {recorded_points:?}"
                ));
            }
        }
    }

    Ok(())
}

#[test]
fn the_tiles_made_are_those_the_former_typescript_code_made() {
    let fixture: Json = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../tests/fixtures/regrid.json"
    )))
    .expect("the fixture");
    let tiles = fixture["tiles"].as_str().expect("a template");
    let source_layers = &fixture["sourceLayers"];
    let body = source_tile(
        source_layers,
        fixture["sourceExtent"].as_u64().expect("an extent") as u32,
    );
    let cases = fixture["cases"].as_array().expect("cases");
    let mut differences = Vec::new();

    assert!(cases.len() >= 16, "{} cases", cases.len());

    for case in cases {
        let name = case["name"].as_str().expect("a name");
        let grid: TileMatrixSet =
            serde_json::from_value(fixture["grids"][case["grid"].as_str().expect("a grid")].clone()).expect("a grid");
        let [z, x, y] = [0, 1, 2].map(|k| case["tile"][k].as_u64().expect("a tile"));
        let url = Regrid::template(tiles, &grid)
            .expect("a template")
            .replace("{z}", &z.to_string())
            .replace("{x}", &x.to_string())
            .replace("{y}", &y.to_string());
        let (source, tile) = Regrid::asked(&url)
            .expect("a URL")
            .expect("of a source in another grid");
        let regrid = Regrid::of_source(source).expect("a source");
        let sources = regrid.sources(tile);
        let asked: Vec<Json> = sources.iter().map(|source| Json::from(source.url.as_str())).collect();

        assert_eq!(tile, (z as u8, x as u32, y as u32), "{name}");
        assert_eq!(Json::from(asked), case["asked"], "{name}: the source tiles asked");

        let bodies: Vec<&[u8]> = sources.iter().map(|_| body.as_slice()).collect();
        let made = regrid.tile(tile, &sources, &bodies).expect("a tile");
        let layers = mvt::decode(&made, |_| true).expect("a vector tile");
        let recorded_layers = case["layers"].as_array().expect("layers");
        let names: Vec<Json> = layers.iter().map(|layer| Json::from(layer.name.as_str())).collect();
        let recorded_names: Vec<Json> = recorded_layers.iter().map(|layer| layer["name"].clone()).collect();

        assert_eq!(names, recorded_names, "{name}: the layers");

        let bend = if name.starts_with("polar") || name.starts_with("WorldCRS84Quad") {
            f64::INFINITY
        } else {
            BEND
        };

        for (layer, recorded) in layers.iter().zip(recorded_layers) {
            let features = recorded["features"].as_array().expect("features");

            assert_eq!(u64::from(layer.extent), recorded["extent"], "{name}");
            assert_eq!(layer.len(), features.len(), "{name}: the features of {}", layer.name);

            for (feature, recorded_feature) in layer.features().zip(features) {
                let id = source_id(source_layers, &layer.name, &recorded_feature["properties"]);

                if let Err(difference) = compare(feature, recorded_feature, id, bend) {
                    differences.push(format!("{name}, {} #{}: {difference}", layer.name, feature.index()));
                }
            }
        }
    }

    assert!(
        differences.is_empty(),
        "{} differences:\n{}",
        differences.len(),
        differences.iter().take(20).cloned().collect::<Vec<_>>().join("\n")
    );
}
