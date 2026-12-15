//! GeoJSON read, its positions changed in place, written: a geometry, a feature or a collection of them, its legacy
//! `crs` member naming the CRS of its coordinates (as a WFS's output in EPSG:2154), as the SDK reads it (`crsOf`).

use crate::{Heights, Named};
use glam::DVec2;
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

/// Every position of a geometry, a feature or a collection, changed by `f` (its numbers: x, y and maybe z…); how many
fn positions(data: &mut Value, f: &mut impl FnMut(&mut [Value])) -> usize {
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

    match data.get("type").and_then(Value::as_str) {
        Some("FeatureCollection") => data
            .get_mut("features")
            .and_then(Value::as_array_mut)
            .map_or(0, |features| features.iter_mut().map(|item| positions(item, f)).sum()),
        Some("Feature") => data.get_mut("geometry").map_or(0, |g| positions(g, f)),
        Some("GeometryCollection") => data
            .get_mut("geometries")
            .and_then(Value::as_array_mut)
            .map_or(0, |geometries| {
                geometries.iter_mut().map(|item| positions(item, f)).sum()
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
        // Its box in the old CRS, no longer true
        object.remove("bbox");
    }
}

/// Its positions from `from` to `to`, their heights kept; how many
pub(crate) fn reproject(data: &mut Value, from: Named, to: Named) -> usize {
    let count = positions(data, &mut |p| {
        if let Some(q) = xy(p) {
            let g = from.crs.inverse(q);
            let r = to.crs.forward(g.x, g.y);

            p[0] = json!(r.x);
            p[1] = json!(r.y);
        }
    });

    set_crs(data, to);

    count
}

/// Its third coordinates (in `crs`) to the other system of heights; how many (the positions with one)
pub(crate) fn heights(data: &mut Value, crs: Named, heights: Heights) -> usize {
    let mut count = 0;

    positions(data, &mut |p| {
        if let (Some(q), Some(z)) = (xy(p), p.get(2).and_then(Value::as_f64)) {
            let g = crs.crs.inverse(q);

            p[2] = json!(heights.convert(g.x, g.y, z));
            count += 1;
        }
    });

    count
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

        assert_eq!(count, 7);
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

        reproject(&mut data, l93, cc49);
        assert_eq!(crs_of(&data).unwrap().map(|c| c.code), Some(3949));
        reproject(&mut data, cc49, l93);

        let back = &data["features"][1]["geometry"]["geometries"][1]["coordinates"];

        assert!((back[0].as_f64().unwrap() - 652_011.881_683).abs() < 1e-6, "{back}");
        assert!((back[1].as_f64().unwrap() - 6_860_882.565_485).abs() < 1e-6, "{back}");
    }

    #[test]
    fn heights_raised_by_the_geoid() {
        let mut data = parcels();
        let l93 = crs_of(&data).unwrap().unwrap();

        // Only the positions with a third coordinate
        assert_eq!(heights(&mut data, l93, Heights::Ellipsoidal), 2);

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
