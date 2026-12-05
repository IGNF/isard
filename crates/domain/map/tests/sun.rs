//! The sun's position against NREL's Solar Position Algorithm (`tests/fixtures/sun.json`, written by
//! `scripts/test/time-fixture.ts`): 200 dates and places from 1950 to 2050, the poles among them

use isard_map::time::sun::{SunPosition, position};
use serde_json::Value;

/// The angle between two directions on the sky (degrees)
fn separation(a: SunPosition, b: SunPosition) -> f64 {
    let (a_alt, b_alt) = (a.altitude.to_radians(), b.altitude.to_radians());
    let cos = a_alt.sin() * b_alt.sin() + a_alt.cos() * b_alt.cos() * (a.azimuth - b.azimuth).to_radians().cos();

    cos.clamp(-1.0, 1.0).acos().to_degrees()
}

#[test]
fn the_sun_stands_within_the_tolerance_of_nrel_s_algorithm() {
    let path = format!("{}/../../../tests/fixtures/sun.json", env!("CARGO_MANIFEST_DIR"));
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let tolerance = fixture["tolerances"]["degrees"].as_f64().unwrap();
    let field = |p: &Value, key: &str| p[key].as_f64().unwrap();

    for p in fixture["positions"].as_array().unwrap() {
        let reference = SunPosition {
            azimuth: field(p, "azimuth"),
            altitude: field(p, "altitude"),
        };
        let computed = position(field(p, "time"), field(p, "lon"), field(p, "lat"));
        let off = separation(computed, reference);

        assert!(off <= tolerance, "{} at {}: {off}°", p["place"], p["time"]);
    }
}
