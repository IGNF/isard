//! Technique · streaming: which contents are asked for at an update, in what order, how many at once, and which
//! requests are cancelled. It does not make the requests, which are the engine's work (`Work`).

use super::Streaming;
use super::work::Load;
use crate::spatial::HAS_CONTENT;

/// While the view moves, a node is asked for once it has been wanted this long (ms), so that the tiles a pan or a
/// flight only passes over are never downloaded. At a still view, a node is asked for at once. This is isard's own
/// rule. Cesium's `Cesium3DTileset.foveatedTimeDelay` has the same value (0.2 s) for another one. It defers the tiles
/// off the screen's center until the camera has stopped that long, and only those that add to their parent, or all of
/// them with `skipLevelOfDetail`, which is off by default
pub const REQUEST_AFTER_MS: f64 = 200.0;

/// A request no longer wanted is cancelled once it has stayed unwanted this long (ms). A node at the edge of the
/// view, wanted and unwanted from frame to frame, thus keeps its download. Meanwhile, the request of a node out of
/// view holds one of the `MAX_REQUESTS` places.
///
/// Cesium has no such delay. Its `cancelOutOfViewRequests` (`Cesium3DTileset.js`, 1.148.1) cancels a request as soon
/// as a frame does not touch its tile. deck.gl (`_pruneRequests`, `tileset-2d.ts`, 10.0.0) cancels unwanted requests
/// only past `maxRequests`. The value remains a choice between the two
pub const CANCEL_AFTER_MS: f64 = 250.0;

/// Requests in flight at most. The others wait for a turn, in the order the view wants them. Cesium's
/// `RequestScheduler.maximumRequests` is 50, with 18 for each server (`RequestScheduler.js`, 1.148.1). 64 keeps the
/// first tiles of a tilted city view all asked for at once
pub const MAX_REQUESTS: usize = 64;

/// How many of the first requests in the view's order are urgent, which the host downloads at a high priority. They
/// are the tiles nearest the screen's center. With more of them, none would come before the others.
///
/// At 1920 by 1080 CSS pixels, the first four are 83 % of the raster tiles that meet the square of 256 pixels at the
/// center, and 77 % at a pitch of 60 degrees (`crates/domain/layers/tests/streaming_constants.rs`). The value remains
/// a choice. MapLibre has no such count, and loads every image at a high priority (`fetchPriority`,
/// `image_request.ts`, 6.23.1)
pub const URGENT_REQUESTS: usize = 4;

/// How a node is asked for (`Streaming::ask`)
#[derive(Clone, Copy)]
struct Asking {
    /// Whether the host asks for it before the others (`Load::urgent`)
    urgent: bool,
    /// Whether it must have been wanted for `REQUEST_AFTER_MS`
    delayed: bool,
}

impl Asking {
    /// At once, before the others
    const URGENT: Self = Self {
        urgent: true,
        delayed: false,
    };
    /// At once, in its turn
    const IN_TURN: Self = Self {
        urgent: false,
        delayed: false,
    };
}

/// A plan of requests under way (`Streaming::plan_requests`)
pub(super) struct Plan {
    /// Requests in flight at most
    pub(super) limit: usize,
    /// When the next request waiting is due
    pub(super) wake: Option<f64>,
    /// Requests in flight that refresh a content held, which need no room. They are counted once the contents reach
    /// `Policy::max_contents`
    pub(super) refreshing: Option<usize>,
    /// The contents that may be let go to make room, listed the first time one is needed. The most recently drawn come
    /// first, and they are taken from the end
    pub(super) room: Option<Vec<(u64, u32)>>,
}

