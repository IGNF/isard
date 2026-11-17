//! The loading state of each tile of a layer loaded by tree (3D Tiles, point clouds), with the counts kept as the
//! states change (no pass over every tile per frame for them), the choice of the requests of a frame, and the GPU
//! memory budget the layers share. Pure logic, the GPU meshes and the way to cancel a download given as type
//! parameters, the time by the caller: tested natively.

use std::collections::HashSet;

/// After an error, a tile is asked again after this delay (ms)
pub const COOLDOWN_MS: f64 = 5_000.0;
/// A request in flight for a tile out of view is aborted once the tile has stayed out of view this long (ms): a pan
/// back and forth finds its downloads done, not asked and decoded again (3DTilesRendererJS lets them finish)
pub const GRACE_MS: f64 = 1_000.0;
/// Downloads of siblings out of view at a time
pub const PREFETCH_REQUESTS: usize = 4;
/// Siblings out of view are prefetched only while the GPU memory is under this share of the budget (in tenths): they
/// are never drawn, so past the budget they would be the first unloaded (down to `UNLOAD_TENTHS`), then fetched again,
/// in a loop of downloads and uploads for nothing
const PREFETCH_TENTHS: usize = 8;
/// Past its budget, the GPU memory is brought back under this share of it (in tenths)
const UNLOAD_TENTHS: usize = 9;
/// Attempts at the root tileset before the layer gives up
pub const ROOT_ATTEMPTS: u32 = 4;
/// The pause before the first retry of the root tileset (ms), doubled at each attempt
pub const ROOT_RETRY_MS: f64 = 2_000.0;

/// The GPU memory of the tiles of every layer of a map (3D Tiles, point clouds): what they hold all together, and the
/// budget they share (bytes)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Memory {
    /// What the tiles hold, at the frame's start
    pub held: usize,
    /// What they may hold
    pub budget: usize,
}

impl Memory {
    /// No budget (a layer on its own, the tests)
    pub const UNLIMITED: Self = Self {
        held: 0,
        budget: usize::MAX,
    };
}

/// A tile that can be unloaded (`States::unloadable`): the last frame it was drawn, its GPU memory, which tile of which
/// layer (`T`)
pub type Unloadable<T> = (u64, usize, T);

/// What to unload to bring `memory` back under 90 % of its budget: the least recently drawn of `candidates` (those of
/// every layer sharing the budget, `States::unloadable`), first. None while under the budget
#[must_use]
pub fn over_budget<T: Ord>(memory: Memory, mut candidates: Vec<Unloadable<T>>) -> Vec<Unloadable<T>> {
    if memory.held <= memory.budget {
        return Vec::new();
    }

    candidates.sort_unstable();

    let mut held = memory.held;
    let count = candidates
        .iter()
        .take_while(|(_, bytes, _)| {
            let past = held > memory.budget / 10 * UNLOAD_TENTHS;

            held = held.saturating_sub(*bytes);
            past
        })
        .count();

    candidates.truncate(count);
    candidates
}

/// What the state keeps of a tile on the GPU
pub trait Resident {
    /// GPU memory (bytes)
    fn bytes(&self) -> usize;
    /// Last frame it was drawn
    fn used(&self) -> u64;
    /// Marks it drawn in `frame`
    fn touch(&mut self, frame: u64);
}

/// Load state of a tile, as the traversals see it (3D Tiles' and point clouds')
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Readiness {
    /// Content drawable now
    Ready,
    /// No drawable content (none, unsupported, failed for good, or an external tileset already grafted)
    Empty,
    /// Content to load (or loading)
    Pending,
    /// Failed, waiting before a new attempt: not drawable, and its parent keeps standing in for it
    Unavailable,
}

impl Readiness {
    /// What the traversal needs of a tile in its loading state: ready, empty, unavailable (in its cooldown at `now`,
    /// ms) or pending
    #[must_use]
    pub fn of<M, C>(state: Option<&State<M, C>>, now: f64) -> Self {
        match state {
            Some(State::Ready(_)) => Self::Ready,
            Some(State::Empty) => Self::Empty,
            Some(State::Failed(until)) if now < *until => Self::Unavailable,
            _ => Self::Pending,
        }
    }

    /// State of a tile from those of its contents (3D Tiles): the least ready wins
    #[must_use]
    pub fn merge(self, other: Self) -> Self {
        let rank = |r: Self| match r {
            Self::Empty => 0,
            Self::Ready => 1,
            Self::Pending => 2,
            Self::Unavailable => 3,
        };

        if rank(other) > rank(self) { other } else { self }
    }
}

