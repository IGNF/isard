//! The labels' atlases, packed by the renderer as their bitmaps arrive: the glyphs' signed distances (one byte a
//! texel, in pages of one size; MapLibre's glyph format, 24 px glyphs with a 3 px buffer) and the icons' RGBA texels
//! (premultiplied; a distance field icon keeps its distance in alpha).
//!
//! Each atlas keeps its texels in memory and writes them to the GPU's memory at `upload`: the rows changed since the
//! last upload, or all of them when its image is made again (grown, more pages, a new device). A place given once
//! stays valid: the glyph atlas grows its first page up to `GLYPH_PAGE_MAX`, then adds pages after it, a glyph's row
//! counting the rows of the pages before its own (`y + page × size`); the icon atlas doubles, its icons keeping their
//! texels. An engine made again (after a GPU loss) takes the atlases of the one before whole
//! (`Atlases::for_new_device`).

use isard_rhi::memory::{ArrayFormat, Gpu, Image, Object};
use std::collections::{BTreeMap, HashMap};

/// Pages of the glyph atlas at most
pub const MAX_PAGES: u32 = 256;

/// Side of a glyph page at first, and at most (it doubles up to it, then pages are added)
const GLYPH_PAGE_FIRST: u32 = 512;
const GLYPH_PAGE_MAX: u32 = 2048;

/// Side of the icon atlas at first, and at most (it doubles up to it)
const ICON_FIRST: u32 = 256;
const ICON_MAX: u32 = 4096;

/// The glyph and icon atlases of a map, shared by its symbol layers. A place given stays the glyph's as long as the map
/// lives, and the icon's until it is removed (`IconAtlas::remove`), so that no label has to be laid out again
#[derive(Default)]
pub struct Atlases {
    /// The glyphs of the labels' texts
    pub glyphs: GlyphAtlas,
    /// The labels' icons and the fills' patterns
    pub icons: IconAtlas,
}

impl Atlases {
    /// The atlases for an engine made again on a new device: their texels kept, their images made at the next upload
    #[must_use]
    pub fn for_new_device(mut self) -> Self {
        self.glyphs.image = None;
        self.icons.image = None;
        self
    }

    /// Glyph bitmaps for the labels, packed into the glyph atlas (written to the GPU's memory by the next `upload`):
    /// `glyphs` gives for each its font's number in `fonts`, its code point, its bitmap's width and height (its buffer
    /// included), `bitmaps` them one after the other. A glyph of a font and code point added before keeps its place.
    /// The place of each (x, y of its texels' top left corner, `y` counting the rows of the pages before its own), -1,
    /// -1 for a glyph without ink or past the atlas's last page
    pub fn add_glyphs(&mut self, fonts: &[String], glyphs: &[u32], bitmaps: &[u8]) -> Vec<i32> {
        self.glyphs
            .add_list(fonts, glyphs, bitmaps)
            .into_iter()
            .flat_map(|(_, place)| place.map_or([-1, -1], |(x, y)| [x as i32, y as i32]))
            .collect()
    }

    /// Writes what changed since the last upload into `gpu`'s memory
    ///
    /// # Errors
    ///
    /// No image of the atlases' size in `gpu`'s memory
    pub fn upload(&mut self, gpu: &dyn Gpu) -> Result<(), String> {
        self.glyphs.upload(gpu)?;
        self.icons.upload(gpu)
    }
}

/// A shelf of the glyphs' packer: its page, its top, its height, and the x of its next free place
struct Shelf {
    page: u32,
    y: u32,
    height: u32,
    x: u32,
}

/// The glyphs' atlas: pages of signed distances, each glyph found again by its font and code point
pub struct GlyphAtlas {
    /// Side of the pages
    size: u32,
    pages: Vec<Vec<u8>>,
    /// Rows of each page holding glyphs (from its top): the rest is blank, never written
    used: Vec<u32>,
    /// Pages of the image (doubled when more are needed: it is made again less often)
    capacity: u32,
    shelves: Vec<Shelf>,
    /// The place of each glyph added, by font and code point (none: a glyph without ink, or the atlas full)
    places: HashMap<String, HashMap<u32, Option<(u32, u32)>>>,
    /// Rows of each page changed since the last upload: first, end
    dirty: BTreeMap<u32, (u32, u32)>,
    /// None: made again at the next upload
    image: Option<Image>,
}

