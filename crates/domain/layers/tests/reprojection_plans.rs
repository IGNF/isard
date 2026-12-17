//! The plans of Web Mercator tiles and polar caps from sources in other grids (`xyz::reprojection`), against the
//! former planner's, recorded in `tests/fixtures/reprojection-plans.json` (`cartography/grid.ts`, in TypeScript, by
//! `scripts/test/reprojection-fixture.ts`, both as they were in the commit that added the fixture): the same source
//! tiles at the same places of the same mosaic, each point of
//! the mesh within a thousandth of a pixel, the same zooms. Both project through `isard_geodesy` (the page's geodesy
//! module then), itself checked against PROJ (`tests/fixtures/crs.json`).

use isard_geodesy::crs::Crs;
use isard_layers::xyz::reprojection::{Matrix, Plan, Reprojection};
use serde_json::Value as Json;

/// How far a point of the mesh may be from the recorded one (pixels of the mosaic)
const TOLERANCE: f64 = 1e-3;

fn number(value: &Json, default: f64) -> f64 {
    value.as_f64().unwrap_or(default)
}

/// A matrix as `addRaster`'s grid gives it, completed as the former planner did
fn matrix(m: &Json, index: usize) -> Matrix {
    let resolution = number(&m["resolution"], 0.0);
    let limits = m["limits"].as_array().map(|l| [0, 1, 2, 3].map(|k| number(&l[k], 0.0)));

    Matrix {
        id: match &m["id"] {
            Json::String(id) => id.clone(),
            Json::Number(id) => id.to_string(),
            _ => index.to_string(),
        },
        resolution,
        resolution_y: number(&m["resolutionY"], resolution),
        origin: [number(&m["origin"][0], 0.0), number(&m["origin"][1], 0.0)],
        tile_width: number(&m["tileWidth"], 256.0),
        tile_height: number(&m["tileHeight"], 256.0),
        matrix_width: number(&m["matrixWidth"], f64::INFINITY),
        matrix_height: number(&m["matrixHeight"], f64::INFINITY),
        limits,
    }
}

/// Whether two URLs are the same, their numbers (a WMS's box) within a billionth: the page's geodesy module computes
/// its sines and cosines with `libm`, the last digit of a box may differ
fn same_url(url: &str, recorded: &str) -> bool {
    let separators = |c: char| matches!(c, ',' | '&' | '=' | '?' | '/');
    let (tokens, recorded) = (url.split(separators), recorded.split(separators));

    tokens.clone().count() == recorded.clone().count()
        && tokens
            .zip(recorded)
            .all(|(a, b)| match (a.parse::<f64>(), b.parse::<f64>()) {
                (Ok(a), Ok(b)) => (a - b).abs() <= 1e-9 * a.abs().max(1.0),
                _ => a == b,
            })
}

