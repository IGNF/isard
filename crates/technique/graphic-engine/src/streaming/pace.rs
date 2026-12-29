//! Technique · streaming: the pace of the requests to a server that fails, that asks for fewer, or that allows only
//! so many a second. It does not choose which nodes are asked for.

use super::Streaming;

/// The pause before a node that failed is asked for again (ms), doubled at each failure in a row up to
/// `RETRY_MAX_MS`. The download of a vector tile already asks again twice after an error status (`isard-layers`'
/// `xyz::download`) before the tile fails
pub const RETRY_FIRST_MS: f64 = 1_000.0;

/// The longest pause before a node that failed is asked again (ms)
pub const RETRY_MAX_MS: f64 = 30_000.0;

/// The pause before what has failed `failures` times before, and again now, is asked again (ms)
#[must_use]
pub fn retry_pause(failures: u32) -> f64 {
    (RETRY_FIRST_MS * 2f64.powi(failures.min(16) as i32)).min(RETRY_MAX_MS)
}

/// How long a source whose server asked for fewer requests (429, 503) asks for none (ms), before it tries half as
/// many (`Streaming::throttled`)
pub const THROTTLE_PAUSE_MS: f64 = 1000.0;

/// Requests in flight a throttled source keeps at least
pub const THROTTLED_REQUESTS: usize = 2;

/// The pace kept to with a server that asked for fewer requests (`Streaming::throttled`)
#[derive(Clone, Debug)]
pub(super) struct Throttle {
    /// Requests in flight at most
    pub(super) limit: usize,
    /// No request before this time (ms)
    pub(super) paused_until: f64,
}

/// The requests a second allowed, as a bucket holding one token at most (`Policy::requests_per_second`)
#[derive(Clone, Debug)]
pub(super) struct TokenBucket {
    /// Tokens held at the time `at`. A request takes one
    pub(super) held: f64,
    /// When they were counted (ms)
    pub(super) at: f64,
}

impl<C> Streaming<C> {
    /// The server of the content of `node` asked for fewer requests (429, 503) at `now` (ms), and the node failed
    /// (`failed`).
    ///
    /// With `Policy::throttle`, the source's requests in flight are halved, down to `THROTTLED_REQUESTS`, and none is
    /// asked for during `THROTTLE_PAUSE_MS`. The refusals that arrive during the pause answer requests sent before
    /// it, and halve nothing more. One more request is allowed at each content loaded after, so that the limit
    /// doubles in a round trip until the server refuses again
    pub fn throttled(&mut self, node: u32, now: f64) {
        let in_flight = self.in_flight;

        self.failed(node, now);
        if !self.policy.throttle {
            return;
        }

        if now >= self.throttle.paused_until {
            self.throttle = Throttle {
                limit: (self.throttle.limit.min(in_flight) / 2).max(THROTTLED_REQUESTS),
                paused_until: now + THROTTLE_PAUSE_MS,
            };
        }
    }

    /// Takes a request's token at `now` (ms) when the rate allows one (`Policy::requests_per_second`). Otherwise,
    /// returns the time the next one is there (ms). One token is held at most, so that no second holds more than the
    /// rate and one
    pub(super) fn take_token(&mut self, now: f64) -> Result<(), f64> {
        let rate = self.policy.requests_per_second;

        if !rate.is_finite() {
            return Ok(());
        }

        let elapsed = (now - self.tokens.at).max(0.0) / 1000.0;
        let held = (self.tokens.held + elapsed * rate).min(1.0);

        self.tokens = TokenBucket { held, at: now };
        if held < 1.0 {
            return Err(now + (1.0 - held) / rate * 1000.0);
        }
        self.tokens.held -= 1.0;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::streaming::Motion;
    use crate::streaming::fixtures::{Quadtree, Wants, asked, streaming};

    #[test]
    fn a_failed_tile_is_asked_again_after_a_pause_doubled_at_each_failure() {
        let mut s = streaming();
        let source = Quadtree { deepest: 2 };
        let view = Wants(vec![(1, 1, 1)]);

        s.update(&source, &view, Motion::ARRIVED, 0.0);

        let node = s.take_work().load[0].node;

        s.failed(node, 100.0);
        assert_eq!(
            s.update(&source, &view, Motion::STILL, 101.0),
            Some(100.0 + RETRY_FIRST_MS)
        );
        assert_eq!(s.take_work().load, []);
        s.update(&source, &view, Motion::STILL, 100.0 + RETRY_FIRST_MS);
        assert_eq!(s.take_work().load.len(), 1);
        s.failed(node, 1000.0);
        assert_eq!(
            s.update(&source, &view, Motion::STILL, 1001.0),
            Some(1000.0 + 2.0 * RETRY_FIRST_MS)
        );

        // A content no request waits for: refused
        assert!(s.loaded(node, (), 1).is_err());
    }

    #[test]
    fn a_throttled_source_halves_its_requests_and_pauses() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };
        let view = Wants((0..16).map(|x| (4, x, 0)).collect());

        s.policy.throttle = true;
        s.update(&source, &view, Motion::ARRIVED, 0.0);

        let loads = s.take_work().load;

        assert_eq!(loads.len(), 16);
        s.throttled(loads[0].node, 10.0);
        assert_eq!(
            s.update(&source, &view, Motion::STILL, 11.0),
            Some(10.0 + THROTTLE_PAUSE_MS)
        );
        assert_eq!(s.take_work().load, []);
        // Half of the 16 in flight, once: the other refusals of the burst answer requests sent before
        assert_eq!(s.throttle.limit, 8);
        s.throttled(loads[1].node, 12.0);
        s.throttled(loads[2].node, 13.0);
        assert_eq!(s.throttle.limit, 8);

        // 13 in flight, the source takes 8: nothing more until some come back
        s.update(&source, &view, Motion::STILL, 10.0 + RETRY_FIRST_MS);
        assert_eq!(s.take_work().load, []);

        // One more at each content loaded
        for load in &loads[3..6] {
            s.loaded(load.node, (), 1).expect("waited for");
        }
        assert_eq!(s.throttle.limit, 11);

        // Refused again after the pause: halved again, from the 10 in flight
        s.throttled(loads[6].node, 14.0 + THROTTLE_PAUSE_MS);
        assert_eq!(s.throttle.limit, 5);
    }

    #[test]
    fn requests_are_held_to_their_rate_one_at_a_time() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };
        let view = Wants((0..16).map(|i| (4, i, 0)).collect());

        s.policy.requests_per_second = 4.0;

        // One at once; the next due once its token is back, a quarter of a second later
        let wake = s.update(&source, &view, Motion::ARRIVED, 1000.0);

        assert_eq!(asked(&mut s), [(4, 0, 0)]);
        assert_eq!(wake, Some(1250.0));
        s.update(&source, &view, Motion::STILL, 1100.0);
        assert_eq!(asked(&mut s), []);
        s.update(&source, &view, Motion::STILL, 1250.0);
        assert_eq!(asked(&mut s), [(4, 1, 0)]);

        // Idle a while, still one at once: no burst past the rate
        s.update(&source, &view, Motion::STILL, 9000.0);
        assert_eq!(asked(&mut s).len(), 1);

        // No limit by default
        let mut s = streaming();

        s.update(&source, &view, Motion::ARRIVED, 0.0);
        assert_eq!(asked(&mut s).len(), 16);
    }
}
