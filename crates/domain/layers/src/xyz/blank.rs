//! A raster source's blank tiles: what a server answers, as a 200, where it has no data. Such a tile counts as no tile
//! (`FetchFailure::Missing`), its ancestor standing in, rather than a flat white area on the map.
//!
//! Two rules. The whole blank images a source lists (byte length and FNV-1a 64 of their bytes) are recognized from
//! their bytes, before any decoding, everywhere. The tiles a coverage's edge crosses, partly blank, are recognized
//! from the pixels of their four edges, read off the page's main thread (`isard_system::edges`, by the `ImageDecode`
//! port: natively on the decoding thread, in a browser by a decoding worker): a run of white along one of them.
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

    /// Whether a tile of level `z` has its edges read (`isard_system::edges`): a source padded with white, from its
    /// first level padded
    #[must_use]
    pub fn reads_edges(&self, z: u8) -> bool {
        self.padded_from.is_some_and(|from| z >= from)
    }

    /// Whether a tile of level `z`, its four edges' pixels `edges` (`isard_system::edges`, `side` pixels each), is
    /// partly blank: a run of `WHITE_RUN` white pixels along one of them
    #[must_use]
    pub fn padded(&self, z: u8, edges: &[u8], side: usize) -> bool {
        self.reads_edges(z) && white_edge(edges, side)
    }
}

/// Whether a tile's body of `length` bytes may be one of a source's blank tiles (byte length, FNV-1a 64): its length
/// checked first, free, its bytes read and hashed only when it matches (`is_blank`)
#[must_use]
pub fn may_be_blank(length: usize, blank: &[(u32, u64)]) -> bool {
    blank.iter().any(|&(bytes, _)| bytes as usize == length)
}

/// Whether a tile's body is one of a source's blank tiles (a few kilobytes, a uniform image)
#[must_use]
pub fn is_blank(bytes: &[u8], blank: &[(u32, u64)]) -> bool {
    may_be_blank(bytes.len(), blank) && blank.contains(&(bytes.len() as u32, isard_system::fnv1a(bytes)))
}

/// Whether one of an image's four edges (`edges`: four runs of `side` RGBA8 pixels) has `WHITE_RUN` white pixels in a
/// row
fn white_edge(edges: &[u8], side: usize) -> bool {
    if side == 0 || edges.len() < side * 16 {
        return false;
    }

    edges[..side * 16].chunks_exact(side * 4).any(|edge| {
        let mut run = 0;

        edge.as_chunks::<4>().0.iter().any(|pixel| {
            run = if pixel[..3] == [255, 255, 255] { run + 1 } else { 0 };
            run >= WHITE_RUN
        })
    })
}
