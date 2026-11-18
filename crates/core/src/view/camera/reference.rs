//! The flat views' projections against PROJ: the reference points of `tests/fixtures/crs.json` (`bun
//! scripts/crs-fixture.ts`), which the data's CRSs (`data/crs.ts`) are tested on too, so that the view and the data it
//! draws are placed alike.

use super::conic::GRS80_A;
use super::{Conic, ConicFrame, Transverse, TransverseFrame, mercator};
use glam::DVec2;

/// A frame's world, in pixels (any: the axes do not depend on it)
const WORLD: f64 = 512.0 * 1024.0;

/// A point's easting and northing (metres), the longitude and latitude (degrees) of its expected easting and northing
/// `p`, the meridians' convergence (degrees, the grid's north to the meridian's, clockwise) read from the frame's axes
/// the view is oriented by; None for a code no flat view takes
fn project(code: u32, lon: f64, lat: f64, p: DVec2) -> Option<(DVec2, DVec2, f64)> {
    let m = mercator(lon, lat);
    // The east on the frame's plane (y south), turned anticlockwise by the convergence
    let turn = |east: DVec2| (-east.y).atan2(east.x).to_degrees();

    if let Some(conic) = Conic::from_epsg(code) {
        let (east, _, _) = ConicFrame::new(conic, m, WORLD).axes(m);

        return Some((conic.forward(lon, lat), conic.inverse(p), turn(east)));
    }

    Transverse::from_epsg(code).map(|tm| {
        let (east, _, _) = TransverseFrame::new(tm, m, WORLD).axes(m);

        (tm.forward(lon, lat), tm.inverse(p), turn(east))
    })
}

#[test]
fn the_projections_place_points_as_proj_does() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../../../../../tests/fixtures/crs.json")).unwrap();
    let points = fixture["points"].as_array().unwrap();
    let failures: Vec<String> = points
        .iter()
        .filter_map(|point| {
            let number = |key: &str| point[key].as_f64().unwrap();
            let code = u32::try_from(point["code"].as_u64().unwrap()).unwrap();
            let (lon, lat, expected) = (number("lon"), number("lat"), DVec2::new(number("x"), number("y")));
            let Some((xy, back, convergence)) = project(code, lon, lat, expected) else {
                return Some(format!("EPSG:{code}: no flat view"));
            };
            let forward = (xy - expected).length();
            // Metres of the ground between the point and its longitude and latitude back, on the sphere of radius a:
            // near enough for a millimetre
            let ground = GRS80_A
                * DVec2::new((back.x - lon) * lat.to_radians().cos(), back.y - lat)
                    .length()
                    .to_radians();
            // Within 1e-6 degree, the angles brought into ±180°
            let turn = convergence - number("convergence");
            let turn = turn - 360.0 * (turn / 360.0).round();

            (forward >= 1e-3 || ground >= 1e-3 || turn.abs() >= 1e-6).then(|| {
                format!(
                    "EPSG:{code} at {lon}, {lat}: {forward:.4} m forward, {ground:.4} m back, {turn:e}° of convergence"
                )
            })
        })
        .collect();

    assert!(points.len() > 70, "{} points", points.len());
    assert!(failures.is_empty(), "{failures:#?}");
}
