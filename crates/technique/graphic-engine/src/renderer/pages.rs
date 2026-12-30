//! The Mercator page table of a tiled source on the GPU: a texture array of fixed slots (`Pool`), a Web Mercator tile
//! a slot, what each slot holds and since when (its fade-in), the changes its readers follow; what a slot gives a tile
//! drawn (`Sample`: the slot and the uv of the tile in it, and of what stands in while it fades in); the page table of
//! a pool over a Mercator extent (`table`: for each cell, the deepest tile loaded covering it), which the layers draped
//! on the relief and the 3D Tiles over it read (`drape_rows`).
//!
//! Which tile a slot holds is the streaming's (`crate::streaming`, the slot the content of its node); the pool only
//! hands out slots, takes them back and says what changed. A tile is level, column and row (`Tile`) of the Web
//! Mercator quadtree, its bounds from 0 to 1 across the world (`bounds`); what the tiles hold (imagery, altitudes) is
//! the source's.

pub mod slots;

use glam::{DVec2, DVec3};
use isard_rhi::memory::{ArrayFormat, Gpu, Image, TargetFormat};
use std::collections::VecDeque;
use std::rc::Rc;

/// What a layer over the ground reads of a tiled source's pool (the relief under it, a raster draped on it): the pool,
/// the deepest level the source loads, and its opacity and saturation as a draped raster shows them
#[derive(Clone, Copy)]
pub struct SourcePages<'a> {
    /// The pool: which tile is in which slot, what changed, the images
    pub pool: &'a Pool,
    /// The deepest level the source loads
    pub max_z: u8,
    /// Its opacity and saturation, as a draped raster shows them
    pub strength: [f32; 2],
}

/// A Web Mercator tile: level, column from the west, row from the north
pub type Tile = (u8, u32, u32);
/// Largest side of a page table, in cells: wider extents take a coarser level
pub const MAX_SIDE: u32 = 512;
/// Finest level of a page table (its cells counted in u32), not that of a source's tiles
pub const MAX_TABLE_LEVEL: u8 = 30;
/// Slots of a pool at most: a cell of its page table holds the slot's number in a byte
pub const MAX_SLOTS: usize = 256;
/// The pool's last changes kept (`changed_since`): past them, a reader looks at the whole pool again
const CHANGES: usize = 256;

/// Source of `Pool::generation`: unique across pools (a pool made again is another's)
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn next_generation() -> u64 {
    GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
}

/// What a slot holds: its tile and when it was copied in (ms), for its fade-in
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Page {
    /// The tile
    pub tile: Tile,
    /// When it was copied in (ms)
    pub at: f64,
    /// The pool's generation when its texels last changed (copied in, or `Pool::refreshed`)
    pub generation: u64,
}

/// A texture array of fixed slots in the GPU's memory, a tile a slot, the slots free, and the changes of what they
/// hold for their readers
pub struct Pool {
    image: Rc<Image>,
    side: u32,
    pages: Vec<Option<Page>>,
    free: Vec<u16>,
    /// Changes whenever a tile enters or leaves the pool, and the changes kept (the latest last); the latest let go
    generation: u64,
    changes: VecDeque<(u64, Tile)>,
    forgotten: u64,
}

impl Pool {
    /// A pool of `slots` slots of `side` texels in `format`, made in `gpu`'s memory, empty
    ///
    /// # Errors
    ///
    /// More than `MAX_SLOTS`: a tile in the others would load and never show through the page table; or a pool past the
    /// GPU's arrays
    pub fn new(gpu: &dyn Gpu, format: ArrayFormat, side: u32, slots: usize) -> Result<Self, String> {
        if slots > MAX_SLOTS {
            return Err(format!("a pool of {slots} slots: {MAX_SLOTS} at most"));
        }

        Ok(Self::of(gpu.array(format, side.max(1), slots as u32)?, side, slots))
    }

