//! The dates against their references: CF times and civil dates as ecCodes, cftime, UDUNITS and Python read them
//! (`tests/fixtures/cf-dates.json`), the dates of features' properties as `Date.parse` reads them
//! (`tests/fixtures/dates.json`); both written by `scripts/test/time-fixture.ts`

use isard_map::time::dates::{civil, millis, of_property, units};
use serde_json::Value;

fn fixture(name: &str) -> Value {
    let path = format!("{}/../../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));

    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn numbers(value: &Value) -> Vec<f64> {
    value.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect()
}

#[test]
fn cf_units_read_as_cftime_and_udunits_read_them() {
    let fixture = fixture("cf-dates.json");
    let tolerance = fixture["tolerances"]["milliseconds"].as_f64().unwrap();

    for case in fixture["units"].as_array().unwrap() {
        let text = case["units"].as_str().unwrap();
        let (unit, epoch) = units(text).unwrap_or_else(|| panic!("{text} not read"));

        for (value, time) in numbers(&case["values"]).into_iter().zip(numbers(&case["times"])) {
            assert!((epoch + value * unit - time).abs() <= tolerance, "{value} {text}");
        }
    }
    for text in fixture["notUnits"].as_array().unwrap() {
        assert_eq!(units(text.as_str().unwrap()), None, "{text}");
    }
}

#[test]
fn civil_dates_count_as_python_counts_them() {
    for case in fixture("cf-dates.json")["civil"].as_array().unwrap() {
        let date = numbers(&case["date"]);
        let expected = case["millis"].as_f64().unwrap();
        let (year, month, day) = (date[0] as i64, date[1] as u32, date[2] as u32);

        assert!((millis(year, month, day, date[3]) - expected).abs() < 1e-3, "{date:?}");
        assert_eq!(civil(expected), (year, month, day, date[3]), "{date:?}");
    }
}

#[test]
fn the_dates_of_properties_read_as_date_parse_reads_them_but_for_the_differences_kept() {
    for case in fixture("dates.json")["dates"].as_array().unwrap() {
        let value = &case["value"];
        let expected = case.get("isard").unwrap_or(&case["millis"]);

        assert_eq!(
            of_property(value.as_f64(), value.as_str()),
            expected.as_f64(),
            "{value}"
        );
    }
}
