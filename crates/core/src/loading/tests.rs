use super::*;

struct Mesh {
    bytes: usize,
    used: u64,
}

impl Resident for Mesh {
    fn bytes(&self) -> usize {
        self.bytes
    }
    fn used(&self) -> u64 {
        self.used
    }
    fn touch(&mut self, frame: u64) {
        self.used = frame;
    }
}

fn loading(id: u32) -> State<Mesh, ()> {
    State::Loading(Loading { id, controller: None })
}

fn states(n: usize) -> States<Mesh, ()> {
    let mut s = States::default();

    s.grow(n, |_| false);

    s
}

#[test]
fn counts_follow_the_states() {
    let mut s = states(4);

    s.grow(6, |i| i == 5);
    assert_eq!(s.len(), 6);
    assert!(matches!(s.get(5), Some(State::Empty)));
    s.replace(0, loading(1));
    s.replace(1, loading(2));
    assert_eq!(s.counts(), (2, 0, 0));
    assert!(s.is_current(0, 1) && !s.is_current(0, 2));
    s.replace(0, State::Ready(Mesh { bytes: 100, used: 0 }));
    assert_eq!(s.counts(), (1, 1, 100));
    assert!(matches!(s.get(0), Some(State::Ready(_))));
    // A new request of a loading tile keeps it counted once
    s.replace(1, loading(3));
    assert_eq!(s.counts(), (1, 1, 100));
    s.replace(1, State::Failed(1000.0));
    assert!(s.failed_before(1) && s.requestable(1));
    s.replace(0, State::Unloaded);
    assert_eq!(s.counts(), (0, 0, 0));
    assert!(s.replace(99, State::Empty).is_none());
}

#[test]
fn stale_requests_are_taken_out_after_their_grace() {
    let mut s = states(4);

    for i in 0..3 {
        s.replace(i, loading(i as u32 + 1));
    }

    let mut out = Vec::new();

    // Out of view, kept loading for a while: back in view meanwhile, it is not aborted later
    s.take_stale(&[1], 0.0, &mut out);
    s.take_stale(&[1, 2], 600.0, &mut out);
    s.take_stale(&[1], 900.0, &mut out);
    assert!(out.is_empty() && s.counts().0 == 3);
    s.take_stale(&[1], GRACE_MS, &mut out);

    let mut ids: Vec<u32> = out.iter().map(|l| l.id).collect();

    ids.sort_unstable();
    assert_eq!(
        ids,
        [1],
        "tile 0 out of view for the whole grace, tile 2 for part of it"
    );
    s.take_stale(&[1], 900.0 + GRACE_MS, &mut out);
    assert_eq!(out.len(), 2);
    assert_eq!(s.counts().0, 1);
    assert!(s.requestable(0) && s.requestable(2) && s.is_loading(1));
}

#[test]
fn downloads_in_their_grace_take_no_turn_from_the_view() {
    let mut s = states(6);
    let mut out = Vec::new();

    for i in 0..3 {
        s.replace(i, loading(i as u32 + 1));
    }
    // Tiles 0 and 2 left the view: still loading, but not counted against the limit of 3
    s.take_stale(&[1, 3, 4], 0.0, &mut Vec::new());
    s.plan_requests(&[3, 4, 5], &[], 3, Memory::UNLIMITED, &mut out);
    assert_eq!(out, [3, 4]);
    assert_eq!(s.counts().0, 3);
}

#[test]
fn requests_stay_within_the_limit_and_prefetch_last() {
    let mut s = states(10);

    s.replace(0, loading(1));

    let mut out = Vec::new();

    // One loading, three more allowed: tiles 1 to 3; tile 4 waits, so no prefetch
    s.plan_requests(&[1, 2, 3, 4], &[8, 9], 4, Memory::UNLIMITED, &mut out);
    assert_eq!(out, [1, 2, 3]);
    // Everything in view asked: siblings fill the room left
    s.plan_requests(&[0, 1], &[7, 8, 9], 4, Memory::UNLIMITED, &mut out);
    assert_eq!(out, [1, 7, 8]);
    // A ready tile is not asked again
    s.replace(1, State::Ready(Mesh { bytes: 1, used: 0 }));
    s.plan_requests(&[1], &[], 4, Memory::UNLIMITED, &mut out);
    assert_eq!(out, [] as [usize; 0]);
}

/// The tiles of `s` over a budget of `budget` (`over_budget`), alone on the map
fn over(s: &States<Mesh, ()>, budget: usize, frame: u64) -> Vec<usize> {
    let mut candidates = Vec::new();

    s.unloadable(frame, |i| i, &mut candidates);

    let memory = Memory {
        held: s.counts().2,
        budget,
    };

    over_budget(memory, candidates).into_iter().map(|(_, _, i)| i).collect()
}