/// Whether a plan is the recorded one (null: none), the difference said otherwise
fn compare(plan: Option<&Plan>, recorded: &Json, what: &str) -> Result<(), String> {
    let (plan, recorded) = match (plan, recorded) {
        (None, Json::Null) => return Ok(()),
        (Some(plan), recorded) if !recorded.is_null() => (plan, recorded),
        (plan, _) => return Err(format!("{what}: a plan {}, recorded {recorded}", plan.is_some())),
    };
    let sizes = [plan.size, plan.width, plan.height];
    let expected = ["size", "width", "height"].map(|k| number(&recorded[k], f64::NAN));

    // Whole numbers of pixels, recorded exactly
    if sizes.iter().zip(expected).any(|(a, b)| (a - b).abs() > 0.0) {
        return Err(format!("{what}: sizes {sizes:?}, recorded {expected:?}"));
    }

    let sources: Vec<_> = plan
        .sources
        .iter()
        .map(|s| (s.url.clone(), [s.x, s.y, s.w, s.h]))
        .collect();
    let recorded_sources: Vec<_> = recorded["sources"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| {
            let url = s["url"].as_str().unwrap_or_default().to_owned();

            (url, ["x", "y", "w", "h"].map(|k| number(&s[k], f64::NAN)))
        })
        .collect();

    let same_sources = sources.len() == recorded_sources.len()
        && sources
            .iter()
            .zip(&recorded_sources)
            .all(|((url, place), (recorded_url, recorded_place))| {
                // Whole pixels in both: equal to well under a pixel's billionth
                same_url(url, recorded_url) && place.iter().zip(recorded_place).all(|(a, b)| (a - b).abs() < 1e-9)
            });

    if !same_sources {
        return Err(format!("{what}: sources {sources:?}, recorded {recorded_sources:?}"));
    }

    let mesh = recorded["mesh"].as_array().map(Vec::as_slice).unwrap_or_default();

    if mesh.len() != plan.mesh.len() {
        return Err(format!(
            "{what}: {} mesh numbers, recorded {}",
            plan.mesh.len(),
            mesh.len()
        ));
    }

    for (k, (&v, r)) in plan.mesh.iter().zip(mesh).enumerate() {
        let same = match r.as_f64() {
            Some(r) => (f64::from(v) - r).abs() <= TOLERANCE,
            None => !v.is_finite(),
        };

        if !same {
            return Err(format!("{what}: mesh number {k} is {v}, recorded {r}"));
        }
    }

    Ok(())
}

#[test]
fn reprojected_tiles_are_planned_as_the_former_planner_did() {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../tests/fixtures/reprojection-plans.json"
    ))
    .expect("the fixture is in tests/fixtures");
    let fixture: Json = serde_json::from_str(&text).expect("the fixture is JSON");
    let mut failures = Vec::new();
    let mut plans = 0;

    for case in fixture["grids"].as_array().expect("grids") {
        let name = case["name"].as_str().unwrap_or_default();
        let grid = &case["grid"];
        let mut crs = Crs::from_name(grid["crs"].as_str().unwrap_or_default()).expect("a built-in CRS");
        let matrices = grid["matrices"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(i, m)| matrix(m, i))
            .collect();
        let bounds = grid["bounds"]
            .as_array()
            .map(|b| [0, 1, 2, 3].map(|k| number(&b[k], 0.0)));
        let reprojection = Reprojection::new(matrices, bounds, &mut crs);
        let url = case["url"].as_str().unwrap_or_default();

        for tile in case["tiles"].as_array().expect("tiles") {
            let [z, x, y] = [0, 1, 2].map(|k| tile["tile"][k].as_u64().unwrap_or(0));
            let size = number(&tile["size"], 256.0);
            let key = (z as u8, x as u32, y as u32);
            let plan = reprojection.plan_tile(url, key, size, &mut crs);

            plans += 1;
            if let Err(failure) = compare(plan.as_ref(), &tile["plan"], &format!("{name} {z}/{x}/{y} at {size}")) {
                failures.push(failure);
            }
        }

        for cap in case["caps"].as_array().expect("caps") {
            let north = cap["pole"].as_u64() == Some(0);
            let size = number(&cap["size"], 512.0);
            let plan = reprojection.plan_cap(url, north, size, &mut crs);

            plans += 1;
            if let Err(failure) = compare(plan.as_ref(), &cap["plan"], &format!("{name} cap north {north}")) {
                failures.push(failure);
            }
        }

        let zooms = reprojection.zooms(&mut crs);
        let recorded = ["minZoom", "maxZoom"].map(|k| case["zooms"][k].as_u64().unwrap_or(99));

        if [u64::from(zooms.0), u64::from(zooms.1)] != recorded {
            failures.push(format!("{name}: zooms {zooms:?}, recorded {recorded:?}"));
        }
    }

    assert!(plans > 100, "the fixture holds {plans} plans");
    assert!(
        failures.is_empty(),
        "{} of {plans} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
