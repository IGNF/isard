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
mod tests {
    use super::*;

    #[test]
    fn panoramas_turned_to_the_true_north() {
        // Two panoramas of a vehicle in Lambert-93 (Stereopolis' orientations): at Paris, west of the central meridian
        // (the grid's north 0.47° anticlockwise of the true north), and at Strasbourg, east of it
        let mut data = json!({
            "type": "FeatureCollection",
            "crs": { "type": "name", "properties": { "name": "EPSG:2154" } },
            "features": [
                { "type": "Feature", "geometry": { "type": "Point", "coordinates": [652_011.881_683, 6_860_882.565_485, 40.0] },
                  "properties": { "id": 7, "heading": 90.0, "pitch": 0.0, "roll": 0.0 } },
                { "type": "Feature", "geometry": { "type": "Point", "coordinates": [1_050_000.0, 6_840_000.0, 140.0] },
                  "properties": { "id": 8, "heading": 10.0, "pitch": 1.0, "roll": -2.0 } }
            ]
        });
        let l93 = Named::epsg(2154).unwrap();

        assert_eq!(true_north(&mut data, l93, true).unwrap(), 2);

        let paris = &data["features"][0];
        let heading = paris["properties"]["heading"].as_f64().unwrap();

        // PROJ's convergence there: −0.47447492°
        assert!((heading - (90.0 - 0.474_474_92)).abs() < 1e-6, "{heading}");

        let c = &paris["geometry"]["coordinates"];

        assert!((c[0].as_f64().unwrap() - 2.3461).abs() < 1e-8 && (c[1].as_f64().unwrap() - 48.8462).abs() < 1e-8);
        // Its altitude raised by the geoid, as the map raises those in Lambert-93
        assert!((c[2].as_f64().unwrap() - 40.0 - isard_geodesy::geoid::height(2.3461, 48.8462)).abs() < 1e-9);
        assert_eq!(paris["properties"]["id"], json!(7));
        // East of the central meridian: turned clockwise
        assert!(data["features"][1]["properties"]["heading"].as_f64().unwrap() > 10.0);
        // In longitudes and latitudes, named so: the map neither turns nor raises them again
        assert_eq!(crate::geojson::crs_of(&data).unwrap().map(|c| c.code), Some(4326));
    }

    #[test]
    fn not_panoramas() {
        let l93 = Named::epsg(2154).unwrap();

        assert!(true_north(&mut json!({ "type": "Point", "coordinates": [0, 0] }), l93, false).is_err());
        assert!(
            true_north(
                &mut json!({ "features": [{ "geometry": null, "properties": {} }] }),
                l93,
                false
            )
            .is_err()
        );
    }
}
