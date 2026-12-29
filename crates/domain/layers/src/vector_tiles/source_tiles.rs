//! The source tiles a worker keeps for its tasks (`docs/contribute/decisions.md`, "Tasks and downloads"): the bytes of each
//! source tile it downloaded, by URL, and what the tasks read of them more than once (the layers things are placed
//! from). A vector tile's task, the tasks of the tiles cut from the same source tile past the source's deepest level,
//! a restyling, a labels task and the tasks placing trees, lamps and furniture all find the tile here instead of
//! downloading it again: the pool sends the tasks of one source tile to the same worker (`Task::affinity`). The least
//! recently used tiles go once the tiles kept weigh more than the worker's share.

use crate::mvt::{self, TileLayer};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// What a tile kept takes beside its bytes and layers: its URL, some 100 characters, and its entry, rounded up
const KEPT_ENTRY_BYTES: usize = 256;

/// A source tile kept: its bytes as downloaded (empty: the source has no tile there, which is kept too, so that it is
/// not asked for again), and its layers read for the tasks that place things
#[derive(Debug, Default)]
pub struct SourceTile {
    /// The tile's MVT bytes
    pub bytes: Vec<u8>,
    /// The layers read from the bytes, by who reads them (`layers`)
    read: RefCell<Vec<(u32, Rc<[TileLayer]>)>>,
}

impl SourceTile {
    /// A tile of these bytes, none of its layers read yet
    #[must_use]
    pub fn new(bytes: Vec<u8>) -> Self {
        Self {
            bytes,
            read: RefCell::default(),
        }
    }

    /// The tile's layers whose names `wanted` takes, read once for `reader` (a number per set of layers read: a
    /// placing style's, the furniture's) and kept with the tile for its next tasks
    ///
    /// # Errors
    ///
    /// The tile is malformed (`mvt::Error`)
    pub fn layers(&self, reader: u32, wanted: impl Fn(&str) -> bool) -> Result<Rc<[TileLayer]>, mvt::Error> {
        if let Some((_, layers)) = self.read.borrow().iter().find(|(of, _)| *of == reader) {
            return Ok(Rc::clone(layers));
        }

        let layers: Rc<[TileLayer]> = mvt::decode(&self.bytes, wanted)?.into();

        self.read.borrow_mut().push((reader, Rc::clone(&layers)));

        Ok(layers)
    }

    /// The bytes the tile takes of the worker's memory: its own, its layers read and its place among those kept, so
    /// that tiles the source has none of count too
    #[must_use]
    pub fn weight(&self) -> usize {
        let read = self.read.borrow();
        let layers = read.iter().flat_map(|(_, layers)| layers.iter());

        KEPT_ENTRY_BYTES + self.bytes.len() + layers.map(TileLayer::heap_bytes).sum::<usize>()
    }
}

/// A tile kept, when it was last used (the count of uses then) and its weight when last weighed
#[derive(Debug)]
struct Kept {
    tile: Rc<SourceTile>,
    used: u64,
    weight: usize,
}

/// The source tiles a worker keeps, by URL: the least recently used go past `capacity` bytes
#[derive(Debug)]
pub struct SourceTiles {
    capacity: usize,
    weight: usize,
    uses: u64,
    kept: HashMap<String, Kept>,
}

impl SourceTiles {
    /// No tile yet, `capacity` bytes of them kept at most
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            weight: 0,
            uses: 0,
            kept: HashMap::new(),
        }
    }

    /// The bytes kept at most from now on (the pool's share for this worker)
    pub fn set_capacity(&mut self, capacity: usize) {
        self.capacity = capacity;
        self.evict(None);
    }

    /// The tile at `url` if it is kept: used now
    pub fn get(&mut self, url: &str) -> Option<Rc<SourceTile>> {
        self.uses += 1;

        let kept = self.kept.get_mut(url)?;

        kept.used = self.uses;

        Some(Rc::clone(&kept.tile))
    }

    /// Keeps `tile` for `url`, in place of the one before; the least recently used others go to make room
    pub fn keep(&mut self, url: &str, tile: Rc<SourceTile>) {
        self.uses += 1;

        let weight = tile.weight();
        let kept = Kept {
            tile,
            used: self.uses,
            weight,
        };

        if let Some(former) = self.kept.insert(url.to_owned(), kept) {
            self.weight -= former.weight;
        }
        self.weight += weight;
        self.evict(Some(url));
    }

    /// The tile at `url` weighed again (a task read layers of it, kept with it)
    pub fn weigh(&mut self, url: &str) {
        let Some(kept) = self.kept.get_mut(url) else { return };
        let weight = kept.tile.weight();

        self.weight = self.weight - kept.weight + weight;
        kept.weight = weight;
        self.evict(Some(url));
    }

    /// Lets the least recently used tiles go while they weigh more than the capacity, but `spared` (the one a task
    /// is using now)
    fn evict(&mut self, spared: Option<&str>) {
        while self.weight > self.capacity {
            let oldest = self
                .kept
                .iter()
                .filter(|(url, _)| Some(url.as_str()) != spared)
                .min_by_key(|(_, kept)| kept.used)
                .map(|(url, _)| url.clone());
            let Some(url) = oldest else { return };

            if let Some(gone) = self.kept.remove(&url) {
                self.weight -= gone.weight;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile(bytes: usize) -> Rc<SourceTile> {
        Rc::new(SourceTile::new(vec![0; bytes]))
    }

    #[test]
    fn the_least_recently_used_tile_goes_past_the_capacity() {
        let mut tiles = SourceTiles::new(2 * (KEPT_ENTRY_BYTES + 100) + 50);

        tiles.keep("a", tile(100));
        tiles.keep("b", tile(100));
        // "a" used after "b": "b" is the one to go
        assert!(tiles.get("a").is_some());
        tiles.keep("c", tile(100));

        assert!(tiles.get("a").is_some());
        assert!(tiles.get("b").is_none());
        assert!(tiles.get("c").is_some());
    }

    #[test]
    fn a_tile_heavier_than_the_capacity_is_kept_while_it_is_the_last_one_in() {
        let mut tiles = SourceTiles::new(50);

        tiles.keep("a", tile(100));
        assert!(tiles.get("a").is_some());
        tiles.keep("b", tile(10));
        assert!(tiles.get("a").is_none());
        assert!(tiles.get("b").is_some());
    }

    #[test]
    fn a_missing_tile_is_kept_as_an_empty_one() {
        let mut tiles = SourceTiles::new(50);

        tiles.keep("none", tile(0));

        assert!(tiles.get("none").is_some_and(|tile| tile.bytes.is_empty()));
        // It counts too: any number of them would stay otherwise
        tiles.keep("none either", tile(0));
        assert!(tiles.get("none").is_none());
    }

    #[test]
    fn the_layers_of_a_tile_are_read_once_per_reader() {
        let tile = SourceTile::new(Vec::new());
        let first = tile.layers(1, |_| true).unwrap();
        let again = tile.layers(1, |_| true).unwrap();

        assert!(Rc::ptr_eq(&first, &again));
        assert!(!Rc::ptr_eq(&first, &tile.layers(2, |_| true).unwrap()));
    }

    #[test]
    fn a_smaller_capacity_lets_tiles_go_at_once() {
        let mut tiles = SourceTiles::new(2 * (KEPT_ENTRY_BYTES + 100));

        tiles.keep("a", tile(100));
        tiles.keep("b", tile(100));
        tiles.set_capacity(KEPT_ENTRY_BYTES + 150);

        assert!(tiles.get("a").is_none());
        assert!(tiles.get("b").is_some());
    }
}
