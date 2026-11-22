//! A map's layers as the engine holds them, without a GPU: each with its id in its drawing order, the raster sources
//! (the ground, composited over the relief) and the layers drawn over it (`Slot`), and what they hold kept within the
//! map's budgets (the tiles on the GPU, those kept decoded on the CPU). The backend's layer type is `L` (wgpu's `Layer`
//! trait objects, a native host's `SceneLayer`s), what it draws with a raster source besides its tiles `C`.

use crate::layer::LayerState;
use crate::loading::{LoadingProfile, Memory, over_budget};
use crate::navigation::Navigation;
use crate::raster::RasterSource;

/// GPU memory the layers' tiles may hold at least, the raster pools taking the map's budget (bytes): a 3D Tiles layer
/// shows its coarsest levels
pub const MIN_TILES_BUDGET: usize = 64 << 20;

/// The GPU memory budget of a map until the page sets it (`setMemoryBudget`, bytes)
pub const MEMORY_BUDGET: usize = 1 << 30;
/// The budget of the tiles kept on the CPU as decoded until the page sets it (`setTilesCacheBudget`, bytes)
pub const CACHE_BUDGET: usize = 256 << 20;

/// A map without a GPU: its camera, its layers and its relief, its frames counted, how its tiles load and what they
/// may hold. A backend's engine holds one and draws it
pub struct Map<L: ?Sized, C> {
    /// The camera's state
    pub nav: Navigation,
    /// Its layers in their drawing order
    pub layers: Layers<L, C>,
    /// The relief: its elevation source and vertical exaggeration; None on flat ground
    pub terrain: Option<(RasterSource<C>, f32)>,
    /// The ground of the frame: the raster sources' stacks composited over the relief, the relief alone
    /// (`isard_scene::ground`), drawn by the backend from its lists
    pub ground: isard_scene::ground::Ground,
    /// The frames drawn
    pub frame: u64,
    /// How its tiles load and show
    pub loading: LoadingProfile,
    /// The GPU memory its tiles and pools may hold (bytes, `setMemoryBudget`)
    pub memory_budget: usize,
    /// What its tiles may keep on the CPU as decoded (bytes, `setTilesCacheBudget`)
    pub cache_budget: usize,
    /// What its layers' tiles held on the GPU after the last frame (bytes)
    pub tiles_held: usize,
    /// Tiles were still loading at the last frame
    pub tiles_loading: bool,
}

impl<L: ?Sized, C> Default for Map<L, C> {
    /// Over Paris, no layer, flat, its ground recorded but not drawn (no grid: a backend gives its own), everything
    /// loading at once, the default budgets
    fn default() -> Self {
        Self {
            nav: Navigation::default(),
            layers: Layers::default(),
            terrain: None,
            ground: isard_scene::ground::Ground::default(),
            frame: 0,
            loading: LoadingProfile::IMMEDIATE,
            memory_budget: MEMORY_BUDGET,
            cache_budget: CACHE_BUDGET,
            tiles_held: 0,
            tiles_loading: false,
        }
    }
}

impl<L: LayerState + ?Sized, C> Map<L, C> {
    /// The GPU memory its layers' tiles may hold: its budget less what the raster pools take (`Layers::tiles_budget`)
    #[must_use]
    pub fn tiles_budget(&self) -> usize {
        self.layers
            .tiles_budget(self.memory_budget, self.terrain.as_ref().map(|(source, _)| source))
    }

    /// Past their budget, unloads the tiles drawn least recently (`Layers::keep_to_budget`), then gives back those kept
    /// on the CPU past theirs (`Layers::keep_cache_to_budget`)
    pub fn keep_to_budgets(&mut self) {
        let budget = self.tiles_budget();

        self.tiles_held = self.layers.keep_to_budget(self.frame, budget);
        self.layers.keep_cache_to_budget(self.cache_budget);
    }
}

/// A layer of the map
pub enum Slot<L: ?Sized, C> {
    /// The ground: consecutive raster layers are composited in one pass over the relief
    Raster(Box<RasterSource<C>>),
    /// Drawn over the ground
    Layer(Box<L>),
}