/// Where a tile's content is: not asked, in flight (cancelled through a `C`), on the GPU (`M`), empty for good, or
/// failed for a while
pub enum State<M, C> {
    /// Not asked yet, or unloaded (out of view, over the budget)
    Unloaded,
    /// A request in flight
    Loading(Loading<C>),
    /// Its content on the GPU
    Ready(M),
    /// No drawable content, for good (none, unsupported, grafted external tileset)
    Empty,
    /// Errored: asked again after this time (ms)
    Failed(f64),
}

/// A request in flight: its number (arrivals of an older request are ignored) and how to cancel it
pub struct Loading<C> {
    /// The request number (unique across the layers sharing the decoding workers)
    pub id: u32,
    /// Fetched on this thread (its abort controller); None when a decoding worker has it
    pub controller: Option<C>,
}

/// The states of the tiles of a tree, by node
pub struct States<M, C> {
    tiles: Vec<State<M, C>>,
    /// Tiles loading
    loading: HashSet<usize>,
    /// Tiles on the GPU, and their memory
    ready: HashSet<usize>,
    gpu_bytes: usize,
    /// Buffer of `take_stale`
    visible: HashSet<usize>,
    /// When each tile loading out of view left it (ms), NaN for the others
    left_view: Vec<f64>,
}

impl<M, C> Default for States<M, C> {
    fn default() -> Self {
        Self {
            tiles: Vec::new(),
            loading: HashSet::new(),
            ready: HashSet::new(),
            gpu_bytes: 0,
            visible: HashSet::new(),
            left_view: Vec::new(),
        }
    }
}

impl<M: Resident, C> States<M, C> {
    /// Tiles of the tree (the nodes known so far)
    #[must_use]
    pub fn len(&self) -> usize {
        self.tiles.len()
    }

