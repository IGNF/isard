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

/// The glyph and icon atlases of a map, shared by its symbol layers. Nothing is let go: a place given stays the glyph's
/// or the icon's as long as the map lives, so that no label has to be laid out again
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

/// A shelf of a packer: its page (0 for the icons), its top, its height, and the x of its next free place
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

/// The icons' atlas: a square of RGBA texels that doubles as it fills
pub struct IconAtlas {
    /// Its side
    size: u32,
    data: Vec<u8>,
    shelves: Vec<Shelf>,
    /// Rows changed since the last upload: first, end
    dirty: Option<(u32, u32)>,
    /// None: made again at the next upload
    image: Option<Image>,
}

impl Default for IconAtlas {
    fn default() -> Self {
        Self {
            size: ICON_FIRST,
            data: vec![0; (ICON_FIRST * ICON_FIRST * 4) as usize],
            shelves: Vec::new(),
            dirty: None,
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

        for (line, pixels) in rgba
            .chunks_exact((width * 4) as usize)
            .take(height as usize)
            .enumerate()
        {
            let at = (y as usize + line) * row + x as usize * 4;

            let (texels, _) = self.data[at..at + pixels.len()].as_chunks_mut::<4>();
            let (colors, _) = pixels.as_chunks::<4>();

            for (to, &[r, g, b, a]) in texels.iter_mut().zip(colors) {
                let premultiplied = |channel: u8| ((u32::from(channel) * u32::from(a) + 127) / 255) as u8;

                *to = [premultiplied(r), premultiplied(g), premultiplied(b), a];
            }
        }

        let (first, end) = self.dirty.unwrap_or((top, top));

        self.dirty = Some((first.min(top), end.max(top + height + 2)));

        Some((x, y))
    }

    /// What a described group binds, and its size (pixels); none before the first upload of an icon
    #[must_use]
    pub fn bound(&self) -> Option<(Object, (u32, u32))> {
        self.image
            .as_ref()
            .map(|image| (image.object(), (self.size, self.size)))
    }

    /// A free place of `width` × `height` texels: on a shelf of about its height, or on a new one (the atlas doubled
    /// when full); none once it cannot grow
    fn place(&mut self, width: u32, height: u32) -> Option<(u32, u32)> {
        loop {
            let size = self.size;

            if let Some(shelf) = self
                .shelves
                .iter_mut()
                .find(|s| s.height >= height && s.height <= height + 8 && s.x + width <= size)
            {
                shelf.x += width;

                return Some((shelf.x - width, shelf.y));
            }

            let y = self.shelves.last().map_or(0, |last| last.y + last.height);

            if y + height <= size && width <= size {
                self.shelves.push(Shelf {
                    page: 0,
                    y,
                    height,
                    x: width,
                });

                return Some((0, y));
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
            self.dirty = None;

            return Ok(());
        };

        if let Some((y0, y1)) = self.dirty.take() {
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
        assert_eq!(atlas.dirty, Some((0, 3)));

        // An icon larger than the atlas: doubled until it fits, the first one kept where it was
        let large = atlas.add((300, 300), &vec![255; 300 * 300 * 4]);

        assert_eq!(atlas.size, 512);
        assert!(large.is_some());

        let at = (512 + 1) * 4;

        assert_eq!(&atlas.data[at..at + 4], &[128, 0, 0, 128]);
        assert_eq!(atlas.add((5000, 1), &vec![0; 5000 * 4]), None);
    }
}