impl Default for GlyphAtlas {
    fn default() -> Self {
        let size = GLYPH_PAGE_FIRST;

        Self {
            size,
            pages: vec![vec![0; (size * size) as usize]],
            used: vec![0],
            capacity: 1,
            shelves: Vec::new(),
            places: HashMap::new(),
            dirty: BTreeMap::new(),
            image: None,
        }
    }
}

/// A glyph of a list (`GlyphAtlas::add_list`): its font's number in the list's fonts, its code point
pub type ListedGlyph = (u32, u32);

impl GlyphAtlas {
    /// Adds the bitmap of a glyph (`size` texels, its buffer included) unless its font and code point have one
    /// already; its place in the atlas (its texels' top left corner), none for a glyph without ink or once the atlas
    /// has its most pages
    pub fn add(&mut self, font: &str, code: u32, size: (u32, u32), bitmap: &[u8]) -> Option<(u32, u32)> {
        if let Some(&known) = self.places.get(font).and_then(|glyphs| glyphs.get(&code)) {
            return known;
        }

        let (width, height) = size;
        let inked = width > 0 && height > 0 && bitmap.len() >= (width * height) as usize;
        let place = if inked { self.pack(width, height, bitmap) } else { None };

        self.places.entry(font.to_owned()).or_default().insert(code, place);

        place
    }