    /// A pool of `slots` slots (one at least) of `side` texels in RGBA8 that passes draw into (`Gpu::target_layers`), with their mipmaps (drawn after each pass into a slot), made in
    /// `gpu`'s memory, empty: composed pages
    ///
    /// # Errors
    ///
    /// A pool past the GPU's targets
    pub fn targets(gpu: &dyn Gpu, side: u32, slots: usize) -> Result<Self, String> {
        let slots = slots.clamp(1, usize::from(u16::MAX));
        let image = gpu.target_layers(TargetFormat::Colors, (side.max(1), side.max(1)), slots as u32, true)?;

        Ok(Self::of(image, side, slots))
    }

    /// The pool of `image`, its `slots` all free
    fn of(image: Image, side: u32, slots: usize) -> Self {
        let generation = next_generation();

        Self {
            image: Rc::new(image),
            side,
            pages: vec![None; slots],
            free: (0..slots as u16).rev().collect(),
            generation,
            changes: VecDeque::new(),
            forgotten: generation,
        }
    }

    /// The texture array
    #[must_use]
    pub fn image(&self) -> &Image {
        &self.image
    }

    /// The texture array, held by who draws into its slots off the frame after the pool's owner (a vector layer into
    /// the ground's composed pages)
    #[must_use]
    pub fn shared_image(&self) -> Rc<Image> {
        self.image.clone()
    }

    /// The side of its slots, in texels
    #[must_use]
    pub fn side(&self) -> u32 {
        self.side
    }

    /// Its slots
    #[must_use]
    pub fn slots(&self) -> usize {
        self.pages.len()
    }

    /// A free slot for `tile`, copied in at `now` (ms); None when every slot holds a tile
    pub fn take(&mut self, tile: Tile, now: f64) -> Option<u16> {
        let slot = self.free.pop()?;

        self.changed(tile);
        self.pages[usize::from(slot)] = Some(Page {
            tile,
            at: now,
            generation: self.generation,
        });

        Some(slot)
    }

    /// The tile of `slot` copied again (its source changed): a change for its readers, its fade-in as it was
    pub fn refreshed(&mut self, slot: u16) {
        if let Some(page) = self.page(slot) {
            self.changed(page.tile);
            self.pages[usize::from(slot)] = Some(Page {
                generation: self.generation,
                ..page
            });
        }
    }

    /// Gives `slot` back, its tile gone from the pool
    pub fn free(&mut self, slot: u16) {
        if let Some(page) = self.pages.get_mut(usize::from(slot)).and_then(Option::take) {
            self.free.push(slot);
            self.changed(page.tile);
        }
    }

    /// Every slot given back: the pool read again from nothing
    pub fn forget(&mut self) {
        self.pages.fill(None);
        self.free = (0..self.pages.len() as u16).rev().collect();
        self.generation = next_generation();
        self.forgotten = self.generation;
        self.changes.clear();
    }

    /// What `slot` holds
    #[must_use]
    pub fn page(&self, slot: u16) -> Option<Page> {
        self.pages.get(usize::from(slot)).copied().flatten()
    }

    /// The fade-in of `slot` at `now` (ms) over `fade_ms`: 0 when just copied in, 1 once done (or without a fade)
    #[must_use]
    pub fn fade(&self, slot: u16, now: f64, fade_ms: f64) -> f32 {
        match self.page(slot) {
            Some(page) if fade_ms > 0.0 => ((now - page.at) / fade_ms).clamp(0.0, 1.0) as f32,
            _ => 1.0,
        }
    }

