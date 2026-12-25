//! The map's turn before and after a frame, whatever its layers: what it tells each layer updating itself besides the
//! frame (`FrameLoading`: its budgets, the camera's motion), and after the frame the tiles it unloads past its memory
//! budget, whichever layer holds them (`keep_to_budget`). The budgets' numbers and rules are the technique's
//! (`isard_graphic_engine::streaming::budgets`); the map only shares them between its layers.

use super::layer::Layer;
use super::layers::Layers;
use crate::camera::View;
use crate::camera::tiles::ReliefTops;
use isard_graphic_engine::streaming::budgets::{LoadingProfile, Memory, over_budget};

/// What a layer loading its own tiles reads besides the frame (`Layer::update`): the frame's number, the camera's
/// motion and the destination of its flight, how tiles load, what the layers' tiles hold on the GPU and their budget,
/// the relief's tops
#[derive(Clone, Copy)]
pub struct FrameLoading<'a> {
    /// The frame's number
    pub number: u64,
    /// The camera moved during the last frames
    pub moving: bool,
    /// The destination of a camera flight, from its start to its end, with its generation (another number for each
    /// destination): what a layer loads in advance, its tiles chosen once per generation
    pub flight: Option<(u64, &'a View)>,
    /// How tiles load and show
    pub loading: LoadingProfile,
    /// What the layers' tiles hold on the GPU, and their budget
    pub memory: Memory,
    /// When the frame's uploads to the GPU stop (ms, the host's clock): one time shared by every layer, each still
    /// uploading one tile past it so that none stops loading
    pub uploads_until: f64,
    /// The highest ground of the relief under each tile (`Navigation::relief_tops`); `ReliefTops::flat` without relief
    pub relief_tops: &'a ReliefTops,
}

impl FrameLoading<'_> {
    /// A layer updated on its own at `now` (ms, the host's clock), without a map's budgets (a tool or a test drawing
    /// one layer): its tiles loaded as they come, kept without limit
    #[must_use]
    pub fn alone(now: f64) -> Self {
        Self {
            number: 0,
            moving: false,
            flight: None,
            loading: LoadingProfile::IMMEDIATE,
            memory: Memory::UNLIMITED,
            uploads_until: now + LoadingProfile::IMMEDIATE.upload_budget_ms,
            relief_tops: ReliefTops::flat(),
        }
    }
}

/// Past their `budget` (bytes), unloads the tiles drawn least recently (never those of `frame`), whichever their
/// layer: the 3D Tiles' meshes, the point clouds' nodes, the vector tiles parked. What the layers hold after
pub fn keep_to_budget<T: Layer>(layers: &mut Layers<T>, frame: u64, budget: usize) -> usize {
    let held = layers.iter().map(|(_, layer)| layer.held()).sum();
    let memory = Memory { held, budget };
    let mut candidates = Vec::new();

    if held > budget {
        for (index, (_, layer)) in layers.iter().enumerate() {
            layer.unloadable(frame, index, &mut candidates);
        }
    }

    let unload = over_budget(memory, candidates);
    let held = held - unload.iter().map(|(_, bytes, _)| bytes).sum::<usize>();

    for (_, _, (index, tile)) in unload {
        if let Some(layer) = layers.get_mut(index) {
            layer.unload(tile);
        }
    }

    held
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_graphic_engine::streaming::budgets::Unloadable;

    /// A layer holding tiles of 10 bytes each, drawn last at the frames given
    struct Tiles(Vec<u64>);

    impl Layer for Tiles {
        fn held(&self) -> usize {
            10 * self.0.iter().filter(|&&last| last != u64::MAX).count()
        }

        fn unloadable(&self, frame: u64, layer: usize, out: &mut Vec<Unloadable<(usize, usize)>>) {
            out.extend(
                self.0
                    .iter()
                    .enumerate()
                    .filter(|&(_, &last)| last < frame)
                    .map(|(tile, &last)| (last, 10, (layer, tile))),
            );
        }

        fn unload(&mut self, tile: usize) {
            self.0[tile] = u64::MAX;
        }
    }

    #[test]
    fn past_its_budget_the_tiles_drawn_least_recently_go_first() {
        let mut layers = Layers::default();

        layers.add(Tiles(vec![3, 1, 5, 2]));

        // 40 bytes held, 25 allowed: back under 90 % of it (22), the tiles of frames 1, 2 and 3 unloaded, never frame
        // 5's (this frame's)
        assert_eq!(keep_to_budget(&mut layers, 5, 25), 10);
        assert_eq!(layers[0].1.0, vec![u64::MAX, u64::MAX, 5, u64::MAX]);
    }

    #[test]
    fn layers_sharing_a_budget_give_up_their_oldest_tiles_whichever_holds_them() {
        let mut layers = Layers::default();

        layers.add(Tiles(vec![4, 1]));
        layers.add(Tiles(vec![3, 2]));

        // 40 bytes over a budget of 30: down to 27, the tiles of frames 1 and 2 go, one of each layer
        assert_eq!(keep_to_budget(&mut layers, 9, 30), 20);
        assert_eq!(layers[0].1.0, vec![4, u64::MAX]);
        assert_eq!(layers[1].1.0, vec![3, u64::MAX]);
    }

    #[test]
    fn under_its_budget_nothing_is_unloaded() {
        let mut layers = Layers::default();

        layers.add(Tiles(vec![1, 2]));

        assert_eq!(keep_to_budget(&mut layers, 9, 20), 20);
        assert_eq!(layers[0].1.0, vec![1, 2]);
    }
}
