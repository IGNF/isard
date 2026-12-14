//! The GPU memory budget the layers loaded by tree share (3D Tiles, point clouds): what each tile holds, and those
//! unloaded past the budget, the least recently drawn first. Pure logic, tested natively.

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

/// A tile that can be unloaded (`LayerState::unloadable`): the last frame it was drawn, its GPU memory, which tile of which
/// layer (`T`)
pub type Unloadable<T> = (u64, usize, T);

/// What to unload to bring `memory` back under 90 % of its budget: the least recently drawn of `candidates` (those of
/// every layer sharing the budget, `LayerState::unloadable`), first. None while under the budget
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
    fn layers_sharing_a_budget_give_up_their_oldest_tiles_first() {
        // Two layers of 300 bytes over a budget of 400: down to 360, the tiles drawn least recently whichever their
        // layer
        let candidates = vec![(4, 100, (0, 0)), (1, 100, (0, 1)), (3, 100, (1, 0)), (2, 100, (1, 1))];
        let memory = Memory { held: 600, budget: 400 };
        let out: Vec<_> = over_budget(memory, candidates).into_iter().map(|(_, _, k)| k).collect();

        assert_eq!(out, [(0, 1), (1, 1), (1, 0)]);
    }
}
