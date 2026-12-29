//! The budgets the layers of a map share, whatever they show: the GPU memory their tiles may hold together and which
//! are unloaded past it (the least recently drawn first), and how tiles load and show (`LoadingProfile`: the requests
//! in flight, the uploads' time of a frame, the fade). Numbers and pure logic: the map gives them to its layers
//! (`isard_map::map::update`), no layer has its own.

/// The GPU memory of a map until its application sets it (`setMemoryBudget`, bytes)
pub const MEMORY_BUDGET: usize = 1 << 30;

/// GPU memory the layers' tiles may hold at least, the raster pools taking the map's budget (bytes): a 3D Tiles layer
/// shows its coarsest levels
pub const MIN_TILES_BUDGET: usize = 64 << 20;

/// What the layers' tiles may hold on the GPU: the map's `budget` (bytes) less what the raster `pools` take,
/// `MIN_TILES_BUDGET` at least
#[must_use]
pub fn tiles_budget(budget: usize, pools: usize) -> usize {
    budget.saturating_sub(pools).max(MIN_TILES_BUDGET)
}

/// The main thread's time a frame gives its uploads to the GPU (ms): one total shared by every layer, each still
/// uploading one tile past it so that none stops loading (`docs/contribute/decisions.md`, "Budgets"; Cesium gives its
/// whole load queue one time slice). Each raster, 3D Tiles or point cloud layer took 8 ms before, three layers up to
/// 24 ms of a 16.7 ms frame
pub const UPLOAD_MS: f64 = 4.0;

/// Past its budget, the GPU memory is brought back under this share of it (in tenths)
const UNLOAD_TENTHS: usize = 9;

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

/// A tile that can be unloaded (`Layer::unloadable`): the last frame it was drawn, its GPU memory, which tile of which
/// layer (`T`)
pub type Unloadable<T> = (u64, usize, T);

/// What to unload to bring `memory` back under 90 % of its budget: the least recently drawn of `candidates` (those of
/// every layer sharing the budget, `Layer::unloadable`), first. None while under the budget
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

/// How tiles load and show: the engine's two profiles
#[derive(Clone, Copy, Debug)]
pub struct LoadingProfile {
    /// New tiles fade in over their stand-in during this time (ms); 0: they show at once
    pub fade_ms: f64,
    /// During a camera flight, the rasters' levels flown through are skipped (Cesium's skip LOD; the 3D Tiles' always)
    pub skip_levels_in_flight: bool,
    /// While the camera moves, covered tiles off the screen center wait (foveated loading)
    pub defer_off_center: bool,
    /// Time a frame spends uploading arrived tiles to the GPU, all layers together (ms; at least one tile per layer)
    pub upload_budget_ms: f64,
    /// Requests in flight per raster layer at most
    pub raster_requests: usize,
    /// Requests in flight per 3D Tiles layer at most
    pub mesh_requests: usize,
}

// The numbers of both profiles are isard's own, chosen without a recorded measure
impl LoadingProfile {
    /// Everything visible loads and shows as soon as it arrives (the default)
    pub const IMMEDIATE: Self = Self {
        fade_ms: 0.0,
        skip_levels_in_flight: false,
        defer_off_center: false,
        upload_budget_ms: UPLOAD_MS,
        raster_requests: 24,
        mesh_requests: 20,
    };
    /// Fewer downloads while moving, tiles fading in: smoother on slow networks and GPUs
    pub const SMOOTH: Self = Self {
        fade_ms: 200.0,
        skip_levels_in_flight: true,
        defer_off_center: true,
        upload_budget_ms: 3.0,
        raster_requests: 16,
        mesh_requests: 12,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_least_recently_drawn_go_first_beyond_the_budget() {
        // Tiles of 100 bytes drawn last at frames 5, 2, 9 and 1
        let candidates = |drawn: [u64; 4]| (0..4).map(|i| (drawn[i], 100, i)).collect::<Vec<_>>();
        let over = |budget: usize, drawn: [u64; 4]| -> Vec<usize> {
            let memory = Memory { held: 400, budget };

            over_budget(memory, candidates(drawn))
                .into_iter()
                .map(|(_, _, i)| i)
                .collect()
        };

        assert_eq!(over(400, [5, 2, 9, 1]), [] as [usize; 0]);
        // 400 bytes over a budget of 300: down to 270, the two oldest go
        assert_eq!(over(300, [5, 2, 9, 1]), [3, 1]);
    }

    #[test]
    fn the_raster_pools_leave_the_tiles_their_least() {
        assert_eq!(tiles_budget(MEMORY_BUDGET, 256 << 20), MEMORY_BUDGET - (256 << 20));
        assert_eq!(tiles_budget(MEMORY_BUDGET, MEMORY_BUDGET), MIN_TILES_BUDGET);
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
}