impl<C> Streaming<C> {
    /// Cancels at `now` the requests unwanted for `CANCEL_AFTER_MS`, and returns the time the next one is due.
    ///
    /// With `Policy::cover_levels`, the request of an ancestor of a wanted node stays, since its content will stand
    /// in. This is isard's own rule. MapLibre keeps a parent still loading only when
    /// `cancelPendingTileRequestsWhileZooming` is false, and it is true by default, or when the tile below it failed
    pub(super) fn cancel_unwanted(&mut self, now: f64) -> Option<f64> {
        let mut wake = None;
        let mut asked = std::mem::take(&mut self.asked);
        let (covering, updates) = (self.policy.cover_levels > 0, self.updates);

        // The requests answered, failed or cancelled leave the list
        asked.retain(|&node| {
            let state = &mut self.nodes[node as usize];

            if state.requested.is_none() {
                return false;
            }
            // An ancestor of a node still loading will stand in for it once there
            if state.wanted_since.is_some() || (covering && state.awaited == updates) {
                state.unwanted_since = None;

                return true;
            }

            let since = *state.unwanted_since.get_or_insert(now);

            if now - since < CANCEL_AFTER_MS {
                wake = earliest(wake, Some(since + CANCEL_AFTER_MS));

                return true;
            }

            state.requested = None;
            state.unwanted_since = None;
            self.in_flight -= 1;
            self.work.cancel.push(node);

            false
        });
        self.asked = asked;

        wake
    }

    /// Asks for the nodes that need their content, the most wanted first, and returns the time the next one waiting
    /// is due.
    ///
    /// The order is the coarse nodes that will stand in (`plan_covers`), the wanted ones (`ask_wanted`), those kept
    /// (`Streaming::keep`), those explored (`Streaming::explore`), then the siblings out of view (`ask_siblings`). It
    /// stops when nothing more can be asked for. That is with `max_requests` in flight, or fewer while the server
    /// throttles, or with `Policy::max_contents` held and asked for and every content drawn
    pub(super) fn plan_requests(&mut self, moving: bool, now: f64) -> Option<f64> {
        self.plan_covers(now);
        if now < self.throttle.paused_until {
            return Some(self.throttle.paused_until);
        }

        let mut plan = Plan {
            limit: self.max_requests.min(self.throttle.limit),
            wake: None,
            refreshing: None,
            room: None,
        };
        // In a flight, the levels flown through are skipped, and only the covers and the destination load
        let flying = self.flying && self.policy.skip_flown_levels && !self.kept.is_empty();
        // Each list is read by index, and asking changes none of them
        let room_left = (0..self.covers.len()).all(|i| self.ask(self.covers[i], Asking::URGENT, now, &mut plan))
            && self.ask_wanted(flying, moving, now, &mut plan)
            && (0..self.kept.len()).all(|i| self.ask(self.kept[i], Asking::IN_TURN, now, &mut plan))
            && (0..self.explored.len()).all(|i| self.ask(self.explored[i], Asking::IN_TURN, now, &mut plan));

        // The siblings are asked for once no node of the view waits for its turn, and never in a flight
        if room_left && !flying && plan.wake.is_none() {
            self.ask_siblings(now, &mut plan);
        }

        plan.wake
    }

    /// Asks for the wanted nodes in the view's order, those refined on the way among them (`Policy::ask_refined`).
    /// While the view moves, a node must have been wanted for `REQUEST_AFTER_MS`. When `flying`, only the nodes that
    /// nothing covers and that are too coarse to have a cover are asked for. Returns false when nothing more can be
    /// asked for
    fn ask_wanted(&mut self, flying: bool, moving: bool, now: f64, plan: &mut Plan) -> bool {
        let refined_too = !self.asks.is_empty();
        let count = if refined_too {
            self.asks.len()
        } else {
            self.wanted.len()
        };

        for rank in 0..count {
            let node = if refined_too {
                self.asks[rank]
            } else {
                self.wanted[rank]
            };

            if flying && (self.covered(node) || self.ancestor_up(node, self.policy.cover_levels, now).is_some()) {
                continue;
            }

            let asking = Asking {
                urgent: rank < URGENT_REQUESTS || flying,
                delayed: moving && !flying,
            };

            if !self.ask(node, asking, now, plan) {
                return false;
            }
        }

        true
    }