    /// Adds the glyphs of a list (`add`): `glyphs` gives for each its font's number in `fonts`, its code point, its
    /// bitmap's width and height, `bitmaps` them one after the other. Each glyph's font number, code point and place
    pub fn add_list(
        &mut self,
        fonts: &[String],
        glyphs: &[u32],
        bitmaps: &[u8],
    ) -> Vec<(ListedGlyph, Option<(u32, u32)>)> {
        let mut offset = 0;

        glyphs
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&[font, code, width, height]| {
                let end = (offset + (width * height) as usize).min(bitmaps.len());
                let name = fonts.get(font as usize).map_or("", String::as_str);
                let place = self.add(name, code, (width, height), &bitmaps[offset..end]);

                offset = end;
                ((font, code), place)
            })
            .collect()
    }

    /// The place of a glyph added before (`add`)
    #[must_use]
    pub fn place(&self, font: &str, code: u32) -> Option<(u32, u32)> {
        self.places.get(font)?.get(&code).copied().flatten()
    }

    /// What a described group binds, and the size of a page (pixels); none before the first upload of a glyph
    #[must_use]
    pub fn bound(&self) -> Option<(Object, (u32, u32))> {
        self.image
            .as_ref()
            .map(|image| (image.object(), (self.size, self.size)))
    }

    /// Places a bitmap of `width` × `height` texels: on a shelf of about its height with room left, or on a new shelf
    /// of the last page (the first page doubled while it can, then a page added); none once there are `MAX_PAGES`
    fn pack(&mut self, width: u32, height: u32, bitmap: &[u8]) -> Option<(u32, u32)> {
        // One texel of padding between bitmaps and along the page's top and left edges: linear filtering never reads a
        // neighbour, nor (clamped at an edge) a glyph's own border instead of the blank around it
        if width + 2 > GLYPH_PAGE_MAX || height + 2 > GLYPH_PAGE_MAX {
            return None;
        }

        let index = loop {
            let side = self.size;
            let fits = |s: &Shelf| s.height >= height && s.height <= height + 4 && s.x + width < side;

            if let Some(index) = self.shelves.iter().position(fits) {
                break index;
            }

            // New shelves go on the last page only: the last shelf is on it, unless the page is new
            let last_page = self.pages.len() as u32 - 1;
            let top = match self.shelves.last() {
                Some(last) if last.page == last_page => last.y + last.height + 1,
                _ => 1,
            };

            if top + height <= side && width + 2 <= side {
                self.shelves.push(Shelf {
                    page: last_page,
                    y: top,
                    height,
                    x: 1,
                });

                break self.shelves.len() - 1;
            }

            if self.pages.len() == 1 && side * 2 <= GLYPH_PAGE_MAX {
                self.grow();
            } else if (self.pages.len() as u32) < MAX_PAGES {
                self.add_page();
            } else {
                return None;
            }
        };
        let side = self.size;
        let chosen = &mut self.shelves[index];
        let (page, x, y) = (chosen.page, chosen.x, chosen.y);

        chosen.x += width + 1;

        let data = &mut self.pages[page as usize];

        for (row, line) in bitmap.chunks_exact(width as usize).take(height as usize).enumerate() {
            let at = ((y + row as u32) * side + x) as usize;

            data[at..at + width as usize].copy_from_slice(line);
        }

        let used = &mut self.used[page as usize];

        *used = (*used).max(y + height);

        let rows = self.dirty.entry(page).or_insert((y, y + height));

        *rows = (rows.0.min(y), rows.1.max(y + height));

        Some((x, page * side + y))
    }

    /// Doubles the only page; the glyphs keep their places (texel coordinates)
    fn grow(&mut self) {
        let (old, size) = (self.size as usize, self.size as usize * 2);
        let mut page = vec![0; size * size];

        for (row, line) in self.pages[0].chunks_exact(old).enumerate() {
            page[row * size..row * size + old].copy_from_slice(line);
        }
        self.size *= 2;
        self.pages = vec![page];
        self.image = None;
    }

    /// A new empty page after the others; the image made again only past its capacity
    fn add_page(&mut self) {
        self.pages.push(vec![0; (self.size * self.size) as usize]);
        self.used.push(0);
        if self.pages.len() as u32 > self.capacity {
            self.capacity = (self.capacity * 2).min(MAX_PAGES);
            self.image = None;
        }
    }

    /// Writes the rows changed into the image, or makes it again with all the rows holding glyphs
    fn upload(&mut self, gpu: &dyn Gpu) -> Result<(), String> {
        let size = self.size;

        let Some(image) = &self.image else {
            if self.used.iter().all(|&rows| rows == 0) {
                return Ok(());
            }

            let image = gpu.atlas(ArrayFormat::R8, (size, size), Some(self.capacity))?;

            for (page, (data, &used)) in self.pages.iter().zip(&self.used).enumerate() {
                if used > 0 {
                    gpu.write_region(&image, page as u32, (0, 0), (size, used), rows(data, size, (0, used)));
                }
            }
            self.image = Some(image);
            self.dirty.clear();

            return Ok(());
        };

        for (&page, &(y0, y1)) in &self.dirty {
            let data = &self.pages[page as usize];

            gpu.write_region(image, page, (0, y0), (size, y1 - y0), rows(data, size, (y0, y1)));
        }
        self.dirty.clear();

        Ok(())
    }
}

/// Rows `y0` to `y1` (excluded) of a glyph page of side `size`
fn rows(page: &[u8], size: u32, (y0, y1): (u32, u32)) -> &[u8] {
    &page[(y0 * size) as usize..(y1 * size) as usize]
}

/// A row of icons of about one height across the atlas, and what is free of it
struct IconShelf {
    y: u32,
    height: u32,
    /// Its free stretches (x, width), from left to right, none touching the next
    free: Vec<(u32, u32)>,
}

impl IconShelf {
    /// Whether no icon is on it, `size` being the atlas's side
    fn is_empty(&self, size: u32) -> bool {
        self.free == [(0, size)]
    }