/// The map's layers in their drawing order (the first at the bottom), each with its id
pub struct Layers<L: ?Sized, C> {
    slots: Vec<(u32, Slot<L, C>)>,
    /// The id the next layer added gets
    next_id: u32,
}

impl<L: ?Sized, C> Default for Layers<L, C> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            next_id: 1,
        }
    }
}

impl<L: ?Sized, C> std::ops::Deref for Layers<L, C> {
    type Target = Vec<(u32, Slot<L, C>)>;

    fn deref(&self) -> &Self::Target {
        &self.slots
    }
}

impl<L: ?Sized, C> std::ops::DerefMut for Layers<L, C> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.slots
    }
}

impl<'a, L: ?Sized, C> IntoIterator for &'a Layers<L, C> {
    type Item = &'a (u32, Slot<L, C>);
    type IntoIter = std::slice::Iter<'a, (u32, Slot<L, C>)>;

    fn into_iter(self) -> Self::IntoIter {
        self.slots.iter()
    }
}

impl<'a, L: ?Sized, C> IntoIterator for &'a mut Layers<L, C> {
    type Item = &'a mut (u32, Slot<L, C>);
    type IntoIter = std::slice::IterMut<'a, (u32, Slot<L, C>)>;

    fn into_iter(self) -> Self::IntoIter {
        self.slots.iter_mut()
    }
}

impl<L: ?Sized, C> Layers<L, C> {
    /// Adds a layer on top; its id
    pub fn add(&mut self, slot: Slot<L, C>) -> u32 {
        let id = self.next_id;

        self.next_id += 1;
        self.slots.push((id, slot));

        id
    }

    /// Moves a layer to a drawing position (0: the bottom)
    pub fn move_to(&mut self, id: u32, index: usize) {
        if let Some(from) = self.slots.iter().position(|(i, _)| *i == id) {
            let layer = self.slots.remove(from);

            self.slots.insert(index.min(self.slots.len()), layer);
        }
    }

    /// The raster source of this id
    #[must_use]
    pub fn raster(&self, id: u32) -> Option<&RasterSource<C>> {
        match self.slots.iter().find(|(i, _)| *i == id) {
            Some((_, Slot::Raster(source))) => Some(source),
            _ => None,
        }
    }

    /// The raster source of this id
    pub fn raster_mut(&mut self, id: u32) -> Option<&mut RasterSource<C>> {
        match self.slots.iter_mut().find(|(i, _)| *i == id) {
            Some((_, Slot::Raster(source))) => Some(source),
            _ => None,
        }
    }

    /// The GPU memory the tiles of the layers may hold: the map's `budget` (bytes) less what the raster pools take
    /// (theirs and the relief's `terrain`), `MIN_TILES_BUDGET` at least
    #[must_use]
    pub fn tiles_budget(&self, budget: usize, terrain: Option<&RasterSource<C>>) -> usize {
        let pools: usize = self
            .slots
            .iter()
            .filter_map(|(_, slot)| match slot {
                Slot::Raster(source) => Some(source.pool_bytes()),
                Slot::Layer(_) => None,
            })
            .chain(terrain.map(RasterSource::pool_bytes))
            .sum();

        budget.saturating_sub(pools).max(MIN_TILES_BUDGET)
    }
}

impl<L: LayerState + ?Sized, C> Layers<L, C> {
    /// Removes a layer; what the others held of it let go (`LayerState::forget`)
    pub fn remove(&mut self, id: u32) {
        self.slots.retain(|(i, _)| *i != id);
        for (_, slot) in &mut self.slots {
            if let Slot::Layer(layer) = slot {
                layer.forget(id);
            }
        }
    }

    /// The layers drawn over the ground
    pub fn layers(&self) -> impl Iterator<Item = &L> {
        self.slots.iter().filter_map(|(_, slot)| match slot {
            Slot::Layer(layer) => Some(layer.as_ref()),
            Slot::Raster(_) => None,
        })
    }

