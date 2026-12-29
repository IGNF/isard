//! The map's clock (`GeoMap.setTime`, `play`): the time the layers that follow it show, set by hand or running at a
//! speed over a range, or, given its steps (a series of irregular dates), from one to the next, each held a while.
//!
//! It never asks for a frame: whoever draws the map (the page's `requestAnimationFrame`, the native app's loop) calls
//! `advance` with the frame's time while it runs, and notifies the layers when it returns that the time changed.

use super::steps;

/// How the clock runs, each left as it was when not given (`GeoMap.play`, `setClock`)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClockOptions {
    /// The map's milliseconds a millisecond of the frames: 3600 an hour a second; below 0 it runs backwards, looping
    /// or stopping at the range's start (its steps, without a speed, go forwards)
    pub speed: Option<f64>,
    /// The times it runs between, and the times `set` is held within, in either order
    pub range: Option<[f64; 2]>,
    /// At the end of the range, it starts again from its start rather than stopping (backwards, from its end)
    pub looping: Option<bool>,
    /// Times it steps through one after the other, each held `hold` milliseconds, in place of running at its speed;
    /// its range from the first to the last unless one is given; empty, it runs at its speed again
    pub steps: Option<Vec<f64>>,
    /// Milliseconds of the frames each step is held (ignored unless above 0)
    pub hold: Option<f64>,
}

/// The map's clock: its time in milliseconds since 1970 (UTC)
#[derive(Clone, Debug, PartialEq)]
pub struct Clock {
    time: f64,
    speed: f64,
    range: Option<[f64; 2]>,
    looping: bool,
    /// The times it steps through, sorted; none running at its speed
    steps: Vec<f64>,
    hold: f64,
    /// Its range set from its steps (let go of with them), not given
    range_of_steps: bool,
    /// The frame's time the step shown was reached (ms)
    reached: f64,
    /// The frame's time of the last advance (ms)
    last: f64,
    playing: bool,
}

impl Clock {
    /// A clock stopped at `time`, at speed 1, looping, without range or steps, each step held 1.5 s
    #[must_use]
    pub fn new(time: f64) -> Self {
        Self {
            time,
            speed: 1.0,
            range: None,
            looping: true,
            steps: Vec::new(),
            hold: 1500.0,
            range_of_steps: false,
            reached: 0.0,
            last: 0.0,
            playing: false,
        }
    }

    /// The time (milliseconds since 1970)
    #[must_use]
    pub fn time(&self) -> f64 {
        self.time
    }

    /// Running
    #[must_use]
    pub fn playing(&self) -> bool {
        self.playing
    }

    /// The map's milliseconds a millisecond of the frames
    #[must_use]
    pub fn speed(&self) -> f64 {
        self.speed
    }

    /// The times it runs between, when it has a range
    #[must_use]
    pub fn range(&self) -> Option<[f64; 2]> {
        self.range
    }

    /// Whether it starts again at the end of its range
    #[must_use]
    pub fn looping(&self) -> bool {
        self.looping
    }

    /// The times it steps through, sorted
    #[must_use]
    pub fn steps(&self) -> &[f64] {
        &self.steps
    }

    /// Milliseconds each step is held
    #[must_use]
    pub fn hold(&self) -> f64 {
        self.hold
    }

    /// Sets the time, held within the range when there is one
    pub fn set(&mut self, time: f64) {
        self.time = match self.range {
            // Not `clamp`, which panics on a NaN bound: its message's formatting would weigh a fifth of the module
            Some([start, end]) => time.max(start).min(end),
            None => time,
        };
    }

    /// Its speed, range, looping, steps or hold, running or not; the time left as it is
    pub fn configure(&mut self, options: ClockOptions) {
        let ClockOptions {
            speed,
            range,
            looping,
            steps,
            hold,
        } = options;

        if let Some(speed) = speed {
            self.speed = speed;
        }
        if let Some(mut steps) = steps {
            steps.sort_unstable_by(f64::total_cmp);
            // From the first to the last unless a range is given; none again once the steps that set it are gone
            match (steps.first(), steps.last()) {
                (Some(&first), Some(&last)) if range.is_none() => {
                    self.range = Some([first, last]);
                    self.range_of_steps = true;
                }
                _ if range.is_none() && self.range_of_steps => {
                    self.range = None;
                    self.range_of_steps = false;
                }
                _ => {}
            }
            self.steps = steps;
        }
        if let Some([a, b]) = range {
            self.range = Some([a.min(b), a.max(b)]);
            self.range_of_steps = false;
        }
        if let Some(looping) = looping {
            self.looping = looping;
        }
        if let Some(hold) = hold.filter(|&hold| hold > 0.0) {
            self.hold = hold;
        }
    }

    /// Whether it runs backwards: at its speed, steps going forwards only
    fn backwards(&self) -> bool {
        self.speed < 0.0 && self.steps.is_empty()
    }

