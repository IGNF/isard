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
