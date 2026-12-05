// The weather slice (22) moves this test to the target and deletes it with the legacy weather crate.

//! The files' times read as ecCodes reads the GRIB2 messages and cftime the NetCDF coordinates
//! (`tests/fixtures/cf-dates.json`, written by `scripts/test/time-fixture.ts`): each grid's time, through the crate's
//! public API

use serde_json::Value;

#[test]
fn each_grid_s_time_is_the_one_ec_codes_and_cftime_read() {
    let path = format!("{}/../../../tests/fixtures/cf-dates.json", env!("CARGO_MANIFEST_DIR"));
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let data = format!("{}/data", env!("CARGO_MANIFEST_DIR"));
    let numbers = |v: &Value| {
        v.as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap())
            .collect::<Vec<_>>()
    };
    let times_of = |file: &str| {
        let grids = isard_weather::read(&std::fs::read(format!("{data}/{file}")).unwrap()).unwrap();

        grids.iter().map(|g| g.time.unwrap()).collect::<Vec<_>>()
    };

    for case in fixture["grib"].as_array().unwrap() {
        let file = case["file"].as_str().unwrap();

        assert_eq!(times_of(file), numbers(&case["times"]), "{file}");
    }
    for case in fixture["netcdf"].as_array().unwrap() {
        let file = case["file"].as_str().unwrap();
        let expected = numbers(&case["times"]);

        // A grid a variable and a time: each variable's at the file's times, in their order
        for read in times_of(file).chunks(expected.len()) {
            assert_eq!(read, expected, "{file}");
        }
    }
}