    /// No tile known yet (before the root tileset)
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }

    /// The state of a tile, None past the tiles known
    #[must_use]
    pub fn get(&self, tile: usize) -> Option<&State<M, C>> {
        self.tiles.get(tile)
    }

    /// The state of a tile to change in place (not its kind: `replace` keeps the counts), None past the tiles known
    pub fn get_mut(&mut self, tile: usize) -> Option<&mut State<M, C>> {
        self.tiles.get_mut(tile)
    }

    /// Tiles loading, tiles on the GPU, their memory (bytes)
    #[must_use]
    pub fn counts(&self) -> (usize, usize, usize) {
        (self.loading.len(), self.ready.len(), self.gpu_bytes)
    }

    /// New nodes in the tree (an external tileset grafted): unloaded, or empty when `empty` says they have no content
    pub fn grow(&mut self, nodes: usize, empty: impl Fn(usize) -> bool) {
        let first = self.tiles.len();

        for i in first..nodes {
            self.tiles.push(if empty(i) { State::Empty } else { State::Unloaded });
        }
        self.left_view.resize(self.tiles.len(), f64::NAN);
    }

    /// Sets the state of a tile, the counts following; the previous state
    pub fn replace(&mut self, tile: usize, state: State<M, C>) -> Option<State<M, C>> {
        let slot = self.tiles.get_mut(tile)?;

        match &state {
            State::Loading(_) => {
                self.loading.insert(tile);
            }
            State::Ready(mesh) => {
                self.ready.insert(tile);
                self.gpu_bytes += mesh.bytes();
            }
            _ => {}
        }

        let old = std::mem::replace(slot, state);

        match &old {
            State::Loading(_) => {
                if !matches!(self.tiles[tile], State::Loading(_)) {
                    self.loading.remove(&tile);
                    self.left_view[tile] = f64::NAN;
                }
            }
            State::Ready(mesh) => {
                if !matches!(self.tiles[tile], State::Ready(_)) {
                    self.ready.remove(&tile);
                }
                self.gpu_bytes -= mesh.bytes();
            }
            _ => {}
        }

        Some(old)
    }

    /// Whether `id` is the request a tile waits for (not one aborted, then asked again)
    #[must_use]
    pub fn is_current(&self, tile: usize, id: u32) -> bool {
        matches!(self.tiles.get(tile), Some(State::Loading(l)) if l.id == id)
    }

    /// Whether a request for the tile is in flight
    #[must_use]
    pub fn is_loading(&self, tile: usize) -> bool {
        self.loading.contains(&tile)
    }

    /// Unloaded, or failed (asked again once its cooldown is over: the traversal says when)
    #[must_use]
    pub fn requestable(&self, tile: usize) -> bool {
        matches!(self.tiles.get(tile), Some(State::Unloaded | State::Failed(_)))
    }

    /// Whether the tile failed before (its next request bypasses the HTTP cache)
    #[must_use]
    pub fn failed_before(&self, tile: usize) -> bool {
        matches!(self.tiles.get(tile), Some(State::Failed(_)))
    }

    /// Marks the meshes of these tiles drawn in `frame`
    pub fn touch(&mut self, tiles: &[usize], frame: u64) {
        for &i in tiles {
            if let Some(State::Ready(mesh)) = self.tiles.get_mut(i) {
                mesh.touch(frame);
            }
        }
    }

    /// The requests of tiles out of view for `GRACE_MS` at `now` (ms), to abort: their tiles are unloaded again
    pub fn take_stale(&mut self, visible: &[usize], now: f64, out: &mut Vec<Loading<C>>) {
        self.visible.clear();
        self.visible.extend(visible.iter().copied());

        let mut stale = Vec::new();

        for &i in &self.loading {
            let left = &mut self.left_view[i];

            if self.visible.contains(&i) {
                *left = f64::NAN;
            } else if left.is_nan() {
                *left = now;
            } else if now - *left >= GRACE_MS {
                stale.push(i);
            }
        }

        for i in stale {
            if let Some(State::Loading(loading)) = self.replace(i, State::Unloaded) {
                out.push(loading);
            }
        }
    }

    /// The tiles to request this frame, in order, into `out`: those of `request` while fewer than `max_requests`
    /// load, then, once every tile in view is asked, a few siblings out of view (`prefetch`) while the map's GPU
    /// memory is well under its budget (`PREFETCH_TENTHS`). Nothing past the budget: the tiles of the view are kept
    /// (`touch`), so a view wanting more than the budget stays with what it has, its parents standing in, instead of
    /// unloading and loading again without end
    pub fn plan_requests(
        &self,
        request: &[usize],
        prefetch: &[usize],
        max_requests: usize,
        memory: Memory,
        out: &mut Vec<usize>,
    ) {
        out.clear();

        if memory.held >= memory.budget {
            return;
        }

        // Downloads out of view for their grace (`take_stale`) left out: they take no turn from the view's
        let mut in_flight = self.loading.iter().filter(|&&i| self.left_view[i].is_nan()).count();

        for &i in request {
            if in_flight >= max_requests {
                break;
            }

            if self.requestable(i) {
                out.push(i);
                in_flight += 1;
            }
        }

        // Siblings out of view: only with the visible tiles all requested, a few at a time (bandwidth stays for what
        // is on screen)
        let room = memory.held < memory.budget / 10 * PREFETCH_TENTHS;

        if room && request.iter().all(|i| !self.requestable(*i) || out.contains(i)) {
            let prefetching = prefetch.iter().filter(|&&i| self.is_loading(i)).count();
            let free = PREFETCH_REQUESTS
                .saturating_sub(prefetching)
                .min(max_requests.saturating_sub(in_flight));
            let first = out.len();

            for &i in prefetch {
                if out.len() - first >= free {
                    break;
                }

                if matches!(self.tiles.get(i), Some(State::Unloaded)) && !out.contains(&i) {
                    out.push(i);
                }
            }
        }
    }

    /// Its tiles on the GPU not drawn in `frame`, into `out`, each told by `key` (its layer's and its own): what the
    /// map may unload past its budget (`over_budget`). Only the tiles on the GPU are looked at, not every node
    pub fn unloadable<T>(&self, frame: u64, key: impl Fn(usize) -> T, out: &mut Vec<Unloadable<T>>) {
        out.extend(self.ready.iter().filter_map(|&i| match &self.tiles[i] {
            State::Ready(mesh) if mesh.used() < frame => Some((mesh.used(), mesh.bytes(), key(i))),
            _ => None,
        }));
    }

    /// Takes every state out (the layer is deleted), leaving the tiles empty
    pub fn drain(&mut self) -> Vec<State<M, C>> {
        self.loading.clear();
        self.ready.clear();
        self.gpu_bytes = 0;

        std::mem::take(&mut self.tiles)
    }
}

/// Pause before attempt `attempt` (1 for the first retry) at the root tileset, None once the layer gives up
#[must_use]
pub fn root_retry_delay(attempt: u32) -> Option<f64> {
    (attempt < ROOT_ATTEMPTS).then(|| ROOT_RETRY_MS * f64::from(1u32 << (attempt.saturating_sub(1)).min(16)))
}

#[cfg(test)]
mod tests {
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
}
