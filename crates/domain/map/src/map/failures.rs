//! What the map's layers could not load, told to who holds the map (the page's `error` event), and how often: a server
//! that is down fails every tile and every retry, and is told once (`LayerFailures`, the one place of that rule).

use std::cell::{Cell, RefCell};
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
    fn tell(&self, failure: Failure<'_>) -> bool {
        // Let go of before the call: the listener may set another
        let listener = self.0.borrow().clone();
        let Some(listener) = listener else {
            return false;
        };

        listener(failure);

        true
    }
}

/// Milliseconds at least between two failures told of one layer
const BETWEEN_FAILURES_MS: f64 = 60_000.0;

/// The failures of one layer, told to who holds the map without repeating those of a server that is down: the first one
/// is told, then the next one only if something of the layer arrived since the last one told and at least a minute
/// passed. Whatever arrives counts, not only what had failed: a corrupt tile that never loads, or a tile the camera left,
/// does not silence the layer for good
#[derive(Default)]
pub struct LayerFailures {
    /// Where they are told, with the layer's id (0: the relief); none: only the console
    listened: Option<(Failures, u32)>,
    /// When the last one was told (ms)
    told_at: Cell<Option<f64>>,
    /// Whether something of the layer arrived since then
    arrived_since: Cell<bool>,
}

impl LayerFailures {
    /// The failures of layer `id` (0: the relief), told to `failures`
    #[must_use]
    pub fn new(failures: Failures, id: u32) -> Self {
        Self {
            listened: Some((failures, id)),
            ..Self::default()
        }
    }

    /// Something of the layer arrived
    pub fn arrived(&self) {
        self.arrived_since.set(true);
    }

    /// Forgets what was told: the next failure is a first one
    pub fn forget(&self) {
        self.told_at.set(None);
    }

    /// Something of the layer failed at `now` (ms): whether this failure is to be told, which it then counts as. For a
    /// caller that tells it itself (the page, which has the error); `tell` for the others
    #[must_use]
    pub fn is_to_tell(&self, now: f64) -> bool {
        let to_tell = self
            .told_at
            .get()
            .is_none_or(|told| self.arrived_since.get() && now - told >= BETWEEN_FAILURES_MS);

        if to_tell {
            self.told_at.set(Some(now));
            self.arrived_since.set(false);
        }

        to_tell
    }

    /// Something of the layer, at `url` as the application gave it (empty without one), failed at `now` (ms): told to
    /// who listens if it is to be told. True when it is and nobody listens: the caller then says it on the console
    #[must_use]
    pub fn tell(&self, now: f64, message: &str, url: &str) -> bool {
        if !self.is_to_tell(now) {
            return false;
        }

        let heard = self.listened.as_ref().is_some_and(|(failures, layer)| {
            failures.tell(Failure {
                layer: *layer,
                message,
                url,
            })
        });

        !heard
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_is_told_once_while_nothing_arrives() {
        let failures = LayerFailures::default();

        assert!(failures.is_to_tell(0.0));
        assert!((1..600).all(|second| !failures.is_to_tell(f64::from(second) * 1000.0)));
    }

    #[test]
    fn the_next_failure_is_told_once_something_arrived_and_a_minute_passed() {
        let failures = LayerFailures::default();

        assert!(failures.is_to_tell(0.0));
        failures.arrived();
        assert!(!failures.is_to_tell(30_000.0), "a server that comes and goes");
        assert!(failures.is_to_tell(60_000.0));
        assert!(!failures.is_to_tell(200_000.0), "nothing arrived since");
        failures.forget();
        assert!(failures.is_to_tell(200_001.0), "another server");
    }

    #[test]
    fn a_failure_goes_to_the_listener_set_after_the_layer_was_made_else_to_the_console() {
        let failures = Failures::default();
        let told = Rc::new(RefCell::new(Vec::new()));
        let kept = told.clone();
        let of_layer = |id| LayerFailures::new(failures.clone(), id);
        let (before, after) = (of_layer(2), of_layer(3));

        assert!(before.tell(0.0, "not found", "https://t"), "nobody listens");
        failures.listen(Rc::new(move |failure| {
            kept.borrow_mut()
                .push((failure.layer, failure.message.to_owned(), failure.url.to_owned()));
        }));
        assert!(!after.tell(0.0, "not found", "https://t"));
        assert!(!after.tell(1.0, "not found", "https://t"), "told already");
        assert_eq!(*told.borrow(), [(3, "not found".to_owned(), "https://t".to_owned())]);
    }
}