    /// Runs from its time (from the range's start when it is past the range, from its end backwards) from the frame's
    /// time `now` (its options set before by `configure`). Whether the time or the running changed: the layers are then
    /// to be notified
    pub fn play(&mut self, now: f64) -> bool {
        let from = self.range.and_then(|[start, end]| {
            if self.backwards() {
                (self.time <= start || self.time > end).then_some(end)
            } else {
                (self.time < start || self.time >= end).then_some(start)
            }
        });

        if let Some(from) = from {
            self.set(from);
        }
        if self.playing {
            return from.is_some();
        }
        self.last = now;
        self.reached = now;
        self.playing = true;

        true
    }

    /// Stops where it is. Whether it was running: the layers are then to be notified
    pub fn pause(&mut self) -> bool {
        std::mem::replace(&mut self.playing, false)
    }

    /// A frame drawn at `now` (ms) while it runs: the time moved on by the frames' time since the last one at its speed
    /// (looping or stopping at the range's end, or at its start backwards), or to the next step once the
    /// one shown has been held long enough (the first again past the last, or stopped there without looping). Whether
    /// the time or the running changed: the layers are then to be notified. A frame the map does not draw is not given:
    /// the time runs on from the last one
    pub fn advance(&mut self, now: f64) -> bool {
        if !self.playing {
            return false;
        }
        if !self.steps.is_empty() {
            return self.step_through(now);
        }

        let elapsed = (now - self.last) * self.speed;
        let mut next = self.time + elapsed;

        self.last = now;
        if let Some([start, end]) = self.range {
            let backwards = self.backwards();
            let past = if backwards { next <= start } else { next >= end };

            if past {
                if !self.looping {
                    self.playing = false;
                    self.set(if backwards { start } else { end });

                    return true;
                }

                let length = (end - start).max(1.0);

                next = if backwards {
                    end - (end - next) % length
                } else {
                    start + (next - start) % length
                };
            }
        }
        self.set(next);

        true
    }

    /// A frame given steps: the next step once the one shown has been held long enough
    fn step_through(&mut self, now: f64) -> bool {
        self.last = now;
        if now - self.reached < self.hold {
            return false;
        }

        // The steps within the range, when one narrower is given: past its end, its first again
        let within: Vec<f64> = match self.range {
            Some([start, end]) => self
                .steps
                .iter()
                .copied()
                .filter(|t| (start..=end).contains(t))
                .collect(),
            None => self.steps.clone(),
        };
        let next = steps::next_after(&within, self.time).map(|i| within[i]);

        if next.is_none() && !self.looping {
            self.playing = false;

            return true;
        }
        self.reached = now;
        self.set(next.or(within.first().copied()).unwrap_or(self.time));

        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_is_held_within_the_range_given_in_either_order() {
        let mut clock = Clock::new(0.0);

        clock.configure(ClockOptions {
            range: Some([50.0, 10.0]),
            ..ClockOptions::default()
        });
        clock.set(99.0);
        assert!((clock.time() - 50.0).abs() < f64::EPSILON);
        clock.set(-1.0);
        assert!((clock.time() - 10.0).abs() < f64::EPSILON);
    }

    #[test]
    fn running_backwards_loops_from_the_end_or_stops_at_the_start() {
        let mut clock = Clock::new(30.0);

        clock.configure(ClockOptions {
            speed: Some(-1.0),
            range: Some([0.0, 100.0]),
            ..ClockOptions::default()
        });
        clock.play(1000.0);
        clock.advance(1020.0);
        assert!((clock.time() - 10.0).abs() < 1e-9);
        // 40 ms further: past the start by 30, so 30 before the end
        clock.advance(1060.0);
        assert!((clock.time() - 70.0).abs() < 1e-9);

        clock.configure(ClockOptions {
            looping: Some(false),
            ..ClockOptions::default()
        });
        assert!(clock.advance(1160.0));
        assert!(clock.time().abs() < 1e-9 && !clock.playing());
        // Played again from the start, it runs down from the end
        clock.play(2000.0);
        assert!((clock.time() - 100.0).abs() < 1e-9);
    }

    #[test]
    fn running_loops_over_its_range_at_its_speed() {
        let mut clock = Clock::new(0.0);

        clock.configure(ClockOptions {
            speed: Some(1000.0),
            range: Some([0.0, 100_000.0]),
            ..ClockOptions::default()
        });
        assert!(clock.play(1000.0));
        assert!(clock.advance(1016.0));
        assert!((clock.time() - 16_000.0).abs() < 1e-9);
        assert!(clock.advance(1116.0));
        assert!((clock.time() - 16_000.0).abs() < 1e-9);
        assert!(clock.pause());
        assert!(!clock.advance(1200.0));
    }
}
