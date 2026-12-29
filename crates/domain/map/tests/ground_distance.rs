//! The metres between two points of the ground, against a recording of
//! isard's own answers, kept since (`tests/fixtures/map-settings.json`, `distances`).

use glam::DVec2;
use isard_map::camera::scale::ground_distance;
use serde_json::Value;

#[test]
fn metres_between_two_points_of_the_ground() {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../../tests/fixtures/map-settings.json")).expect("the fixture");

    for case in fixture["distances"].as_array().expect("cases") {
        let point = |name: &str| -> DVec2 {
            serde_json::from_value::<[f64; 2]>(case[name].clone())
                .expect("a point")
                .into()
        };
        let radius = case["radius"].as_f64().expect("a radius");
        let found = ground_distance(point("from"), point("to"), radius);

        assert!(
            (found - case["metres"].as_f64().expect("metres")).abs() < 1e-6,
            "{case}: {found}"
        );
    }
}
