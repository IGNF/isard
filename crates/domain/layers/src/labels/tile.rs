//! A vector tile's labels as its task gives them with the tile, from the same decoded layers (`MapLibre`'s
//! `worker_tile` makes its symbol buckets with the others): the candidates of its layers (`candidates`), their texts
//! shaped (`isard_graphic_engine::scene::text::shape`) with the glyphs of the ranges their fonts need, each label in the
//! arrays the symbol layers take (`placement::build`: anchors, boxes, styles, quads, paths).
//!
//! The glyph ranges are fetched through `Fetch` once per font and range and kept for every tile of the worker
//! (`GlyphRanges`); a task finds which ones its texts lack while it labels (`Lookup::advance`, `Lookup::glyph` noting
//! them), its host fetches them and runs it again: a worker's first tiles only.
//!
//! A worker has no glyph atlas: a glyph's quad names its glyph instead of its place there, its u0 the glyph's code point
//! and its v0 the number of its font in `TileLabels::fonts` (u1 and v1 its bitmap's size past them, as in the atlas);
//! the glyph atlas puts its place there. Icons are not laid out here yet (their sprite's index is not read): a label
//! of an icon alone is left out, a label with both keeps its text.

use super::candidates::{Candidate, LabelStyle, LabelTile, Overlap, Size, candidates};
use super::glyphs;
use super::placement::{LABEL_FLOATS, QUAD_FLOATS, flag};
use crate::vector_tiles::mvt::TileLayer;
use crate::xyz::download::download;
use glam::DVec2;
use isard_geodesy::crs::mercator;
use isard_graphic_engine::scene::text::{Anchor, Placed, TextLayout, TextPart, shape};
use isard_system::{Clock, Fetch, Priority};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::RwLock;

/// Code points per glyph range file
const RANGE: u32 = 256;

/// A font's glyph range: the font's name and its first code point
pub type GlyphRange = (String, u32);

/// The glyphs a worker has read, by font and code point, and the ranges it has asked for (read or not there)
#[derive(Debug, Default)]
pub struct Fonts {
    glyphs: HashMap<String, HashMap<u32, Placed>>,
    asked: HashSet<GlyphRange>,
}

/// The glyphs read, as a labelling looks them up: the ranges it needs and that were not asked for yet noted
struct Lookup<'a> {
    fonts: &'a Fonts,
    missing: RefCell<HashSet<GlyphRange>>,
}

impl Lookup<'_> {
    /// A character's glyph in a font (its place in no atlas), None if the font lacks it; a range not asked for yet is
    /// noted as missing
    fn glyph(&self, font: &str, c: char) -> Option<Placed> {
        let found = self.fonts.glyphs.get(font).and_then(|g| g.get(&u32::from(c))).copied();

        if found.is_none() {
            let range = (font.to_owned(), u32::from(c) / RANGE * RANGE);

            if !self.fonts.asked.contains(&range) {
                self.missing.borrow_mut().insert(range);
            }
        }

        found
    }

    /// How far a character moves the pen in a font (pixels at 24 px a em), None if the font lacks it
    fn advance(&self, font: &str, c: char) -> Option<f64> {
        self.glyph(font, c).map(|g| f64::from(g.advance))
    }
}

/// A worker's glyph ranges, fetched from the style's `glyphs` URL as its tiles' labels need them and kept for all of
/// them
#[derive(Debug)]
pub struct GlyphRanges {
    /// The style's `glyphs`: `{fontstack}` and `{range}` replaced
    url: String,
    fonts: RwLock<Fonts>,
}

impl GlyphRanges {
    /// None read yet, from `url`
    #[must_use]
    pub fn new(url: &str) -> Self {
        Self {
            url: url.to_owned(),
            fonts: RwLock::new(Fonts::default()),
        }
    }

    /// The URL of a range
    fn range_url(&self, (font, start): &GlyphRange) -> String {
        self.url
            .replace("{fontstack}", &percent_encoded(font))
            .replace("{range}", &format!("{start}-{}", start + RANGE - 1))
    }

    /// Fetches `ranges` and keeps their glyphs; a range missing or malformed stays without glyphs (its characters
    /// blank), not asked for again
    pub async fn load<F: Fetch<Body: AsRef<[u8]>>>(&self, fetch: &F, clock: &impl Clock, ranges: &[GlyphRange]) {
        for range in ranges {
            let url = self.range_url(range);
            let read = match download(fetch, clock, &url, Priority::Auto).await {
                Ok(Some(body)) => glyphs::read(body.as_ref()).unwrap_or_default(),
                _ => Vec::new(),
            };
            let Ok(mut fonts) = self.fonts.write() else {
                return;
            };
            let font = fonts.glyphs.entry(range.0.clone()).or_default();

            for g in read {
                font.insert(g.id, g.placed(None));
            }
            fonts.asked.insert(range.clone());
        }
    }

