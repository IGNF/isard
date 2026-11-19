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
