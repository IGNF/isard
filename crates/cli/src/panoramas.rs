//! A vehicle's panoramas prepared before the map: the orientations file the SDK's `loadPanoramas` reads
//! (`orientationsUrl`: GeoJSON points, `heading`, `pitch` and `roll` in degrees in the CRS's grid) made into one in
//! longitudes and latitudes, its attitudes against the true north and its heights above the ellipsoid. The map then
//! turns nothing (a geographic CRS's grid north is the north) and raises nothing (its `geoid` option off but in
//! Lambert-93), and draws it as it draws the original.

use crate::{Heights, Named};
use isard_geodesy::orientation::Attitude;
use serde_json::{Map, Value, json};

/// A panorama's number, 0 if missing (as the SDK reads it)
fn number(properties: &Map<String, Value>, key: &str) -> f64 {
    properties.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

/// Its panoramas to longitudes and latitudes, their attitudes turned to the true north, their altitudes raised by the
/// geoid if `geoid`; how many
pub(crate) fn true_north(data: &mut Value, crs: Named, geoid: bool) -> Result<usize, String> {
    let features = data
        .get_mut("features")
        .and_then(Value::as_array_mut)
        .ok_or("not a FeatureCollection of panoramas")?;

    for feature in features.iter_mut() {
        let position = feature
            .pointer("/geometry/coordinates")
            .and_then(Value::as_array)
            .and_then(|c| {
                Some([
                    c.first()?.as_f64()?,
                    c.get(1)?.as_f64()?,
                    c.get(2).and_then(Value::as_f64).unwrap_or(0.0),
                ])
            })
            .ok_or("a panorama without a position")?;
        let g = crs.crs.inverse(glam::DVec2::new(position[0], position[1]));
        let z = if geoid {
            Heights::Ellipsoidal.convert(g.x, g.y, position[2])
        } else {
            position[2]
        };
        let properties = feature
            .get_mut("properties")
            .and_then(Value::as_object_mut)
            .ok_or("a panorama without properties")?;
        let attitude = Attitude {
            heading: number(properties, "heading"),
            pitch: number(properties, "pitch"),
            roll: number(properties, "roll"),
        }
        .true_north(crs.crs.convergence(g.x, g.y));

        properties.insert("heading".into(), json!(attitude.heading));
        properties.insert("pitch".into(), json!(attitude.pitch));
        properties.insert("roll".into(), json!(attitude.roll));
        feature["geometry"]["coordinates"] = json!([g.x, g.y, z]);
    }

    let count = features.len();

    if let Some(object) = data.as_object_mut() {
        object.insert(
            "crs".into(),
            json!({ "type": "name", "properties": { "name": "urn:ogc:def:crs:OGC:1.3:CRS84" } }),
        );
        object.remove("bbox");
    }

    Ok(count)
}

#[cfg(test)]
mod tests;
