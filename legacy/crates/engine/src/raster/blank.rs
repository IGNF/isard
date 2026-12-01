//! A raster source's blank tiles: what a server answers, as a 200, where it has no data. Such a tile counts as no tile
//! (`Fetch::Missing`), its ancestor standing in, rather than a flat white area on the map.
//!
//! Two rules. The whole blank images a source lists (byte length and FNV-1a 64 of their bytes) are recognized from
//! their bytes, before any decoding, everywhere. The tiles a coverage's edge crosses, partly blank, are recognized
//! from their decoded pixels, where the host has them off the page's main thread (natively; in a browser the pixels
//! are the GPU's): a run of white along one of the tile's edges.
//!
//! The Géoplateforme's WMTS is known here, its one list for the web and native: it answers a white image past an
//! orthophoto's coverage (Italy and Switzerland from level 13, the sea round Corsica…), and pads the tiles its border
//! crosses with the same white.

use std::rc::Rc;

/// The Géoplateforme's WMTS, the start of its tiles' URLs
const GEOPLATEFORME_WMTS: &str = "https://data.geopf.fr/wmts?";

/// The Géoplateforme's blank tiles, one per format (byte length, FNV-1a 64): the white JPEG of the orthophotos, the
/// white PNG of its maps. A uniform sea tile has the white JPEG's length, not its bytes
pub const GEOPLATEFORME_BLANK_TILES: [(u32, u64); 2] = [(1651, 0x941c_1842_db20_164b), (755, 0x098b_3fa2_ebc9_f180)];

/// The Géoplateforme's orthophotos: its layers named so are padded with white past their coverage
const GEOPLATEFORME_ORTHOPHOTOS: &str = "LAYER=ORTHOIMAGERY.";

/// The first level of the orthophotos' own images: the world's imagery under it, never padded (its snow, white, would
/// pass for blank)
const GEOPLATEFORME_ORTHOPHOTOS_FROM: u8 = 13;

/// The white run, pixels along one of a tile's edges, from which a tile is partly blank. Measured on some 500 tiles of
/// the Géoplateforme's orthophotos at levels 13 to 17 (Mont Blanc, Écrins, Vanoise): the padding along the Italian
/// border runs from 32 pixels to the whole side; glaciers' snow, white to the last bit, under 32 on all tiles but one
/// (41), shown then as its ancestor
const WHITE_RUN: usize = 32;

/// A source's blank tiles
#[derive(Clone, Debug, Default)]
pub struct Blank {
    /// Its whole blank images (byte length, FNV-1a 64)
    pub tiles: Rc<[(u32, u64)]>,
    /// The first level from which a tile with a run of white along an edge is partly blank; None: never
    pub padded_from: Option<u8>,
}

impl Blank {
    /// The blank tiles of the source at `url`: those the page gives (`blankTiles`), the Géoplateforme's for its WMTS
    #[must_use]
    pub fn of(url: &str, given: &Rc<[(u32, u64)]>) -> Self {
        if !url.starts_with(GEOPLATEFORME_WMTS) {
            return Self {
                tiles: given.clone(),
                padded_from: None,
            };
        }

        Self {
            tiles: given.iter().chain(&GEOPLATEFORME_BLANK_TILES).copied().collect(),
            padded_from: url
                .contains(GEOPLATEFORME_ORTHOPHOTOS)
                .then_some(GEOPLATEFORME_ORTHOPHOTOS_FROM),
        }
    }

    /// Whether a tile of level `z`, its decoded pixels `rgba` (RGBA8, `side` × `side`), is partly blank
    #[must_use]
    pub fn padded(&self, z: u8, rgba: &[u8], side: usize) -> bool {
        self.padded_from.is_some_and(|from| z >= from) && white_edge(rgba, side)
    }
}

/// Whether an image (RGBA8, `side` × `side`, rows from the top) has `WHITE_RUN` white pixels in a row along one of its
/// four edges: only the edges are read, a thousand pixels
fn white_edge(rgba: &[u8], side: usize) -> bool {
    if side == 0 || rgba.len() < side * side * 4 {
        return false;
    }

    let white = |x: usize, y: usize| {
        let at = (y * side + x) * 4;

        rgba[at..at + 3] == [255, 255, 255]
    };
    let last = side - 1;

    // The top row, the bottom row, the left column, the right column
    (0..4).any(|edge| {
        let mut run = 0;

        (0..side).any(|i| {
            let (x, y) = match edge {
                0 => (i, 0),
                1 => (i, last),
                2 => (0, i),
                _ => (last, i),
            };

            run = if white(x, y) { run + 1 } else { 0 };
            run >= WHITE_RUN
        })
    })
}
