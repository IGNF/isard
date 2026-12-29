//! The crate against PROJ, through its public API: the projections on the reference points of
//! `tests/fixtures/crs.json`, the geoid on those of `tests/fixtures/geoid.json` (both made by `cargo run -p isard-tools
//! -- proj-check --write`). The SDK's CRSs (`test/geodesy/crs.test.ts`) and the flat views' frames are tested on the
//! same points, so that the view, the data it draws and the data prepared before the map are placed alike.

use glam::DVec2;
use isard_geodesy::geoid;
use isard_geodesy::projection::{Ellipsoid, Projection};

#[test]
fn the_projections_place_points_as_proj_does() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!("../../../../tests/fixtures/crs.json")).unwrap();
    let points = fixture["points"].as_array().unwrap();
    let failures: Vec<String> = points
        .iter()
        .filter_map(|point| {
            let number = |key: &str| point[key].as_f64().unwrap();
            let code = u32::try_from(point["code"].as_u64().unwrap()).unwrap();
            let (lon, lat, expected) = (number("lon"), number("lat"), DVec2::new(number("x"), number("y")));
            let Some(projection) = Projection::from_epsg(code) else {
                return Some(format!("EPSG:{code}: not built in"));
            };
            let forward = (projection.forward(lon, lat) - expected).length();
            let back = projection.inverse(expected);
            // Metres of the ground between the point and its longitude and latitude back, on the sphere of radius a:
            // near enough for a millimetre
            let ground = Ellipsoid::GRS80.a
                * DVec2::new((back.x - lon) * lat.to_radians().cos(), back.y - lat)
                    .length()
                    .to_radians();
            // Within 1e-6 degree, the angles brought into ±180°
            let (convergence, k) = projection.convergence_and_scale(lon, lat);
            let turn = convergence.to_degrees() - number("convergence");
            let turn = turn - 360.0 * (turn / 360.0).round();
            // Within 1e-7 of PROJ's scale factor (printed to 1e-8)
            let scale = (k - number("scale")).abs();

            // Asked as "is close", so that a result that is not a number fails
            let close = forward < 1e-3 && ground < 1e-3 && turn.abs() < 1e-6 && scale < 1e-7;

            (!close).then(|| {
                format!(
                    "EPSG:{code} at {lon}, {lat}: {forward:.4} m forward, {ground:.4} m back, {turn:e}° of convergence, \
                     {scale:e} of scale"
                )
            })
        })
        .collect();

    assert!(points.len() > 70, "{} points", points.len());
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn the_geoid_gives_the_heights_proj_does() {
    // The reference points of tests/fixtures/geoid.json (`isard proj-check`: PROJ's `cct` with each territory's full
    // grid), within the error of the kept nodes each grid gives (`within`) and a centimetre of rounding
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../../../../tests/fixtures/geoid.json")).unwrap();
    let points = fixture["points"].as_array().unwrap();
    let failures: Vec<String> = points
        .iter()
        .filter_map(|point| {
            let name = point["grid"].as_str().unwrap();
            let grid = geoid::grids().iter().find(|g| g.name == name).expect(name);
            let (lon, lat, expected) = (
                point["lon"].as_f64().unwrap(),
                point["lat"].as_f64().unwrap(),
                point["height"].as_f64().unwrap(),
            );
            let h = geoid::height(lon, lat);
            // Asked as "is close", so that a height that is not a number fails
            let close = (h - expected).abs() < grid.max_error_metres + 0.01;

            (!close).then(|| format!("{name} at {lon}, {lat}: {h}, PROJ {expected}"))
        })
        .collect();

    // Every grid tested
    assert!(
        geoid::grids()
            .iter()
            .all(|g| points.iter().any(|p| p["grid"].as_str() == Some(g.name)))
    );
    assert!(failures.is_empty(), "{failures:#?}");
}