#[test]
fn the_least_recently_drawn_go_first_beyond_the_budget() {
    let mut s = states(4);

    for (i, used) in [(0, 5), (1, 2), (2, 9), (3, 1)] {
        s.replace(i, State::Ready(Mesh { bytes: 100, used }));
    }
    assert_eq!(over(&s, 400, 10), [] as [usize; 0]);
    // 400 bytes over a budget of 300: down to 270, the two oldest go
    assert_eq!(over(&s, 300, 10), [3, 1]);
    // Tiles drawn this frame stay
    s.touch(&[3, 1], 10);
    assert_eq!(over(&s, 300, 10), [0, 2]);
}

#[test]
fn layers_sharing_a_budget_give_up_their_oldest_tiles_first() {
    // Two layers of 300 bytes over a budget of 400: down to 360, the tiles drawn least recently whichever their
    // layer
    let candidates = vec![(4, 100, (0, 0)), (1, 100, (0, 1)), (3, 100, (1, 0)), (2, 100, (1, 1))];
    let memory = Memory { held: 600, budget: 400 };
    let out: Vec<_> = over_budget(memory, candidates).into_iter().map(|(_, _, k)| k).collect();

    assert_eq!(out, [(0, 1), (1, 1), (1, 0)]);
}

#[test]
fn the_root_is_retried_a_few_times() {
    assert_eq!(root_retry_delay(1), Some(2_000.0));
    assert_eq!(root_retry_delay(2), Some(4_000.0));
    assert_eq!(root_retry_delay(3), Some(8_000.0));
    assert_eq!(root_retry_delay(ROOT_ATTEMPTS), None);
}

#[test]
fn nothing_is_asked_past_the_budget() {
    let mut s = states(10);

    s.replace(0, State::Ready(Mesh { bytes: 100, used: 0 }));

    let mut out = Vec::new();

    s.plan_requests(&[1, 2], &[7], 4, Memory { held: 100, budget: 100 }, &mut out);
    assert_eq!(out, [] as [usize; 0]);
    s.plan_requests(&[1, 2], &[7], 4, Memory { held: 100, budget: 101 }, &mut out);
    assert_eq!(out, [1, 2]);
}

#[test]
fn no_prefetch_near_the_budget() {
    let mut s = states(10);

    s.replace(0, State::Ready(Mesh { bytes: 85, used: 0 }));

    let mut out = Vec::new();

    // 85 bytes of 100: past the share for prefetching; the tiles in view are still asked
    s.plan_requests(&[1], &[7, 8], 4, Memory { held: 85, budget: 100 }, &mut out);
    assert_eq!(out, [1]);
    s.plan_requests(&[1], &[7, 8], 4, Memory { held: 85, budget: 1000 }, &mut out);
    assert_eq!(out, [1, 7, 8]);
}

#[test]
fn counts_hold_through_loads_and_evictions() {
    // Random loads, failures, replacements and evictions: the counts always those of the states
    let mut s = states(64);
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;

        seed
    };

    for frame in 1..2000u64 {
        let tile = (next() % 64) as usize;

        match next() % 5 {
            0 => drop(s.replace(tile, loading(frame as u32))),
            1 | 2 => drop(s.replace(
                tile,
                State::Ready(Mesh {
                    bytes: (next() % 50 + 1) as usize,
                    used: frame,
                }),
            )),
            3 => drop(s.replace(tile, State::Failed(0.0))),
            _ => s.touch(&[tile], frame),
        }
        for i in over(&s, 500, frame) {
            assert!(matches!(s.replace(i, State::Unloaded), Some(State::Ready(_))));
        }

        let (loading, ready, bytes) = s.counts();
        let (mut l, mut r, mut b) = (0, 0, 0);

        for i in 0..s.len() {
            match s.get(i) {
                Some(State::Loading(_)) => l += 1,
                Some(State::Ready(m)) => {
                    r += 1;
                    b += m.bytes;
                }
                _ => {}
            }
        }
        assert_eq!((loading, ready, bytes), (l, r, b), "frame {frame}");
        // Under the budget after the evictions, unless what is left was drawn this frame
        assert!(bytes <= 500 || over(&s, 500, frame).is_empty());
    }
}

#[test]
fn readiness_follows_the_loading_state() {
    let state = |s: State<(), ()>, now| Readiness::of(Some(&s), now);

    assert_eq!(state(State::Ready(()), 0.0), Readiness::Ready);
    assert_eq!(state(State::Empty, 0.0), Readiness::Empty);
    assert_eq!(state(State::Failed(1000.0), 500.0), Readiness::Unavailable);
    assert_eq!(state(State::Failed(1000.0), 1500.0), Readiness::Pending);
    assert_eq!(state(State::Unloaded, 0.0), Readiness::Pending);
    assert_eq!(Readiness::of::<(), ()>(None, 0.0), Readiness::Pending);
}