    /// Past their `budget` (bytes), unloads the tiles drawn least recently (never those of `frame`), whichever their
    /// layer: the 3D Tiles' meshes, the point clouds' nodes, the vector tiles parked. What they hold after
    pub fn keep_to_budget(&mut self, frame: u64, budget: usize) -> usize {
        let held = self.layers().map(LayerState::held).sum();
        let memory = Memory { held, budget };
        let mut candidates = Vec::new();

        if held > memory.budget {
            for (index, (_, slot)) in self.slots.iter().enumerate() {
                if let Slot::Layer(layer) = slot {
                    layer.unloadable(frame, index, &mut candidates);
                }
            }
        }

        let unload = over_budget(memory, candidates);
        let held = held - unload.iter().map(|(_, bytes, _)| bytes).sum::<usize>();

        for (_, _, (index, tile)) in unload {
            if let Slot::Layer(layer) = &mut self.slots[index].1 {
                layer.unload(tile);
            }
        }

        held
    }

    /// Past the cache `budget` (bytes), gives back the tiles kept on the CPU drawn least recently, whichever their
    /// layer (after `keep_to_budget`: a tile it unloaded counts its last frame on the GPU)
    pub fn keep_cache_to_budget(&mut self, budget: usize) {
        let held = self.layers().map(LayerState::cached).sum();
        let memory = Memory { held, budget };
        let mut candidates = Vec::new();

        if held > memory.budget {
            for (index, (_, slot)) in self.slots.iter().enumerate() {
                if let Slot::Layer(layer) = slot {
                    layer.cache_candidates(index, &mut candidates);
                }
            }
        }
        for (_, _, (index, tile)) in over_budget(memory, candidates) {
            if let Slot::Layer(layer) = &mut self.slots[index].1 {
                layer.uncache(tile);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_core::loading::Unloadable;

    /// A layer holding tiles of 10 bytes each, drawn last at the frames given; the ids it was told to forget
    #[derive(Default)]
    struct Tiles {
        drawn: Vec<u64>,
        forgotten: Vec<u32>,
    }

    impl LayerState for Tiles {
        fn forget(&mut self, id: u32) {
            self.forgotten.push(id);
        }

        fn held(&self) -> usize {
            10 * self.drawn.len()
        }

        fn unloadable(&self, frame: u64, layer: usize, out: &mut Vec<Unloadable<(usize, usize)>>) {
            out.extend(
                self.drawn
                    .iter()
                    .enumerate()
                    .filter(|&(_, &last)| last < frame)
                    .map(|(tile, &last)| (last, 10, (layer, tile))),
            );
        }

        fn unload(&mut self, tile: usize) {
            self.drawn[tile] = u64::MAX;
        }
    }

    fn layers(drawn: Vec<u64>) -> Layers<Tiles, ()> {
        let mut layers = Layers::default();

        layers.add(Slot::Layer(Box::new(Tiles {
            drawn,
            ..Tiles::default()
        })));
        layers
    }

    #[test]
    fn past_its_budget_the_tiles_drawn_least_recently_go_first() {
        let mut layers = layers(vec![3, 1, 5, 2]);
        let held = layers.keep_to_budget(5, 25);
        let Some((_, Slot::Layer(tiles))) = layers.first() else {
            unreachable!("a layer added");
        };

        // 40 bytes held, 25 allowed: back under 90 % of it (22), the tiles of frames 1, 2 and 3 unloaded, never frame
        // 5's (this frame's)
        assert_eq!(held, 10);
        assert_eq!(tiles.drawn, vec![u64::MAX, u64::MAX, 5, u64::MAX]);
    }

    #[test]
    fn a_layer_removed_is_forgotten_by_the_others() {
        let mut layers = layers(Vec::new());
        let gone = layers.add(Slot::Layer(Box::default()));

        layers.move_to(gone, 0);
        assert_eq!(layers.first().map(|(id, _)| *id), Some(gone));

        layers.remove(gone);

        let Some((_, Slot::Layer(tiles))) = layers.first() else {
            unreachable!("a layer left");
        };

        assert_eq!(layers.len(), 1);
        assert_eq!(tiles.forgotten, vec![gone]);
    }
}