    /// The labels of a tile's decoded `layers` with the glyphs read so far, and the ranges they lacked (empty: the
    /// labels are complete). `within`: the Mercator box (min, max) of a tile past the source's deepest level, cut from
    /// `tile`, which keeps the labels placed in it alone (its neighbours have the others)
    #[must_use]
    pub fn label(
        &self,
        style: &LabelStyle,
        layers: &[TileLayer],
        tile: &LabelTile,
        within: Option<[DVec2; 2]>,
    ) -> (TileLabels, Vec<GlyphRange>) {
        let Ok(read) = self.fonts.read() else {
            return (TileLabels::default(), Vec::new());
        };
        let fonts = Lookup {
            fonts: &read,
            missing: RefCell::default(),
        };
        let mut found = candidates(style, layers, tile, |font, c| fonts.advance(font, c));

        if let Some([lo, hi]) = within {
            found.retain(|c| {
                let at = mercator(c.at.x, c.at.y);

                at.cmpge(lo).all() && at.cmplt(hi).all()
            });
        }

        let labels = shaped(&found, &fonts);
        let missing = fonts.missing.take().into_iter().collect();

        (labels, missing)
    }
}

/// A font's name in a URL (`encodeURIComponent`'s escapes)
fn percent_encoded(name: &str) -> String {
    name.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// A tile's labels as the symbol layers take them (`placement::build`), each array per label in the same order
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TileLabels {
    /// Each label's style layer (its index in the style): the higher ones are placed first
    pub layers: Vec<u32>,
    /// Their anchors (Mercator x, y)
    pub anchors: Vec<f64>,
    /// Their texts' collision boxes (CSS pixels from the anchor)
    pub boxes: Vec<f32>,
    /// Their styles (`LABEL_FLOATS` each)
    pub styles: Vec<f32>,
    /// Their glyphs' quads (`QUAD_FLOATS` each, first their label's number in the tile), each naming its glyph (u0
    /// its code point, v0 its font's number in `fonts`)
    pub quads: Vec<f32>,
    /// Per label, the line its text follows: its number of points, its anchor's index among them, the points
    /// (Mercator); 0, 0 for a text that follows none
    pub paths: Vec<f64>,
    /// The fonts the quads name
    pub fonts: Vec<String>,
}

/// Where a candidate is labelled: its point, or the middle of its line (`line_middle`)
struct Place {
    at: DVec2,
    /// The direction of its line there (longitude, latitude)
    along: Option<DVec2>,
    /// Its line with its anchor put in, and the anchor's index there
    path: Vec<DVec2>,
    path_anchor: usize,
}

/// The middle of a line, measured in Mercator as the map draws it: the point, the direction of its segment, and the
/// line with the point put in. A line of no length: its first point, no direction
fn line_middle(line: &[DVec2]) -> Option<Place> {
    let merc: Vec<DVec2> = line.iter().map(|p| mercator(p.x, p.y)).collect();
    let segments: Vec<f64> = merc.windows(2).map(|w| w[0].distance(w[1])).collect();
    let mut rest = segments.iter().sum::<f64>() / 2.0;

    for (i, &d) in segments.iter().enumerate() {
        let (a, b) = (line[i], line[i + 1]);

        if d >= rest && d > 0.0 {
            let at = a + (b - a) * (rest / d);
            let mut path = line.to_vec();

            path.insert(i + 1, at);

            return Some(Place {
                at,
                along: Some(b - a),
                path,
                path_anchor: i + 1,
            });
        }
        rest -= d;
    }

    line.first().map(|&at| Place {
        at,
        along: Some(DVec2::ZERO),
        path: Vec::new(),
        path_anchor: 0,
    })
}

/// Where a candidate is labelled, as the page placed it: the middle of the line around a text that follows it, of a
/// short line along a line's direction (its middle the candidate's place), or its point
fn place_of(c: &Candidate) -> Option<Place> {
    match (&c.path, c.along) {
        (Some(path), _) => line_middle(path),
        (None, Some(along)) => line_middle(&[c.at - along / 2.0, c.at + along / 2.0]),
        (None, None) => Some(Place {
            at: c.at,
            along: None,
            path: Vec::new(),
            path_anchor: 0,
        }),
    }
}

/// The flags of an overlap rule: allowed to overlap, ignored by the placement
fn overlap_flags(overlap: Overlap, allow: u32, ignore: u32) -> u32 {
    match overlap {
        Overlap::Never => 0,
        Overlap::Allow => allow,
        Overlap::Ignore => ignore,
        Overlap::Always => allow | ignore,
    }
}

/// A size's value between its stops at `zoom`, held past them
fn size_at(stops: &[[f64; 2]], zoom: f64) -> f64 {
    let (Some(first), Some(last)) = (stops.first(), stops.last()) else {
        return 0.0;
    };

    if zoom <= first[0] {
        return first[1];
    }

    stops.windows(2).find(|w| zoom <= w[1][0]).map_or(last[1], |w| {
        let [[z0, v0], [z1, v1]] = [w[0], w[1]];

        v0 + (v1 - v0) * (zoom - z0) / (z1 - z0)
    })
}

/// A size as the labels' styles hold it: four zooms then four values, more stops resampled at four zooms over their
/// range, a number the same at every zoom
fn four_stops(size: &Size, over: f64) -> [f32; 8] {
    let stops: Vec<[f64; 2]> = match size {
        Size::Fixed(v) => {
            return [
                0.0,
                0.0,
                0.0,
                0.0,
                (v / over) as f32,
                (v / over) as f32,
                (v / over) as f32,
                (v / over) as f32,
            ];
        }
        Size::Stops(s) if s.len() > 4 => {
            let (z0, z1) = (s[0][0], s[s.len() - 1][0]);

            (0..4)
                .map(|k| {
                    let z = z0 + (z1 - z0) * f64::from(k) / 3.0;

                    [z, size_at(s, z)]
                })
                .collect()
        }
        Size::Stops(s) => s.clone(),
    };
    let at = |k: usize| {
        stops
            .get(k.min(stops.len().saturating_sub(1)))
            .copied()
            .unwrap_or_default()
    };

    [
        at(0)[0] as f32,
        at(1)[0] as f32,
        at(2)[0] as f32,
        at(3)[0] as f32,
        (at(0)[1] / over) as f32,
        (at(1)[1] / over) as f32,
        (at(2)[1] / over) as f32,
        (at(3)[1] / over) as f32,
    ]
}

/// The size a text is shaped at: its largest; the engine scales it by its zoom stops
fn shaped_size(size: &Size) -> f64 {
    match size {
        Size::Fixed(v) => *v,
        Size::Stops(s) => s.iter().map(|&[_, v]| v).fold(1e-6, f64::max),
    }
}

/// A text's number for the engine to tell texts apart, the same for the same text in every tile and worker: 24 bits of
/// its hash (FNV-1a), exact as a float, from 1
fn text_number(text: &str) -> f32 {
    let hash = text
        .bytes()
        .fold(0x811c_9dc5_u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));

    ((hash & 0x00ff_ffff) + 1) as f32
}