    /// The x of a stretch of `width` texels, no longer free. None when it has none that long
    fn take(&mut self, width: u32) -> Option<u32> {
        let index = self.free.iter().position(|&(_, free)| free >= width)?;
        let (x, free) = self.free[index];

        if free == width {
            self.free.remove(index);
        } else {
            self.free[index] = (x + width, free - width);
        }

        Some(x)
    }

    /// Frees the stretch of `width` texels at `x`, joined to the free ones it touches. Returns false, changing nothing,
    /// when some of it is free already
    fn give_back(&mut self, x: u32, width: u32) -> bool {
        let next = self.free.partition_point(|&(at, _)| at < x);
        let end = x + width;
        let after = self.free.get(next).copied();
        let before = next.checked_sub(1).map(|index| self.free[index]);

        if after.is_some_and(|(at, _)| at < end) || before.is_some_and(|(at, free)| at + free > x) {
            return false;
        }

        let from = before.filter(|&(at, free)| at + free == x).map_or(x, |(at, _)| at);
        let to = after.filter(|&(at, _)| at == end).map_or(end, |(at, free)| at + free);
        let joined = next - usize::from(from < x)..next + usize::from(to > end);

        self.free.splice(joined, [(from, to - from)]);

        true
    }
}

/// The icons' atlas: a square of RGBA texels that doubles as it fills. The place of an icon removed goes to the next one
/// that fits there
pub struct IconAtlas {
    /// Its side
    size: u32,
    data: Vec<u8>,
    /// From top to bottom, each starting where the one above ends
    shelves: Vec<IconShelf>,
    /// The shelves changed since the last upload: the first row of each, and the row after its last
    dirty: BTreeMap<u32, u32>,
    /// None: made again at the next upload
    image: Option<Image>,
}

impl Default for IconAtlas {
    fn default() -> Self {
        Self {
            size: ICON_FIRST,
            data: vec![0; (ICON_FIRST * ICON_FIRST * 4) as usize],
            shelves: Vec::new(),
            dirty: BTreeMap::new(),
            image: None,
        }
    }
}

impl IconAtlas {
    /// Adds an icon of `size` texels from its RGBA pixels (not premultiplied), with a texel of room around it; its
    /// place in the atlas, none for an empty icon or once the atlas cannot grow
    pub fn add(&mut self, size: (u32, u32), rgba: &[u8]) -> Option<(u32, u32)> {
        let (width, height) = size;

        if width == 0 || height == 0 || rgba.len() < (width * height * 4) as usize {
            return None;
        }

        let (left, top) = self.place(width + 2, height + 2)?;
        let (x, y) = (left + 1, top + 1);
        let row = (self.size * 4) as usize;

        // The texel of room around it blank: the icon there before may have left its own
        for edge in [top, top + height + 1] {
            let at = edge as usize * row + left as usize * 4;

            self.data[at..at + (width as usize + 2) * 4].fill(0);
        }

        for (line, pixels) in rgba
            .chunks_exact((width * 4) as usize)
            .take(height as usize)
            .enumerate()
        {
            let at = (y as usize + line) * row + x as usize * 4;

            self.data[at - 4..at].fill(0);
            self.data[at + pixels.len()..at + pixels.len() + 4].fill(0);

            let (texels, _) = self.data[at..at + pixels.len()].as_chunks_mut::<4>();
            let (colors, _) = pixels.as_chunks::<4>();

            for (to, &[r, g, b, a]) in texels.iter_mut().zip(colors) {
                let premultiplied = |channel: u8| ((u32::from(channel) * u32::from(a) + 127) / 255) as u8;

                *to = [premultiplied(r), premultiplied(g), premultiplied(b), a];
            }
        }

        Some((x, y))
    }

