//! UTM and MGRS against `tests/fixtures/mgrs.json` (made by `scripts/test/mgrs-fixture.ts` from PROJ and proj4js's
//! `mgrs`), which the SDK's tests read too: each position's zone, its easting and northing as PROJ gives them, its MGRS
//! texts with 0 to 5 digits, the texts read back to the middle of their square, the others refused; within the
//! fixture's tolerances.

use isard_geodesy::mgrs::{Hemisphere, MgrsError, Utm, from_mgrs, from_utm, to_mgrs, to_utm, utm_zone};
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("../../../../tests/fixtures/mgrs.json")).unwrap()
}

fn number(value: &Value, key: &str) -> f64 {
    value[key].as_f64().unwrap()
}

#[test]
fn positions_in_utm_as_proj_gives_them() {
    let fixture = fixture();
    let metres = number(&fixture["tolerances"], "metres");

    for p in fixture["positions"].as_array().unwrap() {
        let (place, lon, lat) = (p["place"].as_str().unwrap(), number(p, "lon"), number(p, "lat"));
        let utm = to_utm(lon, lat, None).unwrap();
        let hemisphere = if p["hemisphere"] == "S" {
            Hemisphere::South
        } else {
            Hemisphere::North
        };

        assert_eq!(u64::from(utm_zone(lon, lat)), p["zone"].as_u64().unwrap(), "{place}");
        assert_eq!(utm.hemisphere, hemisphere, "{place}");
        assert!(
            (utm.easting - number(p, "easting")).abs() < metres,
            "{place}: {}",
            utm.easting
        );
        assert!(
            (utm.northing - number(p, "northing")).abs() < metres,
            "{place}: {}",
            utm.northing
        );
    }
}

#[test]
fn positions_written_with_0_to_5_digits() {
    let fixture = fixture();

    for p in fixture["positions"].as_array().unwrap() {
        for (digits, text) in (0u32..).zip(p["mgrs"].as_array().unwrap()) {
            let written = to_mgrs(number(p, "lon"), number(p, "lat"), digits).unwrap();

            assert_eq!(written, text.as_str().unwrap(), "{}", p["place"]);
        }
    }
    for lon_lat in fixture["outOfRange"].as_array().unwrap() {
        assert!(to_mgrs(lon_lat[0].as_f64().unwrap(), lon_lat[1].as_f64().unwrap(), 5).is_err());
    }
}

#[test]
fn texts_read_back_to_the_middle_of_their_square() {
    let fixture = fixture();
    let degrees = number(&fixture["tolerances"], "degrees");

    for t in fixture["texts"].as_array().unwrap() {
        let text = t["text"].as_str().unwrap();
        let position = from_mgrs(text).unwrap();

        assert_eq!(position.precision, number(t, "precision"), "{text}");
        // A longitude compared a turn apart: PROJ gives 179.9998° where isard gives -180.0002°
        let east = (position.lon_lat.x - number(t, "lon") + 540.0).rem_euclid(360.0) - 180.0;

        assert!(east.abs() < degrees, "{text}: {}", position.lon_lat);
        assert!(
            (position.lon_lat.y - number(t, "lat")).abs() < degrees,
            "{text}: {}",
            position.lon_lat
        );
    }
    for text in fixture["invalid"].as_array().unwrap() {
        assert!(from_mgrs(text.as_str().unwrap()).is_err(), "{text}");
    }
}

#[test]
fn zones_out_of_1_to_60_refused() {
    for zone in fixture()["noSuchZone"].as_array().unwrap() {
        let zone = u32::try_from(zone.as_u64().unwrap()).unwrap();
        let utm = Utm {
            zone,
            hemisphere: Hemisphere::North,
            easting: 500_000.0,
            northing: 0.0,
        };

        assert_eq!(to_utm(2.0, 48.0, Some(zone)), Err(MgrsError::NoSuchZone(zone)));
        assert_eq!(from_utm(&utm), Err(MgrsError::NoSuchZone(zone)));
    }
}
