//! The clock against a recording of isard's own answers, kept since (`tests/fixtures/clock.json`): each operation replayed, then its time, whether
//! it runs and whether the layers are notified compared with what was recorded

use isard_map::time::clock::{Clock, ClockOptions};
use serde_json::Value;

fn options(value: &Value) -> ClockOptions {
    let numbers = |v: &Value| {
        v.as_array()
            .map(|a| a.iter().map(|x| x.as_f64().unwrap()).collect::<Vec<_>>())
    };

    ClockOptions {
        speed: value["speed"].as_f64(),
        range: numbers(&value["range"]).map(|r| [r[0], r[1]]),
        looping: value["loop"].as_bool(),
        steps: numbers(&value["steps"]),
        hold: value["hold"].as_f64(),
    }
}

#[test]
fn each_scenario_runs_as_it_was_recorded() {
    let path = format!("{}/../../../tests/fixtures/clock.json", env!("CARGO_MANIFEST_DIR"));
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();

    for scenario in fixture["scenarios"].as_array().unwrap() {
        let name = scenario["name"].as_str().unwrap();
        let mut clock = Clock::new(0.0);

        for (i, op) in scenario["ops"].as_array().unwrap().iter().enumerate() {
            let now = op["now"].as_f64().unwrap_or(0.0);
            let notified = match op["op"].as_str().unwrap() {
                "create" => {
                    clock = Clock::new(op["time"].as_f64().unwrap());
                    false
                }
                "set" => {
                    clock.set(op["time"].as_f64().unwrap());
                    true
                }
                "configure" => {
                    clock.configure(options(&op["options"]["given"]));
                    false
                }
                "play" => {
                    clock.configure(options(&op["options"]));
                    clock.play(now)
                }
                "pause" => clock.pause(),
                // A frame the map does not draw is not given to the clock
                _ if op["due"] == false => false,
                _ => clock.advance(now),
            };
            let recorded = op["told"].as_u64().unwrap();

            assert_eq!(
                (clock.time(), clock.playing(), u64::from(notified)),
                (op["time"].as_f64().unwrap(), op["playing"].as_bool().unwrap(), recorded),
                "{name}, operation {i}: {op}"
            );
            if op["op"] == "configure" {
                let given = &op["options"];
                let range = clock.range().map(Vec::from);

                assert_eq!(clock.speed(), given["speed"].as_f64().unwrap(), "{name}, {i}");
                assert_eq!(clock.looping(), given["loop"].as_bool().unwrap(), "{name}, {i}");
                assert_eq!(clock.hold(), given["hold"].as_f64().unwrap(), "{name}, {i}");
                assert_eq!(
                    range,
                    given["range"]
                        .as_array()
                        .map(|r| r.iter().map(|x| x.as_f64().unwrap()).collect())
                );
                assert_eq!(
                    clock.steps(),
                    given["steps"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|x| x.as_f64().unwrap())
                        .collect::<Vec<_>>()
                );
            }
        }
    }
}
