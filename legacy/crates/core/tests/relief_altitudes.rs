//! The relief's altitudes, before slice 14 moves them to `layers::relief`.
//!
//! A contract: an elevation tile raised to the ellipsoid (`relief::to_ellipsoid`) gains, at the pixel of each point of
//! `tests/fixtures/geoid.json`, the geoid height PROJ gives there, within the grid's own error and a centimetre.
//!
//! A characterization, `tests/fixtures/relief-altitudes.json`: elevation tiles made from analytic surfaces (a summit,
//! a coast whose sea is the server's no-data, a deep basin of Mars, an image service's validity mask), prepared as the
//! engine prepares an arriving tile (`apply_mask`, `mark_no_data`, `to_ellipsoid` when the geoid is asked,
//! `fill_no_data` from the nearest ancestor already kept), their coarse copies kept (`Cache::install`), then what the
//! rest of the map reads of them: the altitude at points (`Cache::altitude`, which `elevationAt` multiplies by the
//! exaggeration), the range of altitudes over extents (`height_range`), the tops lifting the tiles' selection
//! (`tops`), the ancestor a tile's void is filled from (`ancestor_heights`). The surfaces are described in the file and
//! rebuilt by whichever test reads it.
//!
//! `ISARD_RECORD=1 cargo test -p isard-core --test relief_altitudes` writes the file again from the former code.

use glam::DVec2;
use isard_core::raster::TILE;
use isard_core::raster::cache::Cache;
use isard_core::raster::data::coarse;
use isard_core::relief::{apply_mask, fill_no_data, mark_no_data, no_data, to_ellipsoid};
use isard_geodesy::body::Body;
use isard_geodesy::crs::{lon_lat, mercator};
use isard_geodesy::geoid;
use isard_map::camera::tiles::TileId;
use serde_json::{Value as Json, json};