    /// Gives back the place (`add`) of an icon of `size` texels that nothing draws any more, for the next icons. Returns
    /// false when no icon has this place
    pub fn remove(&mut self, (x, y): (u32, u32), (width, height): (u32, u32)) -> bool {
        let (Some(left), Some(top)) = (x.checked_sub(1), y.checked_sub(1)) else {
            return false;
        };
        let Ok(index) = self.shelves.binary_search_by_key(&top, |shelf| shelf.y) else {
            return false;
        };
        let shelf = &mut self.shelves[index];
        let fits = height + 2 <= shelf.height && left + width + 2 <= self.size;

        if !fits || !shelf.give_back(left, width + 2) {
            return false;
        }
        // The rows of the last shelves, once empty, serve any height again
        while self.shelves.last().is_some_and(|last| last.is_empty(self.size)) {
            self.shelves.pop();
        }

        true
    }

    /// What a described group binds, and its size (pixels); none before the first upload of an icon
    #[must_use]
    pub fn bound(&self) -> Option<(Object, (u32, u32))> {
        self.image
            .as_ref()
            .map(|image| (image.object(), (self.size, self.size)))
    }

    /// A free place of `width` × `height` texels, its shelf then to upload. It is on a shelf of about its height, else
    /// on a new one, else on an empty one taller than it needs, else in the atlas doubled. None once it cannot grow
    fn place(&mut self, width: u32, height: u32) -> Option<(u32, u32)> {
        loop {
            let size = self.size;
            let bottom = self.shelves.last().map_or(0, |last| last.y + last.height);
            let mut found = self
                .shelves
                .iter_mut()
                .filter(|shelf| shelf.height >= height && shelf.height <= height + 8)
                .find_map(|shelf| Some((shelf.take(width)?, shelf.y, shelf.height)));

            if found.is_none() && bottom + height <= size && width <= size {
                self.shelves.push(IconShelf {
                    y: bottom,
                    height,
                    free: if width < size {
                        vec![(width, size - width)]
                    } else {
                        Vec::new()
                    },
                });
                found = Some((0, bottom, height));
            }
            if found.is_none() {
                found = self
                    .shelves
                    .iter_mut()
                    .filter(|shelf| shelf.height >= height && shelf.is_empty(size))
                    .find_map(|shelf| Some((shelf.take(width)?, shelf.y, shelf.height)));
            }
            if let Some((x, y, shelf_height)) = found {
                let end = self.dirty.entry(y).or_insert(0);

                *end = (*end).max(y + shelf_height);

                return Some((x, y));
            }
            if size * 2 > ICON_MAX {
                return None;
            }
            self.grow();
        }
    }

    /// Doubles the atlas; the icons keep their places (texels)
    fn grow(&mut self) {
        let (old, size) = (self.size as usize * 4, self.size as usize * 2);
        let mut data = vec![0; size * size * 4];

        for (row, line) in self.data.chunks_exact(old).enumerate() {
            data[row * size * 4..row * size * 4 + old].copy_from_slice(line);
        }
        for shelf in &mut self.shelves {
            // The shelf goes on to the right, its last free stretch with it
            match shelf.free.last_mut() {
                Some((x, free)) if *x + *free == self.size => *free += self.size,
                _ => shelf.free.push((self.size, self.size)),
            }
        }
        self.size *= 2;
        self.data = data;
        self.image = None;
    }