    /// Asks for the siblings out of view, with `Policy::siblings` of them in flight at most, while the engine's
    /// memory has room
    fn ask_siblings(&mut self, now: f64, plan: &mut Plan) {
        if self.policy.siblings == 0 || !self.siblings_room {
            return;
        }

        let mut in_flight = self
            .siblings
            .iter()
            .filter(|&&node| self.nodes[node as usize].requested.is_some())
            .count();

        for i in 0..self.siblings.len() {
            let node = self.siblings[i];

            if in_flight >= self.policy.siblings {
                return;
            }
            if !self.wants_content(node) {
                continue;
            }
            if !self.ask(node, Asking::IN_TURN, now, plan) {
                return;
            }
            in_flight += usize::from(self.nodes[node as usize].requested.is_some());
        }
    }

    /// Asks for `node` if it needs its content and its time has come, once room is made for it within
    /// `Policy::max_contents`. Returns false when this plan can ask for nothing more, the requests or the contents
    /// being at their most
    fn ask(&mut self, node: u32, asking: Asking, now: f64, plan: &mut Plan) -> bool {
        if self.in_flight >= plan.limit {
            self.capped = true;
            return false;
        }
        if !self.wants_content(node) {
            return true;
        }

        let state = &self.nodes[node as usize];
        let due = if asking.delayed {
            state.wanted_since.map_or(now, |since| since + REQUEST_AFTER_MS)
        } else {
            now
        }
        .max(state.retry_at);

        if due > now {
            plan.wake = earliest(plan.wake, Some(due));
            return true;
        }

        // The new content of a node out of date takes the place of the old one, and needs no room
        let refreshed = self.tree.content(node).is_some();

        if !refreshed && self.full(plan) && !self.make_room(&mut plan.room) {
            return false;
        }
        // Last, so that a request not made spends nothing of the rate
        if let Err(next) = self.take_token(now) {
            plan.wake = earliest(plan.wake, Some(next));
            return false;
        }
        if let Some(refreshing) = plan.refreshing.as_mut().filter(|_| refreshed) {
            *refreshing += 1;
        }

        self.nodes[node as usize].requested = Some(now);
        self.in_flight += 1;
        self.asked.push(node);
        self.work.load.push(Load {
            node,
            key: self.tree.key(node),
            urgent: asking.urgent,
        });

        true
    }

    /// Whether the contents held and asked for, the refreshes aside, are at `Policy::max_contents`. The refreshes in
    /// flight are counted the first time the contents reach it
    fn full(&self, plan: &mut Plan) -> bool {
        let used = self.contents + self.in_flight;

        if used < self.policy.max_contents {
            return false;
        }

        let refreshing = *plan.refreshing.get_or_insert_with(|| {
            self.asked
                .iter()
                .filter(|&&node| self.nodes[node as usize].requested.is_some() && self.tree.content(node).is_some())
                .count()
        });

        used - refreshing >= self.policy.max_contents
    }

    /// Whether `node` has a content to ask for now. It has one to load that is not held or is out of date, that is
    /// not in flight, and that its source did not say is missing
    fn wants_content(&self, node: u32) -> bool {
        let state = &self.nodes[node as usize];

        self.tree.has(node, HAS_CONTENT)
            && !state.absent
            && state.requested.is_none()
            && (self.tree.content(node).is_none() || state.stale)
    }
}