    /// The tiles of the pool and their slots
    pub fn loaded(&self) -> impl Iterator<Item = (Tile, u16)> + '_ {
        (0u16..)
            .zip(&self.pages)
            .filter_map(|(slot, page)| Some((page.as_ref()?.tile, slot)))
    }

    /// Changes whenever a tile enters or leaves the pool
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The tiles that entered the pool or left it since `generation`; None when not all are known any more (a reader
    /// then looks at the whole pool again)
    #[must_use]
    pub fn changed_since(&self, generation: u64) -> Option<impl Iterator<Item = Tile> + '_> {
        let first = self.changes.partition_point(|&(g, _)| g <= generation);

        (self.forgotten <= generation).then(|| self.changes.range(first..).map(|&(_, tile)| tile))
    }

    /// Whether every tile that entered or left the pool since `generation` lies outside the Mercator extent
    /// `min`..`max`; None when not all are known any more
    #[must_use]
    pub fn changed_outside(&self, generation: u64, (min, max): (DVec2, DVec2)) -> Option<bool> {
        self.changed_since(generation).map(|mut tiles| {
            tiles.all(|tile| {
                let (tile_min, tile_max) = bounds(tile);

                tile_min.x > max.x || tile_min.y > max.y || tile_max.x < min.x || tile_max.y < min.y
            })
        })
    }

    /// Whether no tile that entered or left since `generation` covers `tile` or lies in it: a page of `tile` shows no
    /// other. None when they are not all known any more
    #[must_use]
    pub fn unchanged_over(&self, generation: u64, (z, x, y): Tile) -> Option<bool> {
        self.changed_since(generation).map(|mut tiles| {
            tiles.all(|(other_z, other_x, other_y)| {
                let shared = z.min(other_z);

                (x >> (z - shared), y >> (z - shared)) != (other_x >> (other_z - shared), other_y >> (other_z - shared))
            })
        })
    }

    /// A change of `tile`, a new generation
    fn changed(&mut self, tile: Tile) {
        self.generation = next_generation();
        while self.changes.len() + 1 > CHANGES {
            self.forgotten = self.changes.pop_front().map_or(self.forgotten, |(g, _)| g);
        }
        self.changes.push_back((self.generation, tile));
    }
}

/// The Mercator bounds of a tile: (min, max)
#[must_use]
pub fn bounds((z, x, y): Tile) -> (DVec2, DVec2) {
    let n = f64::from(1u32 << z.min(31));
    let min = DVec2::new(f64::from(x), f64::from(y)) / n;

    (min, min + DVec2::splat(1.0 / n))
}

/// What a source gives to one tile of a draw: texture slots and uv rects of the tile and of its stand-in
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    /// The tile's own slot and uv rect (or the ancestor standing in for it), None: nothing loaded over it
    pub front: Option<(u16, [f32; 4])>,
    /// The stand-in it fades in over, while `fade < 1`
    pub back: Option<(u16, [f32; 4])>,
    /// Fade-in of `front` over `back`, 0 to 1 (1: done)
    pub fade: f32,
}

impl Sample {
    /// Nothing to show: no slot, no fade
    pub const NONE: Self = Self {
        front: None,
        back: None,
        fade: 1.0,
    };

    /// What a pool gives to `tile`: `own`, the slot of the tile itself or of the deepest tile its source has over it
    /// (enlarged), fading in over `stand_in`, the slot of its nearest ancestor loaded; or that ancestor alone
    #[must_use]
    pub fn of(
        pool: &Pool,
        tile: Tile,
        (own, stand_in): (Option<u16>, Option<u16>),
        (now, fade_ms): (f64, f64),
    ) -> Self {
        let place = |slot: u16| pool.page(slot).map(|page| (slot, crop(tile, page.tile)));
        let back = stand_in.and_then(place);

        match own.and_then(place) {
            Some(front) => {
                let fade = pool.fade(front.0, now, fade_ms);

                Self {
                    front: Some(front),
                    back: if fade < 1.0 { back } else { None },
                    fade,
                }
            }
            None => Self {
                front: back,
                back: None,
                fade: 1.0,
            },
        }
    }

    /// Whether it fades in (a frame more asked for)
    #[must_use]
    pub fn fading(&self) -> bool {
        self.fade < 1.0
    }

    /// Appends the 11 floats of a layer of an instance: uv of the tile, uv of the stand-in, both slots (-1: none) and
    /// the fade
    pub fn write(&self, data: &mut Vec<f32>) {
        let uv = |s: Option<(u16, [f32; 4])>| s.map_or([0.0; 4], |(_, uv)| uv);
        let slot = |s: Option<(u16, [f32; 4])>| s.map_or(-1.0, |(slot, _)| f32::from(slot));

        data.extend_from_slice(&uv(self.front));
        data.extend_from_slice(&uv(self.back));
        data.extend_from_slice(&[slot(self.front), slot(self.back), self.fade]);
    }
}