fn fixture_path(name: &str) -> String {
    format!("{}/../../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

/// Writes `fixture` to `name` when recording, then reads the file back
fn recorded(name: &str, fixture: &Json) -> Json {
    if std::env::var("ISARD_RECORD").is_ok() {
        let text = serde_json::to_string(fixture).expect("JSON") + "\n";

        std::fs::write(fixture_path(name), text).expect("the fixture written");
    }

    serde_json::from_str(&std::fs::read_to_string(fixture_path(name)).expect("the fixture")).expect("its JSON")
}

/// The tile of level `z` holding a point
fn tile_at(z: u8, lon: f64, lat: f64) -> TileId {
    let m = mercator(lon, lat);
    let n = f64::from(1u32 << z);

    TileId::new(z, (m.x * n) as u32, (m.y * n) as u32)
}

#[test]
fn a_tile_raised_to_the_ellipsoid_gains_the_geoid_height_proj_gives() {
    let fixture: Json = serde_json::from_str(&std::fs::read_to_string(fixture_path("geoid.json")).unwrap()).unwrap();
    let size = TILE as usize;
    let failures: Vec<String> = fixture["points"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|point| {
            let grid = geoid::grids().iter().find(|g| Some(g.name) == point["grid"].as_str())?;
            let (lon, lat) = (point["lon"].as_f64().unwrap(), point["lat"].as_f64().unwrap());
            let expected = point["height"].as_f64().unwrap();
            // Level 18: a pixel some 0.4 m across, where the geoid changes by less than a millimetre
            let tile = tile_at(18, lon, lat);
            let n = f64::from(1u32 << tile.z);
            let local = mercator(lon, lat) * n - DVec2::new(f64::from(tile.x), f64::from(tile.y));
            let (i, j) = ((local.x * size as f64) as usize, (local.y * size as f64) as usize);
            let mut heights = vec![0.0_f32; size * size];

            to_ellipsoid(tile, &mut heights);

            let h = f64::from(heights[j * size + i]);

            ((h - expected).abs() >= grid.within + 0.01)
                .then(|| format!("{} at {lon}, {lat}: {h}, PROJ {expected}", grid.name))
        })
        .collect();

    assert!(failures.is_empty(), "{failures:#?}");

    // Far from every grid: left as served
    let mut atlantic = vec![100.0_f32; size * size];

    to_ellipsoid(tile_at(12, -30.0, 40.0), &mut atlantic);
    assert!(atlantic.iter().all(|&h| h.to_bits() == 100.0_f32.to_bits()));
}

/// An analytic surface (metres) at a point: `base`, a summit of `height` at `peak` (lon, lat) falling off over
/// `radius` degrees, `slope` metres per degree of longitude east of the peak; under `void`, the server's no-data
fn surface(spec: &Json, lon: f64, lat: f64) -> f32 {
    let number = |key: &str| spec[key].as_f64().unwrap_or(0.0);
    let (plon, plat) = (spec["peak"][0].as_f64().unwrap(), spec["peak"][1].as_f64().unwrap());
    let (dx, dy) = ((lon - plon) * plat.to_radians().cos(), lat - plat);
    let radius = number("radius");
    let h = number("base")
        + number("height") * (-(dx * dx + dy * dy) / (radius * radius)).exp()
        + number("slope") * (lon - plon);
    let void = &spec["void"];
    let in_void = void["westOf"].as_f64().is_some_and(|w| lon < w) || void["southOf"].as_f64().is_some_and(|s| lat < s);

    if in_void {
        void["value"].as_f64().unwrap() as f32
    } else {
        h as f32
    }
}

/// The 256 × 256 altitudes of `tile` on a surface, at its pixels' centers, rows from the north
fn tile_heights(spec: &Json, tile: TileId) -> Vec<f32> {
    let size = TILE as usize;
    let (min, max) = tile.bounds();
    let at = |k: usize, lo: f64, hi: f64| lo + (hi - lo) * (k as f64 + 0.5) / size as f64;

    (0..size * size)
        .map(|k| {
            let ll = lon_lat(DVec2::new(at(k % size, min.x, max.x), at(k / size, min.y, max.y)));

            surface(spec, ll.x, ll.y)
        })
        .collect()
}

/// The validity mask of an image service over a tile: the pixels of every `every`-th column invalid
fn column_mask(every: usize) -> Vec<u8> {
    let size = TILE as usize;
    let mut mask = vec![0xFF_u8; size * size / 8];

    for k in (0..size * size).filter(|k| (k % size).is_multiple_of(every)) {
        mask[k / 8] &= !(0x80 >> (k % 8));
    }

    mask
}

fn body(name: &str) -> Body {
    match name {
        "mars" => Body::MARS,
        "moon" => Body::MOON,
        _ => Body::EARTH,
    }
}

/// A tile's prepared altitudes sampled every 16 pixels (from pixel 8), with its count of no-data before filling
fn sampled(heights: &[f32]) -> Json {
    let size = TILE as usize;

    (0..16)
        .flat_map(|j| (0..16).map(move |i| (j * 16 + 8) * size + i * 16 + 8))
        .map(|k| json!(heights[k]))
        .collect()
}

fn flat(tile: TileId) -> Json {
    json!([tile.z, tile.x, tile.y])
}

/// The scenes of the file: each a surface, a body, whether the geoid is asked, the tiles in the order they arrive
fn scenes() -> Json {
    let summit = json!({ "peak": [6.865, 45.832], "height": 3800.0, "radius": 0.05, "base": 1000.0, "slope": 20.0 });
    let coast = json!({ "peak": [7.3, 43.75], "height": 900.0, "radius": 0.08, "base": 50.0, "slope": 0.0,
        "void": { "southOf": 43.69, "value": -99_999.0 } });
    let border = json!({ "peak": [-1.75, 43.3], "height": 600.0, "radius": 0.1, "base": 200.0, "slope": 0.0,
        "void": { "westOf": -1.78, "value": -99_999.0 } });
    let hellas = json!({ "peak": [70.0, -42.0], "height": -8000.0, "radius": 3.0, "base": -200.0, "slope": 0.0,
        "void": { "westOf": 69.0, "value": -32_768.0 } });
    let antimeridian = json!({ "peak": [179.9, -16.5], "height": 1200.0, "radius": 0.3, "base": 0.0, "slope": 0.0 });
    let at =
        |levels: &[u8], lon: f64, lat: f64| -> Json { levels.iter().map(|&z| flat(tile_at(z, lon, lat))).collect() };

    json!([
        { "name": "Mont Blanc, geoid", "surface": summit, "body": "earth", "geoid": true,
          "tiles": at(&[6, 8, 10, 12, 14], 6.865, 45.832) },
        { "name": "Nice, the sea no-data", "surface": coast, "body": "earth", "geoid": false,
          "tiles": at(&[8, 11, 13], 7.25, 43.7) },
        { "name": "Pays basque, nothing past the border but the ancestor", "surface": border, "body": "earth",
          "geoid": false, "tiles": at(&[9, 12], -1.76, 43.3).as_array().unwrap().iter().cloned()
            .chain(at(&[12], -1.85, 43.3).as_array().unwrap().iter().cloned()).collect::<Vec<_>>() },
        { "name": "Hellas, deep ground of Mars", "surface": hellas, "body": "mars", "geoid": false,
          "tiles": at(&[3, 5], 69.5, -42.0) },
        { "name": "Image service mask", "surface": summit, "body": "earth", "geoid": false, "mask": 7,
          "tiles": at(&[11], 6.865, 45.832) },
        { "name": "Fiji, across the antimeridian", "surface": antimeridian, "body": "earth", "geoid": false,
          "tiles": at(&[6, 9], 179.9, -16.5) }
    ])
}

/// What a scene's prepared tiles and their coarse copies give the map
fn played(scene: &Json) -> Json {
    let body = body(scene["body"].as_str().unwrap());
    let geoid = scene["geoid"].as_bool().unwrap();
    let tiles: Vec<TileId> = scene["tiles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            TileId::new(
                t[0].as_u64().unwrap() as u8,
                t[1].as_u64().unwrap() as u32,
                t[2].as_u64().unwrap() as u32,
            )
        })
        .collect();
    let levels = tiles.iter().map(|t| t.z);
    let mut cache = Cache::new(levels.clone().min().unwrap(), levels.max().unwrap());
    let mut prepared = Vec::new();

    for &tile in &tiles {
        let mut heights = tile_heights(&scene["surface"], tile);

        if let Some(every) = scene["mask"].as_u64() {
            apply_mask(&mut heights, &column_mask(every as usize));
        }
        mark_no_data(&mut heights, no_data(&body));

        let voids = heights.iter().filter(|h| h.is_nan()).count();

        if geoid {
            to_ellipsoid(tile, &mut heights);
        }

        let ancestor = cache.ancestor_heights(tile);

        prepared.push(json!({
            "tile": flat(tile),
            "voids": voids,
            "ancestor": ancestor.map(|(a, _)| flat(a)),
        }));
        fill_no_data(&mut heights, tile, ancestor);
        prepared.last_mut().unwrap()["samples"] = sampled(&heights);
        cache.install(tile, coarse(&heights));
    }

    // Points round the finest tile: its center, its corners inward, a point off every tile, a point not a number
    let finest = *tiles.iter().max_by_key(|t| t.z).unwrap();
    let (min, max) = finest.bounds();
    let size = max - min;
    let mut points: Vec<DVec2> = [(0.5, 0.5), (0.1, 0.1), (0.9, 0.2), (0.3, 0.8), (0.95, 0.95)]
        .iter()
        .map(|&(u, v)| min + size * DVec2::new(u, v))
        .collect();
    let (coarsest_min, coarsest_max) = tiles.iter().min_by_key(|t| t.z).unwrap().bounds();

    points.push(coarsest_min + (coarsest_max - coarsest_min) * 0.03);
    points.push(DVec2::new(coarsest_max.x + 0.2, coarsest_min.y));
    points.push(DVec2::new(f64::NAN, 0.5));
    // The same place one world east: across the antimeridian x wraps
    points.push(min + size * 0.5 + DVec2::X);

    let altitudes: Vec<Json> = points
        .iter()
        .map(|&m| json!({ "m": [m.x, m.y], "altitude": cache.altitude(m) }))
        .collect();
    let ranges: Vec<Json> = [(0.25, 0.75), (0.0, 1.0), (0.45, 0.55)]
        .iter()
        .map(|&(a, b)| {
            let (lo, hi) = (min + size * a, min + size * b);

            json!({ "min": [lo.x, lo.y], "max": [hi.x, hi.y], "range": cache.height_range(lo, hi) })
        })
        .chain(std::iter::once({
            let (lo, hi) = (coarsest_min, coarsest_max);

            json!({ "min": [lo.x, lo.y], "max": [hi.x, hi.y], "range": cache.height_range(lo, hi) })
        }))
        .collect();
    let tops = |scale: f32| -> Json {
        let mut tops: Vec<(TileId, f32)> = cache.tops(scale).into_iter().collect();

        tops.sort_by_key(|(t, _)| (t.z, t.x, t.y));
        tops.iter().map(|&(t, h)| json!([t.z, t.x, t.y, h])).collect()
    };
    let below = finest.children()[3].children()[0];

    json!({
        "name": scene["name"],
        "prepared": prepared,
        "altitudes": altitudes,
        "heightRanges": ranges,
        "tops": tops(1.0),
        "topsExaggerated": tops(1.5),
        "ancestorOfFiner": cache.ancestor_heights(below).map(|(a, h)| json!({ "tile": flat(a), "first": h[0], "last": h[h.len() - 1] })),
    })
}

