//! The flat views' frames against PROJ: on the reference points of `tests/fixtures/crs.json`, which
//! `isard_geodesy::projection` is tested on (its projections forward and inverse), the east of a frame's plane turned
//! by the meridians' convergence PROJ gives, so that the view is oriented as the data it draws is placed.

use isard_geodesy::crs::mercator;
use isard_geodesy::projection::Projection;
use isard_map::camera::PlaneFrame;

/// A frame's world, in pixels (any: the axes do not depend on it)
const WORLD: f64 = 512.0 * 1024.0;

#[test]
fn the_frames_turn_as_proj_does() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!("../../../../tests/fixtures/crs.json")).unwrap();
    let points = fixture["points"].as_array().unwrap();
    let failures: Vec<String> = points
        .iter()
        .filter_map(|point| {
            let number = |key: &str| point[key].as_f64().unwrap();
            let code = u32::try_from(point["code"].as_u64().unwrap()).unwrap();
            let (lon, lat) = (number("lon"), number("lat"));
            let m = mercator(lon, lat);
            let Some(plane) = Projection::from_epsg(code) else {
                return Some(format!("EPSG:{code}: no flat view"));
            };
            // The east on the frame's plane (y south), turned anticlockwise by the convergence
            let (east, _, _) = PlaneFrame::new(plane, m, WORLD).axes(m);
            let turn = (-east.y).atan2(east.x).to_degrees() - number("convergence");
            // Within 1e-6 degree, the angles brought into ±180°
            let turn = turn - 360.0 * (turn / 360.0).round();

            // Asked as "is close", so that an angle that is not a number fails
            let close = turn.abs() < 1e-6;

            (!close).then(|| format!("EPSG:{code} at {lon}, {lat}: {turn:e}° of convergence"))
        })
        .collect();

    assert!(points.len() > 70, "{} points", points.len());
    assert!(failures.is_empty(), "{failures:#?}");
}
