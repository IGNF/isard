//! The map's time (`isard_map::time`) for the SDK: the functions declared for `bun run api`, which writes the SDK's
//! (`map/time.api.ts`); the clock a class the page drives (`map/clock.ts`), freed with its map

use isard_map::time::clock::{self, ClockOptions};
use isard_map::time::{steps, sun};
use wasm_bindgen::prelude::*;

/// Where the sun stands in the sky at a place and time
#[cfg(isard_api)]
#[api(record, module = "map")]
pub struct SunPosition {
    /// Degrees clockwise from north
    azimuth: f64,
    /// Degrees above the horizon
    altitude: f64,
}

/// The sun's azimuth (degrees clockwise from north) and altitude (degrees above the horizon) at a place and time
/// (the low-precision formulas of the Astronomical Almanac: within 0.05° from 1950 to 2050)
#[cfg_attr(isard_api, api(function, module = "map", returns = "SunPosition"))]
#[wasm_bindgen(js_name = sunPosition)]
#[must_use]
pub fn sun_position(time: f64, lon: f64, lat: f64) -> Vec<f64> {
    let sun = sun::position(time, lon, lat);

    // A record crosses as the numbers of its fields: the facade makes the object
    vec![sun.azimuth, sun.altitude]
}

/// How dark the night is under a sun at `altitude` (degrees): 0 by day, 1 at night, the twilight from 6° above the
/// horizon to 6° under it
#[cfg_attr(isard_api, api(function, module = "map"))]
#[wasm_bindgen(js_name = sunNight)]
#[must_use]
pub fn sun_night(altitude: f64) -> f64 {
    sun::night(altitude)
}

/// The step of a series (`steps`, sorted from the earliest) shown at `time`: the index of the last one at or before it,
/// of the first before them all; -1 for no steps
#[cfg_attr(isard_api, api(function, module = "map"))]
#[wasm_bindgen(js_name = stepAtOrBefore)]
#[must_use]
pub fn step_at_or_before(steps: &[f64], time: f64) -> i32 {
    steps::at_or_before(steps, time).map_or(-1, |i| i as i32)
}

/// The steps of a series (`steps`, sorted from the earliest) around `time`: the index of the one at or before it (the
/// first before them all) and of the one after it (-1 for none: after the last, before the first, or no steps)
#[cfg_attr(isard_api, api(function, module = "map"))]
#[wasm_bindgen(js_name = stepsAround)]
#[must_use]
pub fn steps_around(steps: &[f64], time: f64) -> Vec<i32> {
    let (before, after) = steps::around(steps, time);
    let index = |i: Option<usize>| i.map_or(-1, |i| i as i32);

    vec![index(before), index(after)]
}

/// The map's clock (`isard_map::time::clock::Clock`): its time in milliseconds since 1970, moved forward by the page's
/// frames (`advance`) while it runs. `free()` it with its map
#[wasm_bindgen]
pub struct Clock(clock::Clock);

#[wasm_bindgen]
impl Clock {
    /// A clock stopped at `time`
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new(time: f64) -> Self {
        Self(clock::Clock::new(time))
    }

    /// The time (milliseconds since 1970)
    #[must_use]
    pub fn time(&self) -> f64 {
        self.0.time()
    }

    /// Running
    #[must_use]
    pub fn playing(&self) -> bool {
        self.0.playing()
    }

    /// The map's milliseconds a millisecond of the page
    #[must_use]
    pub fn speed(&self) -> f64 {
        self.0.speed()
    }

    /// Whether it starts again at the end of its range
    #[must_use]
    pub fn looping(&self) -> bool {
        self.0.looping()
    }

    /// Milliseconds of the page each step is held
    #[must_use]
    pub fn hold(&self) -> f64 {
        self.0.hold()
    }

    /// Its range's start and end, empty without one
    #[must_use]
    pub fn range(&self) -> Vec<f64> {
        self.0.range().map(Vec::from).unwrap_or_default()
    }

    /// The times it steps through, sorted
    #[must_use]
    pub fn steps(&self) -> Vec<f64> {
        self.0.steps().to_vec()
    }

    /// Sets the time, held within the range when there is one
    pub fn set(&mut self, time: f64) {
        self.0.set(time);
    }

    /// Its speed, range (two times in either order), looping, steps or hold, each left as it is when undefined
    pub fn configure(
        &mut self,
        speed: Option<f64>,
        range: Option<Vec<f64>>,
        looping: Option<bool>,
        steps: Option<Vec<f64>>,
        hold: Option<f64>,
    ) {
        self.0.configure(ClockOptions {
            speed,
            range: range.filter(|r| r.len() == 2).map(|r| [r[0], r[1]]),
            looping,
            steps,
            hold,
        });
    }

    /// Runs from its time (from its range's start when past it), from the page's time `now` (ms). Whether the time or
    /// the running changed: the layers to tell
    pub fn play(&mut self, now: f64) -> bool {
        self.0.play(now)
    }

    /// Stops where it is. Whether it was running
    pub fn pause(&mut self) -> bool {
        self.0.pause()
    }

    /// A frame the map draws at `now` (the page's ms) while it runs. Whether the time or the running changed: the
    /// layers to tell
    pub fn advance(&mut self, now: f64) -> bool {
        self.0.advance(now)
    }
}
