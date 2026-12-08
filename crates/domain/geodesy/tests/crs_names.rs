//! The registry of CRS names against what the SDK's hand-written registry did (`tests/fixtures/crs-names.json`, a
//! characterization recorded on it before the SDK's CRSs were generated from `bindings/geodesy`): the forms of names,
//! a name registered over a built-in one, an unknown name. The SDK replays the same file
//! (`packages/typescript/test/geodesy/crs.test.ts`).

use isard_geodesy::crs::{Named, Registry, epsg_code};

/// A name's state as the fixture records it
fn state(registry: &Registry<()>, name: &str) -> serde_json::Value {
    serde_json::json!({
        "name": name,
        "code": epsg_code(name),
        "known": registry.get(name).is_some(),
        "builtIn": registry.built_in(name).is_some(),
        "geographic": registry.is_geographic(name),
        "areaOfUse": registry.area_of_use(name),
    })
}

#[test]
fn names_read_and_registered_as_recorded() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../../../../tests/fixtures/crs-names.json")).unwrap();
    let mut registry = Registry::<()>::default();

    for recorded in fixture["names"].as_array().unwrap() {
        assert_eq!(&state(&registry, recorded["name"].as_str().unwrap()), recorded);
    }
    for unknown in fixture["unknown"].as_array().unwrap() {
        assert_eq!(registry.get(unknown["name"].as_str().unwrap()), None);
    }
    for recorded in fixture["registered"].as_array().unwrap() {
        let mut recorded = recorded.clone();
        let fields = recorded.as_object_mut().unwrap();
        let register = fields.remove("register").unwrap();
        let found = fields.remove("found").unwrap();
        let name = recorded["name"].as_str().unwrap().to_owned();

        registry.register(register.as_str().unwrap(), Named::Application(()));
        assert_eq!(registry.get(&name) == Some(Named::Application(&())), found, "{name}");
        assert_eq!(state(&registry, &name), recorded, "{name}");
    }
}