/// The earlier of two times, either of them missing
pub(super) fn earliest(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        _ => a.or(b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::streaming::fixtures::{Quadtree, Wants, asked, load_all, node_of, streaming, tile, tiles};
    use crate::streaming::{COVER_LEVELS, Motion, Policy, SIBLINGS};

    #[test]
    fn while_the_view_moves_a_tile_is_asked_for_once_wanted_long_enough_and_cancelled_once_left() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };
        let here = Wants(vec![(3, 1, 1)]);
        let there = Wants(vec![(3, 5, 5)]);

        // Passed over: not asked yet
        assert_eq!(s.update(&source, &here, Motion::MOVING, 0.0), Some(REQUEST_AFTER_MS));
        assert_eq!(s.take_work().load, []);
        s.update(&source, &here, Motion::MOVING, REQUEST_AFTER_MS);
        assert_eq!(s.take_work().load.len(), 1);

        // Left: cancelled after its grace, not before
        let left = REQUEST_AFTER_MS + 10.0;

        assert_eq!(
            s.update(&source, &there, Motion::MOVING, left),
            Some(left + REQUEST_AFTER_MS)
        );
        assert_eq!(s.take_work().cancel, [0u32; 0]);
        s.update(
            &source,
            &there,
            Motion {
                changed: false,
                moving: true,
            },
            left + CANCEL_AFTER_MS,
        );
        assert_eq!(s.take_work().cancel.len(), 1);
        assert_eq!(s.in_flight(), 1);
    }

    #[test]
    fn a_tile_wanted_again_within_the_grace_keeps_its_download() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };
        let [here, there] = [(3, 1, 1), (3, 5, 5)].map(|tile| Wants(vec![tile]));

        s.update(&source, &here, Motion::ARRIVED, 0.0);
        s.update(&source, &there, Motion::ARRIVED, 10.0);
        s.update(&source, &here, Motion::ARRIVED, 10.0 + CANCEL_AFTER_MS - 1.0);

        let work = s.take_work();

        assert_eq!(work.cancel, [0u32; 0]);
        assert_eq!(
            work.load.iter().map(|l| tile(l.key)).collect::<Vec<_>>(),
            [(3, 1, 1), (3, 5, 5)]
        );
    }

    #[test]
    fn answers_all_come_after_an_update_call_for_the_one_that_asks_the_rest() {
        let mut s = streaming();
        let source = Quadtree { deepest: 2 };
        let view = Wants(vec![(1, 0, 0), (1, 1, 0), (1, 1, 1)]);

        s.max_requests = 2;
        s.update(&source, &view, Motion::ARRIVED, 0.0);

        let asked = s.take_work().load;

        assert_eq!(asked.len(), 2);
        assert!(!s.needs_update(), "both still in flight");
        for load in asked {
            s.loaded(load.node, (), 1).expect("asked for");
        }
        assert!(s.needs_update(), "the third held back, nothing in flight");
        s.update(&source, &view, Motion::STILL, 16.0);

        let last = s.take_work().load[0].node;

        assert!(!s.needs_update());
        s.failed(last, 20.0);
        assert!(s.needs_update(), "its retry's time not given yet");
        s.update(&source, &view, Motion::STILL, 32.0);
        assert!(!s.needs_update());
    }

    #[test]
    fn a_capped_tree_asks_only_what_it_can_hold_letting_go_of_what_is_not_drawn() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };

        s.policy.max_contents = 3;
        s.update(&source, &Wants(vec![(2, 0, 0), (2, 1, 0)]), Motion::ARRIVED, 0.0);
        assert_eq!(load_all(&mut s, 1).len(), 2);

        // Four wanted, two held and drawn: room for one; the other waits
        let four = Wants(vec![(2, 0, 0), (2, 1, 0), (2, 2, 0), (2, 3, 0)]);

        s.update(&source, &four, Motion::ARRIVED, 1.0);
        assert_eq!(load_all(&mut s, 1).len(), 1);
        s.update(&source, &four, Motion::STILL, 2.0);
        assert_eq!(s.take_work().load, []);

        // Elsewhere: the least recently drawn let go to make room
        s.update(&source, &Wants(vec![(2, 3, 3)]), Motion::ARRIVED, 3.0);

        let work = s.take_work();

        assert_eq!(work.load.len(), 1);
        assert_eq!(work.unload.len(), 1);
        assert_eq!(s.counts(3.0).held, 2);
    }

    #[test]
    fn a_refresh_takes_its_old_contents_place_in_a_full_capped_tree() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };
        let two = Wants(vec![(2, 0, 0), (2, 1, 0)]);

        s.policy.max_contents = 2;
        s.update(&source, &two, Motion::ARRIVED, 0.0);
        load_all(&mut s, 1);
        s.update(&source, &two, Motion::STILL, 1.0);

        // Every content drawn, the tree full: both refreshed all the same
        s.invalidate();
        s.update(&source, &two, Motion::STILL, 2.0);
        let refreshed = load_all(&mut s, 1);

        assert_eq!(tiles(&s, &refreshed), two.0);

        // A third tile has no room while both are drawn
        let three = Wants(vec![(2, 0, 0), (2, 1, 0), (2, 2, 0)]);

        s.invalidate();
        s.update(&source, &three, Motion::ARRIVED, 3.0);
        assert_eq!(
            s.take_work().load.iter().map(|l| tile(l.key)).collect::<Vec<_>>(),
            [(2, 0, 0), (2, 1, 0)]
        );
    }

    #[test]
    fn the_request_of_an_ancestor_awaited_to_stand_in_is_not_cancelled() {
        let mut s = streaming();
        let source = Quadtree { deepest: 6 };

        s.policy.cover_levels = COVER_LEVELS;
        s.update(&source, &Wants(vec![(2, 0, 0)]), Motion::ARRIVED, 0.0);
        let _asked = s.take_work();

        // Zoomed in: the tile asked is an ancestor of those wanted, nothing loaded above it
        s.update(&source, &Wants(vec![(3, 0, 0)]), Motion::ARRIVED, 1.0);
        s.update(
            &source,
            &Wants(vec![(3, 0, 0)]),
            Motion::STILL,
            1.0 + CANCEL_AFTER_MS * 2.0,
        );
        assert_eq!(s.take_work().cancel, [0u32; 0]);
        assert!(s.awaits(node_of(&s, (2, 0, 0))));
    }

    #[test]
    fn in_a_flight_only_the_covers_and_the_destination_are_asked() {
        let mut s = streaming();
        let source = Quadtree { deepest: 8 };

        s.policy = Policy {
            cover_levels: COVER_LEVELS,
            keep: true,
            skip_flown_levels: true,
            ..Policy::default()
        };
        s.keep(&source, Some(&Wants(vec![(7, 0, 0)])), 48);
        s.fly(true);
        s.update(&source, &Wants(vec![(6, 9, 9)]), Motion::MOVING, 0.0);
        assert_eq!(
            asked(&mut s),
            [(6 - COVER_LEVELS, 9 >> COVER_LEVELS, 9 >> COVER_LEVELS), (7, 0, 0)]
        );

        // Landed: the view's tile is asked
        s.fly(false);
        s.update(&source, &Wants(vec![(6, 9, 9)]), Motion::STILL, 1.0);
        assert_eq!(asked(&mut s), [(6, 9, 9)]);
    }

    #[test]
    fn the_siblings_out_of_view_are_asked_a_few_at_a_time_after_the_view() {
        let mut s = streaming();
        let source = Quadtree { deepest: 4 };

        s.policy.siblings = SIBLINGS;
        s.update(&source, &Wants(vec![(2, 1, 1)]), Motion::ARRIVED, 0.0);
        assert_eq!(s.siblings().len(), 6);

        let first = asked(&mut s);

        assert_eq!(first[0], (2, 1, 1));
        assert_eq!(first.len(), 1 + SIBLINGS);

        // No room in the engine's memory: none
        let mut s = streaming();

        (s.policy.siblings, s.siblings_room) = (SIBLINGS, false);
        s.update(&source, &Wants(vec![(2, 1, 1)]), Motion::ARRIVED, 0.0);
        assert_eq!(asked(&mut s), [(2, 1, 1)]);
    }
}