    /// Writes the rows changed into the image, or makes it again with all the rows holding icons
    fn upload(&mut self, gpu: &dyn Gpu) -> Result<(), String> {
        let (size, row) = (self.size, self.size as usize * 4);

        let Some(image) = &self.image else {
            let used = self.shelves.last().map_or(0, |last| last.y + last.height);

            if used == 0 {
                return Ok(());
            }

            let image = gpu.atlas(ArrayFormat::Rgba8, (size, size), None)?;

            gpu.write_region(&image, 0, (0, 0), (size, used), &self.data[..used as usize * row]);
            self.image = Some(image);
            self.dirty.clear();

            return Ok(());
        };

        // The shelves that touch written at once
        let mut changed: Vec<(u32, u32)> = Vec::new();

        for (y0, y1) in std::mem::take(&mut self.dirty) {
            match changed.last_mut() {
                Some((_, end)) if y0 <= *end => *end = y1.max(*end),
                _ => changed.push((y0, y1)),
            }
        }
        for (y0, y1) in changed {
            gpu.write_region(
                image,
                0,
                (0, y0),
                (size, y1 - y0),
                &self.data[y0 as usize * row..y1 as usize * row],
            );
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bitmap of `width` × `height` texels, all `value`
    fn bitmap(width: u32, height: u32, value: u8) -> Vec<u8> {
        vec![value; (width * height) as usize]
    }

    #[test]
    fn a_glyph_added_twice_keeps_its_first_place() {
        let mut atlas = GlyphAtlas::default();
        let first = atlas.add("Noto Sans Regular", 65, (20, 30), &bitmap(20, 30, 9));
        let again = atlas.add("Noto Sans Regular", 65, (20, 30), &bitmap(20, 30, 1));

        assert_eq!(first, Some((1, 1)));
        assert_eq!(again, first);
        assert_eq!(atlas.place("Noto Sans Regular", 65), first);
        assert_eq!(atlas.place("Noto Sans Bold", 65), None);
        // Its texels where its place says, the padding blank
        assert_eq!(atlas.pages[0][512 + 1], 9);
        assert_eq!(atlas.pages[0][512], 0);
    }

    #[test]
    fn a_glyph_wider_than_the_page_makes_it_grow() {
        let mut atlas = GlyphAtlas::default();

        assert_eq!(
            atlas.add("Noto Sans Regular", 0x2014, (600, 20), &bitmap(600, 20, 7)),
            Some((1, 1))
        );
        assert_eq!(atlas.size, 1024);
        // Its first row whole, then the padding
        assert_eq!((atlas.pages[0][1024 + 600], atlas.pages[0][1024 + 601]), (7, 0));
        // Its last row too
        assert_eq!((atlas.pages[0][20 * 1024 + 600], atlas.pages[0][21 * 1024 + 1]), (7, 0));
    }

    #[test]
    fn a_glyph_without_ink_has_no_place() {
        let mut atlas = GlyphAtlas::default();

        assert_eq!(atlas.add("Noto Sans Regular", 32, (0, 0), &[]), None);
        assert_eq!(atlas.add("Noto Sans Regular", 33, (10, 10), &[0; 4]), None);
    }

    #[test]
    fn the_glyph_atlas_grows_then_adds_pages_and_the_places_stay() {
        let mut atlas = GlyphAtlas::default();
        // Glyphs of 60 × 60 texels: 33 a row of a 2048 page, 33 rows
        let places: Vec<_> = (0..=33 * 33)
            .map(|code| atlas.add("Noto Sans Regular", code, (60, 60), &bitmap(60, 60, code as u8)))
            .collect();

        assert_eq!(atlas.size, GLYPH_PAGE_MAX);
        assert_eq!(atlas.pages.len(), 2);
        assert_eq!(atlas.capacity, 2);
        // The first glyph where it was put on the 512 page; the last one at the top of the second page
        assert_eq!(places[0], Some((1, 1)));
        assert_eq!(places.last().copied().flatten(), Some((1, GLYPH_PAGE_MAX + 1)));
        assert!(places.iter().all(Option::is_some));

        // The first glyph's texels moved with the page's growth
        let (x, y) = places[1].unwrap_or_default();

        assert_eq!(atlas.pages[0][(y * GLYPH_PAGE_MAX + x) as usize], 1);
    }

    #[test]
    fn icons_are_premultiplied_and_the_atlas_doubles_keeping_their_places() {
        let mut atlas = IconAtlas::default();
        let first = atlas.add((2, 1), &[255, 0, 0, 128, 10, 20, 30, 255]);

        assert_eq!(first, Some((1, 1)));

        let at = (ICON_FIRST as usize + 1) * 4;

        assert_eq!(&atlas.data[at..at + 8], &[128, 0, 0, 128, 10, 20, 30, 255]);
        assert_eq!(atlas.dirty, BTreeMap::from([(0, 3)]));

        // An icon larger than the atlas: doubled until it fits, the first one kept where it was
        let large = atlas.add((300, 300), &vec![255; 300 * 300 * 4]);

        assert_eq!(atlas.size, 512);
        assert!(large.is_some());

        let at = (512 + 1) * 4;

        assert_eq!(&atlas.data[at..at + 4], &[128, 0, 0, 128]);
        assert_eq!(atlas.add((5000, 1), &vec![0; 5000 * 4]), None);
    }

    /// The RGBA pixels of an opaque icon of `width` × `height` texels, all `value`
    fn icon(width: u32, height: u32, value: u8) -> Vec<u8> {
        [value, value, value, 255].repeat((width * height) as usize)
    }

    #[test]
    fn a_day_of_icons_replaced_takes_the_room_of_those_drawn_at_once() {
        let mut atlas = IconAtlas::default();
        let mut drawn = std::collections::VecDeque::new();

        // 100 units whose icons change one after the other, their text more or less wide
        for change in 0..5_000u32 {
            let size = (120 + change * 7 % 40, 70 + change % 3 * 12);
            let place = atlas.add(size, &icon(size.0, size.1, 9)).expect("room for each icon");

            drawn.push_back((place, size));
            if drawn.len() > 100 {
                let (place, size) = drawn.pop_front().expect("101 are drawn");

                assert!(atlas.remove(place, size));
            }
        }
        // 101 icons of 162 × 96 at most are 1.6 million texels: 2048 is the first side with room for them
        assert_eq!(atlas.size, 2048);

        for (place, size) in drawn {
            assert!(atlas.remove(place, size));
        }
        assert!(atlas.shelves.is_empty());
    }

    #[test]
    fn an_icon_in_a_place_given_back_has_blank_texels_around_it() {
        let mut atlas = IconAtlas::default();
        let first = atlas.add((10, 10), &icon(10, 10, 200)).unwrap();
        let after = atlas.add((10, 10), &icon(10, 10, 100)).unwrap();

        assert!(atlas.remove(first, (10, 10)));
        // Given back once only
        assert!(!atlas.remove(first, (10, 10)));
        assert_eq!(atlas.add((8, 6), &icon(8, 6, 50)), Some(first));

        let texel = |x: u32, y: u32| atlas.data[((y * atlas.size + x) * 4) as usize];
        let (x, y) = first;

        assert_eq!((texel(x, y), texel(x + 7, y + 5)), (50, 50));
        assert_eq!((texel(x + 8, y), texel(x, y + 6), texel(x + 8, y + 6)), (0, 0, 0));
        // Its neighbor as it was
        assert_eq!(texel(after.0, after.1), 100);
    }

    #[test]
    fn a_place_no_icon_has_is_not_given_back() {
        let mut atlas = IconAtlas::default();

        assert!(!atlas.remove((1, 1), (10, 10)));

        let place = atlas.add((10, 10), &icon(10, 10, 1)).unwrap();

        assert!(!atlas.remove((0, 0), (10, 10)));
        assert!(!atlas.remove((place.0 + 20, place.1), (10, 10)));
        assert!(!atlas.remove((place.0, place.1 + 3), (10, 10)));
        assert!(!atlas.remove(place, (10, 200)));
        assert!(atlas.remove(place, (10, 10)));
    }

    #[test]
    fn an_atlas_that_cannot_grow_puts_an_icon_on_an_empty_taller_shelf() {
        let mut atlas = IconAtlas::default();
        let side = ICON_MAX - 2;
        let tall = atlas.add((side, 1000), &icon(side, 1000, 1)).unwrap();
        let rest = (side, ICON_MAX - 1002 - 2);

        atlas.add(rest, &icon(rest.0, rest.1, 2)).unwrap();
        assert_eq!(atlas.add((20, 20), &icon(20, 20, 3)), None);
        assert!(atlas.remove(tall, (side, 1000)));
        assert_eq!(atlas.add((20, 20), &icon(20, 20, 3)), Some(tall));
    }
}