/// The candidates' texts shaped and laid out as the symbol layers take them
fn shaped(found: &[Candidate], fonts: &Lookup) -> TileLabels {
    let mut out = TileLabels::default();
    let mut font_numbers: HashMap<&str, u32> = HashMap::new();
    let unit = four_stops(&Size::Fixed(1.0), 1.0);

    for c in found {
        if c.text.is_empty() {
            continue;
        }

        let next = font_numbers.len() as u32;
        let font = *font_numbers.entry(c.font.as_str()).or_insert(next);

        if font == next {
            out.fonts.push(c.font.clone());
        }

        let size = shaped_size(&c.size);
        let layout = TextLayout {
            size,
            // Along a line, one line of text (`MapLibre` does not wrap it)
            max_width: if c.text_along { f64::INFINITY } else { c.max_width },
            line_height: c.line_height,
            anchor: Anchor::from_name(&c.anchor),
            offset: c.offset,
        };
        let part = [TextPart {
            text: c.text.as_str(),
            scale: 1.0,
            font: (c.font.as_str(), font),
        }];
        // Each glyph named by its code point and its font's number
        let glyph = |(name, number): (&str, u32), ch: char| {
            fonts.glyph(name, ch).map(|g| Placed {
                at: Some((u32::from(ch), number)),
                ..g
            })
        };
        let (Some(text), Some(place)) = (shape(&part, glyph, &layout), place_of(c)) else {
            continue;
        };
        let label = (out.layers.len()) as f32;
        let at = mercator(place.at.x, place.at.y);
        // The text along its line, kept upright, following its bends (an icon would keep it straight)
        let direction = match place.along {
            Some(along) if c.text_along => mercator(place.at.x + along.x, place.at.y + along.y) - at,
            _ => DVec2::ZERO,
        };
        let curved = c.text_along && place.path.len() >= 2;
        let mut flags = overlap_flags(c.overlap, flag::TEXT_ALLOW_OVERLAP, flag::TEXT_IGNORE_PLACEMENT)
            | if c.text_optional { flag::TEXT_OPTIONAL } else { 0 }
            | flag::TEXT;

        if direction != DVec2::ZERO && c.text_along {
            flags |= flag::TEXT_ALONG | if curved { flag::TEXT_CURVED } else { 0 };
        }
        if curved {
            out.paths.extend([place.path.len() as f64, place.path_anchor as f64]);
            out.paths
                .extend(place.path.iter().flat_map(|p| mercator(p.x, p.y).to_array()));
        } else {
            out.paths.extend([0.0, 0.0]);
        }

        // The collision box: the ink, with the halo and a little room
        let pad = (c.halo_width + 1.0) as f32;
        let repeat = c.repeat.unwrap_or(0.0).max(0.0);
        let mut style = [0f32; LABEL_FLOATS];
        let rgba = |color: [f64; 4]| color.map(|v| v as f32);

        style[..4].copy_from_slice(&rgba(c.color.0));
        style[4..8].copy_from_slice(&rgba(c.halo_color.0));
        style[8] = c.halo_width as f32;
        style[9] = flags as f32;
        style[10..12].copy_from_slice(&[direction.x as f32, direction.y as f32]);
        style[12..20].copy_from_slice(&four_stops(&c.size, size));
        style[28..36].copy_from_slice(&unit);
        style[36] = c.height.unwrap_or(0.0).max(0.0) as f32;
        style[37] = if repeat > 0.0 { text_number(&c.text) } else { 0.0 };
        style[38] = repeat as f32;

        out.layers.push(c.layer as u32);
        out.anchors.extend([at.x, at.y]);
        out.boxes.extend([
            text.bounds[0] - pad,
            text.bounds[1] - pad,
            text.bounds[2] + pad,
            text.bounds[3] + pad,
        ]);
        out.styles.extend(style);
        for mut quad in text.quads {
            quad[0] = label;
            out.quads.extend(quad);
        }
    }
    debug_assert_eq!(out.quads.len() % QUAD_FLOATS, 0);

    out
}

