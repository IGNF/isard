//! The tactical graphics against `tests/fixtures/tactical.json`, which the SDK's tests read too: for each recorded
//! code, control points and options, the kind and the graphic (lines, areas, labels) the SDK's TypeScript gave before
//! its port.

use isard_layers::defense::tactical::{self, Feature, Geometry, TacticalGraphic, TacticalOptions};
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("../../../../tests/fixtures/tactical.json")).unwrap()
}

/// A geometry's positions, one after the other
fn positions(geometry: &Geometry) -> Vec<[f64; 2]> {
    match geometry {
        Geometry::Point { coordinates } => vec![*coordinates],
        Geometry::LineString { coordinates } => coordinates.clone(),
        Geometry::Polygon { coordinates } => coordinates.concat(),
    }
}

/// Whether two lists of features are the same: their properties and kinds of geometry exactly, their positions
/// within `degrees`
fn assert_alike(ours: &[Feature], recorded: &[Feature], degrees: f64, what: &str) {
    assert_eq!(ours.len(), recorded.len(), "{what}: as many features");
    for (ours, recorded) in ours.iter().zip(recorded) {
        assert_eq!(ours.properties, recorded.properties, "{what}");
        assert_eq!(
            std::mem::discriminant(&ours.geometry),
            std::mem::discriminant(&recorded.geometry),
            "{what}: the same kind of geometry"
        );

        let (ours, recorded) = (positions(&ours.geometry), positions(&recorded.geometry));

        assert_eq!(ours.len(), recorded.len(), "{what}: as many positions");
        for (ours, recorded) in ours.iter().zip(&recorded) {
            assert!(
                (ours[0] - recorded[0]).abs() <= degrees && (ours[1] - recorded[1]).abs() <= degrees,
                "{what}: {ours:?} for {recorded:?}"
            );
        }
    }
}

#[test]
fn each_recorded_code_gives_its_kind_and_its_graphic() {
    let fixture = fixture();
    let degrees = fixture["tolerances"]["degrees"].as_f64().unwrap();
    let cases = fixture["graphics"].as_array().unwrap();

    assert!(cases.len() > 50);
    for case in cases {
        let what = case["what"].as_str().unwrap();
        let sidc = case["sidc"].as_str().unwrap();
        // The control points' longitudes and latitudes, their altitudes left out
        let points: Vec<[f64; 2]> = serde_json::from_value::<Vec<Vec<f64>>>(case["points"].clone())
            .unwrap()
            .iter()
            .map(|point| [point[0], point[1]])
            .collect();
        let options: TacticalOptions = case
            .get("options")
            .map(|options| serde_json::from_value(options.clone()).unwrap())
            .unwrap_or_default();
        let recorded: Option<TacticalGraphic> = serde_json::from_value(case["graphic"].clone()).unwrap();
        let ours = tactical::graphic(sidc, &points, &options);

        assert_eq!(
            serde_json::to_value(tactical::kind(sidc)).unwrap(),
            case["kind"],
            "{what}"
        );
        assert_eq!(ours.is_some(), recorded.is_some(), "{what}: a graphic or none");
        if let (Some(ours), Some(recorded)) = (ours, recorded) {
            assert_alike(&ours.lines.features, &recorded.lines.features, degrees, what);
            assert_alike(&ours.areas.features, &recorded.areas.features, degrees, what);
            assert_alike(&ours.labels.features, &recorded.labels.features, degrees, what);
        }
    }
}

#[test]
fn a_graphic_is_written_as_the_geojson_recorded() {
    let fixture = fixture();
    let case = &fixture["graphics"][1];
    let points: Vec<[f64; 2]> = serde_json::from_value(case["points"].clone()).unwrap();
    let options: TacticalOptions = serde_json::from_value(case["options"].clone()).unwrap();
    let ours = tactical::graphic(case["sidc"].as_str().unwrap(), &points, &options).unwrap();

    // A phase line: its points and its labels' places are its control points, no computation between
    assert_eq!(serde_json::to_value(ours).unwrap(), case["graphic"]);
}

#[test]
fn graphics_merged_keep_their_order() {
    let line = [[5.0, 45.0], [5.1, 45.02]];
    let named = TacticalOptions {
        name: Some("BLUE".to_owned()),
        ..TacticalOptions::default()
    };
    let boundary = tactical::graphic("GFGPGLB--------", &line, &TacticalOptions::default()).unwrap();
    let phase = tactical::graphic("GFGPGLP--------", &line, &named).unwrap();
    let axis = tactical::graphic("GFGPOLAGM------", &line, &named).unwrap();
    let merged = tactical::merge([boundary.clone(), phase.clone(), axis.clone()]);

    assert_eq!(merged.lines.features.len(), 3);
    assert_eq!(merged.lines.features[0], boundary.lines.features[0]);
    assert_eq!(merged.areas.features, axis.areas.features);
    assert_eq!(merged.labels.features.len(), 3);
    assert_eq!(merged.labels.features[..2], phase.labels.features[..]);
}