/// Uv rect of `tile` inside `source` (the tile itself or one of its ancestors)
#[must_use]
pub fn crop((z, x, y): Tile, (source_z, source_x, source_y): Tile) -> [f32; 4] {
    let scale = f64::from(1u32 << z.saturating_sub(source_z).min(31));
    let u0 = (f64::from(x) / scale - f64::from(source_x)) as f32;
    let v0 = (f64::from(y) / scale - f64::from(source_y)) as f32;
    let step = (1.0 / scale) as f32;

    [u0, v0, u0 + step, v0 + step]
}

/// Cells of a page table: (slot, level, 1 if any) of the deepest tile at or above `level` covering each cell, rows
/// from the north
#[derive(Debug, PartialEq)]
pub struct Table {
    /// Tile level of the cells (a cell is a tile of that level)
    pub level: u8,
    /// Tile x and y of the first cell (north-west corner)
    pub first: (u32, u32),
    /// Cells across and down, each at least 1 and at most `MAX_SIDE`
    pub size: (u32, u32),
    /// `size.0 * size.1` cells, row after row: [slot, level, 1 if a tile covers it else 0, 0]
    pub cells: Vec<[u8; 4]>,
}

/// Builds the table of the Mercator extent `min`..`max` (corners in any order) from the tiles of a pool, finest level
/// `max_z`. A slot past `MAX_SLOTS` does not fit a cell, which `Pool::new` refuses: its tile would be left out.
#[must_use]
pub fn table(min: DVec2, max: DVec2, max_z: u8, tiles: impl Iterator<Item = (Tile, u16)>) -> Table {
    let (min, max) = (min.min(max), min.max(max));
    // NaN goes to 0 (`as` saturates)
    let cell = |m: f64, level: u8| (m.clamp(0.0, 1.0 - 1e-12) * f64::from(1u32 << level)) as u32;
    let mut level = max_z.min(MAX_TABLE_LEVEL);
    let widest = |level: u8| {
        cell(max.x, level)
            .saturating_sub(cell(min.x, level))
            .max(cell(max.y, level).saturating_sub(cell(min.y, level)))
    };

    while level > 0 && widest(level) >= MAX_SIDE {
        level -= 1;
    }

    let first = (cell(min.x, level), cell(min.y, level));
    let size = (
        cell(max.x, level).saturating_sub(first.0) + 1,
        cell(max.y, level).saturating_sub(first.1) + 1,
    );
    let mut cells = vec![[0u8; 4]; (size.0 * size.1) as usize];
    // Coarse tiles first, finer ones painted over them
    let mut tiles: Vec<(Tile, u16)> = tiles.filter(|&((z, _, _), _)| z <= level).collect();

    tiles.sort_by_key(|&((z, _, _), _)| z);
    for ((z, x, y), slot) in tiles {
        let Ok(slot) = u8::try_from(slot) else { continue };
        let span = 1u32 << (level - z);
        let (x0, y0) = (x.saturating_mul(span), y.saturating_mul(span));
        let (x1, y1) = (x0.saturating_add(span), y0.saturating_add(span));
        let (cx0, cx1) = (x0.max(first.0), x1.min(first.0 + size.0));
        let (cy0, cy1) = (y0.max(first.1), y1.min(first.1 + size.1));

        for y in cy0..cy1 {
            let row = ((y - first.1) * size.0) as usize;

            for x in cx0..cx1 {
                cells[row + (x - first.0) as usize] = [slot, z, 1, 0];
            }
        }
    }

    Table {
        level,
        first,
        size,
        cells,
    }
}

