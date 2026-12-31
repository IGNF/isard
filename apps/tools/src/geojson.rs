//! GeoJSON read, its positions changed in place, written: a geometry, a feature or a collection of them, its legacy
//! `crs` member naming the CRS of its coordinates (as a WFS's output in EPSG:2154), as the SDK reads it (`crsOf`).

use crate::{Heights, Named};
use glam::DVec2;
use isard_geodesy::crs::Crs;
use serde_json::{Value, json};
use std::path::Path;

/// The file's JSON
pub(crate) fn read(path: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;

    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The JSON written to a file
pub(crate) fn write(path: &Path, data: &Value) -> Result<(), String> {
    let text = serde_json::to_string(data).map_err(|e| e.to_string())?;

    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The CRS its `crs` member names (`{ "type": "name", "properties": { "name": … } }`), if any; an error for one not
/// built in
pub(crate) fn crs_of(data: &Value) -> Result<Option<Named>, String> {
    data.pointer("/crs/properties/name")
        .and_then(Value::as_str)
        .map(Named::parse)
        .transpose()
}

/// Calls `f` on every position of a geometry, a feature or a collection (its numbers: x, y and maybe z) and returns how
/// many there are. Removes each `bbox` for which `stale` is true, since `f` makes it wrong
fn positions(data: &mut Value, stale: fn(&Value) -> bool, f: &mut impl FnMut(&mut [Value])) -> usize {
    /// The positions of a geometry's coordinates, however deep (arrays of arrays of positions)
    fn coordinates(c: &mut Value, f: &mut impl FnMut(&mut [Value])) -> usize {
        match c {
            Value::Array(items) if items.first().is_some_and(Value::is_number) => {
                f(items);

                1
            }
            Value::Array(items) => items.iter_mut().map(|item| coordinates(item, f)).sum(),
            _ => 0,
        }
    }

    if data.get("bbox").is_some_and(stale)
        && let Some(object) = data.as_object_mut()
    {
        object.remove("bbox");
    }

    match data.get("type").and_then(Value::as_str) {
        Some("FeatureCollection") => data
            .get_mut("features")
            .and_then(Value::as_array_mut)
            .map_or(0, |features| {
                features.iter_mut().map(|item| positions(item, stale, f)).sum()
            }),
        Some("Feature") => data.get_mut("geometry").map_or(0, |g| positions(g, stale, f)),
        Some("GeometryCollection") => data
            .get_mut("geometries")
            .and_then(Value::as_array_mut)
            .map_or(0, |geometries| {
                geometries.iter_mut().map(|item| positions(item, stale, f)).sum()
            }),
        Some(_) => data.get_mut("coordinates").map_or(0, |c| coordinates(c, f)),
        None => 0,
    }
}

/// A position's first two numbers
fn xy(p: &[Value]) -> Option<DVec2> {
    Some(DVec2::new(p.first()?.as_f64()?, p.get(1)?.as_f64()?))
}

/// The `crs` member of a CRS: none for longitudes and latitudes (RFC 7946), else its name
fn set_crs(data: &mut Value, to: Named) {
    if let Some(object) = data.as_object_mut() {
        if to.crs.is_geographic() {
            object.remove("crs");
        } else {
            object.insert(
                "crs".into(),
                json!({ "type": "name", "properties": { "name": format!("urn:ogc:def:crs:EPSG::{}", to.code) } }),
            );
        }
    }
}

/// Its positions from `from` to `to`, their heights kept; how many. An error for positions `to` has no coordinates for
/// (a pole in Web Mercator, whose northing is infinite there)
pub(crate) fn reproject(data: &mut Value, from: Named, to: Named) -> Result<usize, String> {
    let mut failed = 0;
    let mut first = None;
    let count = positions(data, |_| true, &mut |p| {
        let moved = xy(p).map(|q| {
            let g = from.crs.inverse(q);

            // The tangent of a pole is a large number in floats, not an infinite one
            if to.crs == Crs::WebMercator && g.y.abs() >= 90.0 {
                DVec2::INFINITY
            } else {
                to.crs.forward(g.x, g.y)
            }
        });

        if let Some(r) = moved.filter(|r| r.is_finite()) {
            p[0] = json!(r.x);
            p[1] = json!(r.y);
        } else {
            failed += 1;
            first.get_or_insert_with(|| Value::from(p.to_vec()));
        }
    });

    if let Some(first) = first {
        return Err(format!(
            "{failed} of {count} positions have no place in EPSG:{}, the first {first}",
            to.code
        ));
    }

    set_crs(data, to);

    Ok(count)
}

/// Its third coordinates (in `crs`) to the other system of heights; how many (the positions with one), and
/// how many of them are outside the geoid's grids. The boxes with heights are left out
pub(crate) fn heights(data: &mut Value, crs: Named, heights: Heights) -> (usize, usize) {
    let (mut count, mut outside) = (0, 0);
    let with_heights = |bbox: &Value| bbox.as_array().is_some_and(|numbers| numbers.len() > 4);

    positions(data, with_heights, &mut |p| {
        if let (Some(q), Some(z)) = (xy(p), p.get(2).and_then(Value::as_f64)) {
            let g = crs.crs.inverse(q);

            p[2] = json!(heights.convert(g.x, g.y, z));
            count += 1;
            outside += usize::from(!isard_geodesy::geoid::covers(g.x, g.y));
        }
    });

    (count, outside)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two parcels in Lambert-93 (a WFS's output), the second with heights, and a point
    fn parcels() -> Value {
        json!({
            "type": "FeatureCollection",
            "crs": { "type": "name", "properties": { "name": "urn:ogc:def:crs:EPSG::2154" } },
            "bbox": [652_000, 6_860_000, 653_000, 6_861_000],
            "features": [
                { "type": "Feature", "properties": { "id": 1 }, "geometry": { "type": "Polygon", "coordinates": [[
                    [652_011.881_683, 6_860_882.565_485], [652_100.0, 6_860_882.565_485], [652_100.0, 6_860_950.0],
                    [652_011.881_683, 6_860_882.565_485]
                ]] } },
                { "type": "Feature", "properties": { "id": 2 }, "geometry": { "type": "GeometryCollection", "geometries": [
                    { "type": "LineString", "coordinates": [[652_011.881_683, 6_860_882.565_485, 35.0], [652_050.0, 6_860_900.0, 36.0]] },
                    { "type": "Point", "coordinates": [652_011.881_683, 6_860_882.565_485] }
                ] } },
                { "type": "Feature", "properties": {}, "geometry": null }
            ]
        })
    }

    #[test]
    fn reprojected_to_longitudes_and_latitudes() {
        let mut data = parcels();
        let from = crs_of(&data).unwrap().unwrap();
        let count = reproject(&mut data, from, Named::WGS84);

        assert_eq!(count, Ok(7));
        // The Panthéon, as PROJ places it (tests/fixtures/crs.json), back to its longitude and latitude
        let first = &data["features"][0]["geometry"]["coordinates"][0][0];

        assert!((first[0].as_f64().unwrap() - 2.3461).abs() < 1e-8, "{first}");
        assert!((first[1].as_f64().unwrap() - 48.8462).abs() < 1e-8, "{first}");
        // Heights kept, the members of longitudes and latitudes (RFC 7946): no `crs`, no stale `bbox`
        assert_eq!(
            data["features"][1]["geometry"]["geometries"][0]["coordinates"][1][2],
            json!(36.0)
        );
        assert!(data.get("crs").is_none() && data.get("bbox").is_none());
        assert_eq!(data["features"][0]["properties"]["id"], json!(1));
    }

    #[test]
    fn reprojected_into_another_grid_and_back() {
        let mut data = parcels();
        let l93 = crs_of(&data).unwrap().unwrap();
        let cc49 = Named::epsg(3949).unwrap();

        reproject(&mut data, l93, cc49).unwrap();
        assert_eq!(crs_of(&data).unwrap().map(|c| c.code), Some(3949));
        reproject(&mut data, cc49, l93).unwrap();

        let back = &data["features"][1]["geometry"]["geometries"][1]["coordinates"];

        assert!((back[0].as_f64().unwrap() - 652_011.881_683).abs() < 1e-6, "{back}");
        assert!((back[1].as_f64().unwrap() - 6_860_882.565_485).abs() < 1e-6, "{back}");
    }

    #[test]
    fn heights_raised_by_the_geoid() {
        let mut data = parcels();
        let l93 = crs_of(&data).unwrap().unwrap();

        // Only the positions with a third coordinate
        assert_eq!(heights(&mut data, l93, Heights::Ellipsoidal), (2, 0));

        let z = data["features"][1]["geometry"]["geometries"][0]["coordinates"][0][2]
            .as_f64()
            .unwrap();

        assert!(
            (z - 35.0 - isard_geodesy::geoid::height(2.3461, 48.8462)).abs() < 1e-6,
            "{z}"
        );
        heights(&mut data, l93, Heights::Altitude);
        assert_eq!(parcels()["features"][1], {
            let z = &mut data["features"][1]["geometry"]["geometries"][0]["coordinates"][0][2];

            *z = json!((z.as_f64().unwrap() * 1e6).round() / 1e6);
            data["features"][1].clone()
        });
    }

    #[test]
    fn heights_outside_the_geoid_s_grids_are_counted() {
        // Paris, then Zurich
        let mut data = json!({ "type": "MultiPoint", "coordinates": [[2.35, 48.85, 35.0], [8.55, 47.37, 400.0]] });

        assert_eq!(heights(&mut data, Named::WGS84, Heights::Ellipsoidal), (2, 1));
    }

    #[test]
    fn boxes_left_out_at_every_level() {
        let boxed = |bbox: Value| {
            json!({ "type": "FeatureCollection", "bbox": bbox, "features": [{
                "type": "Feature", "bbox": bbox, "properties": { "bbox": "kept" },
                "geometry": { "type": "Point", "bbox": bbox, "coordinates": [2.35, 48.85, 35.0] }
            }] })
        };
        let has_boxes = |data: &Value| {
            [
                data.get("bbox"),
                data["features"][0].get("bbox"),
                data["features"][0]["geometry"].get("bbox"),
            ]
            .into_iter()
            .flatten()
            .count()
        };
        let mut flat = boxed(json!([2.35, 48.85, 2.35, 48.85]));
        let mut raised = boxed(json!([2.35, 48.85, 35.0, 2.35, 48.85, 35.0]));

        // A box of longitudes and latitudes stays true when heights move
        heights(&mut flat, Named::WGS84, Heights::Ellipsoidal);
        heights(&mut raised, Named::WGS84, Heights::Ellipsoidal);
        assert_eq!((has_boxes(&flat), has_boxes(&raised)), (3, 0));

        reproject(&mut flat, Named::WGS84, Named::epsg(2154).unwrap()).unwrap();
        assert_eq!(has_boxes(&flat), 0);
        assert_eq!(flat["features"][0]["properties"]["bbox"], "kept");
    }

    #[test]
    fn a_position_the_target_cannot_hold_is_an_error() {
        // PROJ: `echo 0 91 | proj +proj=webmerc` says "Invalid latitude"
        let mut data = json!({ "type": "MultiPoint", "coordinates": [[2.35, 48.85], [0.0, 91.0]] });
        let error = reproject(&mut data, Named::WGS84, Named::epsg(3857).unwrap()).unwrap_err();

        assert!(error.starts_with("1 of 2 positions") && error.contains("91"), "{error}");

        // Both poles, whose northing is infinite; not the latitudes just before them
        let into_mercator = |lat: f64| {
            let mut point = json!({ "type": "Point", "coordinates": [0.0, lat] });

            reproject(&mut point, Named::WGS84, Named::epsg(3857).unwrap())
        };

        assert!(into_mercator(90.0).is_err() && into_mercator(-90.0).is_err());
        assert!(into_mercator(89.0).is_ok() && into_mercator(-89.0).is_ok());
    }

    #[test]
    fn a_crs_not_built_in() {
        let data = json!({ "type": "Feature", "crs": { "properties": { "name": "EPSG:27572" } }, "geometry": null });

        assert!(crs_of(&data).is_err());
        assert!(
            crs_of(&json!({ "type": "Point", "coordinates": [1, 2] }))
                .unwrap()
                .is_none()
        );
    }
}