/// Whether two values are the same, numbers within a part in 10¹² (JSON's decimal text is not always read back to the
/// same last bit)
fn same(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Number(x), Json::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());

            (x - y).abs() <= 1e-12 * x.abs().max(y.abs()).max(1.0)
        }
        (Json::Array(x), Json::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y)),
        (Json::Object(x), Json::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}

#[test]
fn the_former_code_gives_the_recorded_altitudes() {
    let scenes = scenes();
    let results: Vec<Json> = scenes.as_array().unwrap().iter().map(played).collect();
    let fixture = recorded(
        "relief-altitudes.json",
        &json!({
            "about": "The relief's altitudes, recorded from the former code (legacy/crates/core/src/relief.rs, raster/cache.rs, raster/data.rs) by legacy/crates/core/tests/relief_altitudes.rs: each scene's tiles, in their order, made from its surface (metres: base + height × exp(-(Δlon·cos(peak lat)² + Δlat²) / radius²) + slope × Δlon, degrees; `void`: the server's no-data west or south of a line; `mask`: an image service's mask, every mask-th column invalid) at their 256 × 256 pixels' centers, prepared as the engine prepares an arriving tile (mask, no-data marked under the body's lowest ground less 800 m, geoid when asked, filled from the nearest ancestor kept), sampled every 16 pixels from pixel 8; then the coarse copies' altitude at Mercator points (elevationAt is it times the exaggeration; null: no tile there), height ranges over extents, tops (scale 1 and 1.5), and the ancestor a tile under the finest is filled from",
            "scenes": scenes,
            "results": results,
        }),
    );

    for (recorded, result) in fixture["results"].as_array().unwrap().iter().zip(&results) {
        assert!(same(recorded, result), "{}: {result}", result["name"]);
    }
}
