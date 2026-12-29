//! Technique · streaming: when a layer's streaming must be updated though nothing changes, and whether a frame was
//! asked for it. It does not ask for the frame, which the host does.

/// The time of the next update a layer's streaming needs though nothing changes (`Streaming::update`), and the time a
/// frame was asked for
#[derive(Default)]
pub struct NextUpdate {
    due: Option<f64>,
    asked: Option<f64>,
}

impl NextUpdate {
    /// Keeps the `due` time (ms) of the next update, None if none is needed. Returns the time to ask a frame for, once
    /// for each. While the camera is `moving`, its frames come anyway and nothing is returned. The first call where it is
    /// still returns what became due meanwhile, such as a retry after a failure
    pub fn set(&mut self, due: Option<f64>, moving: bool) -> Option<f64> {
        self.due = due;
        if moving {
            self.asked = None;

            return None;
        }
        if self.asked == due {
            return None;
        }
        self.asked = due;

        due
    }

    /// Whether another update is needed
    #[must_use]
    pub const fn is_needed(&self) -> bool {
        self.due.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_retry_due_since_a_move_is_asked_for_once_the_camera_is_still() {
        let mut next = NextUpdate::default();

        assert_eq!(next.set(Some(1000.0), true), None, "the move's frames come anyway");
        assert!(next.is_needed());
        assert_eq!(next.set(Some(1000.0), false), Some(1000.0));
        assert_eq!(next.set(Some(1000.0), false), None, "asked for once");
        assert_eq!(next.set(Some(2000.0), false), Some(2000.0));
        assert_eq!(next.set(None, false), None);
        assert!(!next.is_needed());
    }
}
