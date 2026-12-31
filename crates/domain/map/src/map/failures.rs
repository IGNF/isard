//! What the map's layers could not load, told to who holds the map (the page's `error` event), and how often: a server
//! that is down fails every tile and every retry, and is told once.

use std::cell::RefCell;
use std::rc::Rc;

/// A failure of a layer
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failure<'a> {
    /// The layer's id (0: the relief)
    pub layer: u32,
    /// What failed, for a person
    pub message: &'a str,
    /// The URL that failed as the application gave it (a template, a tileset), empty without one
    pub url: &'a str,
}

/// What is called with each failure
type Listener = Rc<dyn Fn(Failure<'_>)>;

/// Where the layers of a map tell their failures: shared by the map and its layers, the listener set before or after
/// they are made
#[derive(Clone, Default)]
pub struct Failures(Rc<RefCell<Option<Listener>>>);

impl Failures {
    /// `listener` is told the failures from now on
    pub fn listen(&self, listener: Listener) {
        *self.0.borrow_mut() = Some(listener);
    }

    /// Tells a failure; false when nobody listens (a native application: the console is then the place for it)
    #[must_use]
    pub fn tell(&self, failure: Failure<'_>) -> bool {
        // Let go of before the call: the listener may set another
        let listener = self.0.borrow().clone();
        let Some(listener) = listener else {
            return false;
        };

        listener(failure);

        true
    }
}

/// Milliseconds at least between two outages told of one layer: a server that comes and goes is not told at each turn
const BETWEEN_OUTAGES_MS: f64 = 60_000.0;

/// The outage of a layer's source: from a first failure until something that had failed arrives
#[derive(Clone, Copy, Debug, Default)]
pub struct Outage {
    /// When the last one was told (ms)
    told_at: Option<f64>,
    over: bool,
}

impl Outage {
    /// Something failed at `now` (ms); whether to tell it: the first failure of an outage only
    pub fn failed(&mut self, now: f64) -> bool {
        let tell = self
            .told_at
            .is_none_or(|told| self.over && now - told >= BETWEEN_OUTAGES_MS);

        if tell {
            *self = Self {
                told_at: Some(now),
                over: false,
            };
        }

        tell
    }

    /// Something that had failed arrived: the next failure is another outage's
    pub fn recovered(&mut self) {
        self.over = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outage_is_told_once_whatever_fails_in_it() {
        let mut outage = Outage::default();

        assert!(outage.failed(0.0));
        assert!((1..600).all(|second| !outage.failed(f64::from(second) * 1000.0)));
    }

    #[test]
    fn another_outage_is_told_once_the_first_is_over_and_a_minute_past() {
        let mut outage = Outage::default();

        assert!(outage.failed(0.0));
        outage.recovered();
        assert!(!outage.failed(30_000.0), "a server that comes and goes");
        assert!(outage.failed(60_000.0));
        assert!(!outage.failed(200_000.0), "the second one, not over");
    }

    #[test]
    fn a_failure_goes_to_the_listener_set_after_the_layer_was_made() {
        let failures = Failures::default();
        let of_a_layer = failures.clone();
        let failure = Failure {
            layer: 3,
            message: "not found",
            url: "https://t/{z}/{x}/{y}.png",
        };
        let told = Rc::new(RefCell::new(Vec::new()));
        let kept = told.clone();

        assert!(!of_a_layer.tell(failure), "nobody listens");
        failures.listen(Rc::new(move |failure| {
            kept.borrow_mut().push((failure.layer, failure.message.to_owned()));
        }));
        assert!(of_a_layer.tell(failure));
        assert_eq!(*told.borrow(), [(3, "not found".to_owned())]);
    }
}