/// The rows of a 3D tile's drape (a page table read through `cells`, an ECEF point to the cells of the table: its
/// Mercator point scaled to them): the cells of the tile's `anchor` (ECEF) and their change by metre along the ECEF
/// axes (central differences over a metre), x then y, the mesh's offsets added in f32 as small numbers. Linear over the
/// tile: Mercator's curvature puts a point 500 m from the anchor some 2 cm off, 1 km away 9 cm
#[must_use]
pub fn drape_rows(cells: impl Fn(DVec3) -> DVec2, anchor: DVec3) -> [f32; 8] {
    let d = |axis: DVec3| (cells(anchor + axis) - cells(anchor - axis)) / 2.0;
    let (dx, dy, dz) = (d(DVec3::X), d(DVec3::Y), d(DVec3::Z));
    let a = cells(anchor);

    [dx.x, dy.x, dz.x, a.x, dx.y, dy.y, dz.y, a.y].map(|v| v as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_rhi::memory::Numbers;

    fn pool(slots: usize) -> Pool {
        Pool::new(&Numbers::default(), ArrayFormat::Rgba8, 4, slots).expect("a pool")
    }

    #[test]
    fn a_pool_with_a_slot_past_what_its_page_table_holds_is_refused() {
        let gpu = Numbers::default();

        assert!(Pool::new(&gpu, ArrayFormat::Rgba8, 4, MAX_SLOTS).is_ok());
        assert!(Pool::new(&gpu, ArrayFormat::Rgba8, 4, MAX_SLOTS + 1).is_err());
    }

    #[test]
    fn a_slot_is_taken_freed_and_its_changes_followed() {
        let mut pool = pool(2);
        let start = pool.generation();
        let (a, b) = ((3, 0, 0), (3, 1, 0));

        assert_eq!(pool.take(a, 0.0), Some(0));
        assert_eq!(pool.take(b, 0.0), Some(1));
        assert_eq!(pool.take((3, 2, 0), 0.0), None);
        assert_eq!(pool.changed_since(start).map(Iterator::collect), Some(vec![a, b]));

        let after = pool.generation();

        pool.free(0);
        assert_eq!(pool.loaded().collect::<Vec<_>>(), [(b, 1)]);
        assert_eq!(pool.changed_since(after).map(Iterator::collect), Some(vec![a]));
        // `a` lies west of the eastern half of the world
        assert_eq!(
            pool.changed_outside(after, (DVec2::new(0.6, 0.0), DVec2::ONE)),
            Some(true)
        );
        // The tile beside `a`, sharing its edge, shows nothing of it; the one over it and those in it do
        assert_eq!(pool.unchanged_over(after, b), Some(true));
        assert_eq!(pool.unchanged_over(after, (2, 0, 0)), Some(false));
        assert_eq!(pool.unchanged_over(after, (5, 3, 1)), Some(false));
        // Copied again in place: a change, its time kept
        let refreshed = pool.generation();

        pool.refreshed(1);
        assert_eq!(pool.changed_since(refreshed).map(Iterator::collect), Some(vec![b]));
        assert_eq!(pool.page(1).map(|page| (page.tile, page.at)), Some((b, 0.0)));
        pool.forget();
        assert!(pool.changed_since(after).is_none());
        assert_eq!(pool.loaded().count(), 0);
    }

    #[test]
    fn a_tile_fades_in_over_its_stand_in_cropped_to_it() {
        let mut pool = pool(4);
        let parent = pool.take((3, 1, 1), 0.0);
        let tile = pool.take((4, 2, 2), 1000.0);
        let s = Sample::of(&pool, (4, 2, 2), (tile, parent), (1100.0, 200.0));

        assert!((s.fade - 0.5).abs() < 1e-6 && s.fading());
        assert_eq!(s.back.map(|b| b.1), Some([0.0, 0.0, 0.5, 0.5]));

        // Done fading: alone; not loaded: the ancestor alone
        let s = Sample::of(&pool, (4, 2, 2), (tile, parent), (1300.0, 200.0));

        assert!(!s.fading() && s.back.is_none());
        assert_eq!(
            Sample::of(&pool, (4, 2, 2), (None, parent), (0.0, 200.0)).front,
            Some((0, [0.0, 0.0, 0.5, 0.5]))
        );
    }

    #[test]
    fn crop_finds_the_tile_in_its_ancestor() {
        assert_eq!(crop((5, 3, 7), (5, 3, 7)), [0.0, 0.0, 1.0, 1.0]);
        // The south-east quarter of its parent
        assert_eq!(crop((5, 3, 7), (4, 1, 3)), [0.5, 0.5, 1.0, 1.0]);
        assert_eq!(crop((6, 4, 0), (4, 1, 0)), [0.0, 0.0, 0.25, 0.25]);
    }

    #[test]
    fn samples_write_eleven_floats() {
        let mut data = Vec::new();

        Sample::NONE.write(&mut data);
        assert_eq!(data, [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, -1.0, 1.0]);
        data.clear();

        let s = Sample {
            front: Some((3, [0.0, 0.0, 1.0, 1.0])),
            back: Some((9, [0.5, 0.5, 1.0, 1.0])),
            fade: 0.25,
        };

        s.write(&mut data);
        assert_eq!(data, [0.0, 0.0, 1.0, 1.0, 0.5, 0.5, 1.0, 1.0, 3.0, 9.0, 0.25]);
    }

    #[test]
    fn deepest_tile_wins() {
        // Extent inside tile 10/512/340, table at level 12
        let (min, max) = (DVec2::new(0.5001, 0.3321), DVec2::new(0.5009, 0.3323));
        let tiles = [
            ((6, 32, 21), 7u16),
            ((12, (0.5001 * 4096.0) as u32, (0.3321 * 4096.0) as u32), 3),
        ];
        let t = table(min, max, 12, tiles.into_iter());

        assert_eq!(t.level, 12);
        assert_eq!(t.size, (4, 2));
        assert_eq!(t.cells[0], [3, 12, 1, 0]);
        assert_eq!(t.cells[1], [7, 6, 1, 0]);
    }

    #[test]
    fn wide_extents_take_coarser_levels() {
        let t = table(DVec2::new(0.4, 0.3), DVec2::new(0.6, 0.35), 15, std::iter::empty());

        assert!(t.size.0 <= MAX_SIDE && t.size.1 <= MAX_SIDE, "{:?}", t.size);
        assert!(t.level < 15);
        assert!(t.cells.iter().all(|c| c[2] == 0));
    }

    #[test]
    fn finer_tiles_than_the_table_are_left_out() {
        let t = table(
            DVec2::new(0.0, 0.0),
            DVec2::new(0.9, 0.9),
            15,
            [((15, 0, 0), 1u16)].into_iter(),
        );

        assert!(t.level < 15);
        assert!(t.cells.iter().all(|c| c[2] == 0));
    }

    #[test]
    fn odd_inputs_do_not_panic() {
        // Corners swapped, NaN, a slot past 255, a level past 31
        let t = table(
            DVec2::new(0.6, 0.4),
            DVec2::new(0.5, 0.3),
            40,
            [((0, 0, 0), 300u16)].into_iter(),
        );

        assert!(t.cells.iter().all(|c| c[2] == 0));

        let t = table(DVec2::NAN, DVec2::NAN, 12, std::iter::empty());

        assert_eq!(t.size, (1, 1));
    }

    #[test]
    fn the_drape_rows_are_the_cells_of_the_anchor_and_their_change_by_metre() {
        // Cells linear in the ECEF point: the rows give them back exactly
        let cells = |p: DVec3| DVec2::new(0.5 * p.x - 0.25 * p.z + 3.0, 2.0 * p.y + p.z - 1.0);
        let anchor = DVec3::new(4_200_000.0, 170_000.0, 4_780_000.0);
        let rows = drape_rows(cells, anchor);
        let offset = DVec3::new(30.0, -12.0, 5.0);
        let linear = |r: &[f32]| {
            f64::from(r[0]) * offset.x + f64::from(r[1]) * offset.y + f64::from(r[2]) * offset.z + f64::from(r[3])
        };
        let expected = cells(anchor + offset);

        assert!((linear(&rows[..4]) - expected.x).abs() < 1.0, "{rows:?}");
        assert!((linear(&rows[4..]) - expected.y).abs() < 1.0, "{rows:?}");
        assert_eq!(rows[..3], [0.5, 0.0, -0.25]);
        assert_eq!(rows[4..7], [0.0, 2.0, 1.0]);
    }
}