/// A tile's labels, their glyph ranges fetched first when its texts lack some: the worker's first tiles of a font
/// label twice
pub async fn label_with_glyphs<F: Fetch<Body: AsRef<[u8]>>>(
    (fetch, clock): (&F, &impl Clock),
    glyphs: &GlyphRanges,
    style: &LabelStyle,
    layers: &[TileLayer],
    tile: &LabelTile,
) -> TileLabels {
    let (labels, missing) = glyphs.label(style, layers, tile, None);

    if missing.is_empty() {
        return labels;
    }
    glyphs.load(fetch, clock, &missing).await;

    glyphs.label(style, layers, tile, None).0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_labelled_at_its_middle_in_mercator() {
        let line = [DVec2::new(0.0, 0.0), DVec2::new(1.0, 0.0), DVec2::new(3.0, 0.0)];
        let place = line_middle(&line).expect("a middle");

        assert!((place.at.x - 1.5).abs() < 1e-9);
        assert_eq!(place.path_anchor, 2);
        assert_eq!(place.path.len(), 4);
        assert_eq!(place.along, Some(DVec2::new(2.0, 0.0)));
    }

    #[test]
    fn sizes_keep_four_stops_their_values_over_the_shaped_size() {
        assert_eq!(
            four_stops(&Size::Fixed(16.0), 16.0),
            [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0]
        );

        let stops = Size::Stops(vec![
            [10.0, 8.0],
            [12.0, 10.0],
            [14.0, 12.0],
            [16.0, 14.0],
            [19.0, 16.0],
        ]);

        assert_eq!(shaped_size(&stops), 16.0);
        assert_eq!(four_stops(&stops, 16.0)[..4], [10.0, 13.0, 16.0, 19.0]);
        assert_eq!(four_stops(&stops, 16.0)[7], 1.0);
    }

    #[test]
    fn a_font_name_is_escaped_as_in_a_url() {
        assert_eq!(
            percent_encoded("Noto Sans Regular,Arial"),
            "Noto%20Sans%20Regular%2CArial"
        );
        assert_eq!(text_number("Rue de Rivoli"), text_number("Rue de Rivoli"));
        assert_ne!(text_number("Rue de Rivoli"), text_number("Rue du Bac"));
    }
}
