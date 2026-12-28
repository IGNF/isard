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
//! the glyph atlas puts its place there. The bitmaps of the glyphs the quads name come with the labels (`MapLibre`'s
//! worker gives each tile its glyphs too). An icon is laid out with its image's size from the sprite's index
//! (`LabelStyle::sprite`), at the image's own texels: the icon atlas adds the image's place.

use super::candidates::{Candidate, LabelStyle, LabelTile, Overlap, Size, candidates};
use super::glyphs::{self, Glyph};
use super::placement::{LABEL_FLOATS, QUAD_FLOATS, flag};
use crate::feature_layers::style::Stops;
use crate::mvt::TileLayer;
use crate::xyz::download::download;
use glam::DVec2;
use isard_geodesy::crs::mercator;
use isard_graphic_engine::renderer::glyph_atlas::GlyphAtlas;
use isard_graphic_engine::scene::text::{
    Anchor, IconFit, IconImage, IconLayout, Placed, Shaped, TextLayout, TextPart, layout_icon, shape,
};
use isard_system::retry::may_pass;
use isard_system::{Clock, Fetch, FetchError, IntoBytes, Priority};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::BuildHasher;
use std::sync::RwLock;

/// Code points per glyph range file
const RANGE: u32 = 256;

/// A font's glyph range: the font's name and its first code point
pub type GlyphRange = (String, u32);

/// How long a glyph range that failed for a passing reason is left alone, ms, twice as long after each failure, up to
/// `LONGEST_PAUSE`: short enough for a map opened on a poor link to get its texts, long enough for a server that is
/// down not to be asked by every tile (a choice, not a measurement)
const PAUSE: f64 = 5_000.0;
/// The longest pause between two requests of a glyph range, ms: a map left open finds its texts back within a minute
const LONGEST_PAUSE: f64 = 60_000.0;

/// What a glyph range asked for became
#[derive(Clone, Copy, Debug)]
struct Asked {
    /// When it may be asked for again, ms (`Clock::now`): never for one read or not there
    again: f64,
    /// How many times in a row it failed
    failures: i32,
}

/// The glyphs a worker has read, by font and code point, and the ranges it has asked for (read, not there, or failed)
#[derive(Debug, Default)]
pub struct Fonts {
    glyphs: HashMap<String, HashMap<u32, Glyph>>,
    asked: HashMap<GlyphRange, Asked>,
}

impl Fonts {
    /// The glyphs of a range, which is not asked for again
    pub fn add(&mut self, range: GlyphRange, read: Vec<Glyph>) {
        let font = self.glyphs.entry(range.0.clone()).or_default();

        for g in read {
            font.insert(g.id, g);
        }
        self.asked.insert(
            range,
            Asked {
                again: f64::INFINITY,
                failures: 0,
            },
        );
    }

    /// A range's file read, None for one that is not there: its characters stay blank then, the range not asked for
    /// again
    ///
    /// # Errors
    ///
    /// The file is malformed: its characters stay blank too
    pub fn read(&mut self, range: GlyphRange, file: Option<&[u8]>) -> Result<(), String> {
        let (glyphs, read) = match file.map(glyphs::read) {
            None => (Vec::new(), Ok(())),
            Some(Ok(glyphs)) => (glyphs, Ok(())),
            Some(Err(error)) => (Vec::new(), Err(error)),
        };

        self.add(range, glyphs);

        read
    }

    /// A range that failed at `now` (ms) for a reason that may pass (no answer, the server's own failure): its
    /// characters stay blank until it is asked for again, once the pause given back (ms) is over
    pub fn failed(&mut self, range: GlyphRange, now: f64) -> f64 {
        let asked = self.asked.entry(range).or_insert(Asked {
            again: now,
            failures: 0,
        });
        let pause = (PAUSE * f64::from(asked.failures).exp2()).min(LONGEST_PAUSE);

        asked.failures += 1;
        asked.again = now + pause;

        pause
    }
}

/// The glyphs read, as a labelling looks them up: the ranges it needs and that are to be asked for noted
struct Lookup<'a> {
    fonts: &'a Fonts,
    /// The time, ms: a range that failed is asked for again once its pause is over
    now: f64,
    missing: RefCell<HashSet<GlyphRange>>,
}

impl Lookup<'_> {
    /// A character's glyph in a font (its place in no atlas), None if the font lacks it; a range not asked for yet, or
    /// whose pause after a failure is over, is noted as missing
    fn glyph(&self, font: &str, c: char) -> Option<Placed> {
        let found = self
            .fonts
            .glyphs
            .get(font)
            .and_then(|g| g.get(&u32::from(c)))
            .map(|g| g.placed(None));

        if found.is_none() {
            let range = (font.to_owned(), u32::from(c) / RANGE * RANGE);

            if self.fonts.asked.get(&range).is_none_or(|asked| asked.again <= self.now) {
                self.missing.borrow_mut().insert(range);
            }
        }

        found
    }

    /// A glyph's bitmap (its ink and its buffer, a byte a texel), None if the font lacks it
    fn bitmap(&self, font: &str, code: u32) -> Option<&[u8]> {
        self.fonts
            .glyphs
            .get(font)
            .and_then(|g| g.get(&code))
            .map(|g| g.bitmap.as_slice())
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

    /// Fetches `ranges` and keeps their glyphs. A range that is not there, refused or malformed stays without glyphs
    /// (its characters blank), not asked for again; one that failed for a passing reason is after a pause
    /// (`Fonts::failed`). What to say in the console of those refused or malformed
    pub async fn load<F: Fetch<Body: IntoBytes>>(
        &self,
        fetch: &F,
        clock: &impl Clock,
        ranges: &[GlyphRange],
    ) -> Vec<String> {
        // All at once, not one after the other: a round trip each on a slow link
        let read = futures_util::future::join_all(ranges.iter().map(|range| async move {
            download(fetch, clock, &self.range_url(range), Priority::Auto)
                .await
                .map(|body| body.map(IntoBytes::into_bytes))
        }))
        .await;
        let Ok(mut fonts) = self.fonts.write() else {
            return Vec::new();
        };
        let mut warnings = Vec::new();

        for (range, answer) in ranges.iter().zip(read) {
            let said = match answer {
                Ok(file) => fonts.read(range.clone(), file.as_deref()),
                Err(error) => {
                    if passes(&error) {
                        fonts.failed(range.clone(), clock.now());
                    } else {
                        fonts.add(range.clone(), Vec::new());
                    }

                    Err(error.to_string())
                }
            };

            if let Err(error) = said {
                warnings.push(format!("isard: glyphs {}: {error}", self.range_url(range)));
            }
        }

        warnings
    }

    /// The labels of a tile's decoded `layers` with the glyphs read so far, and the ranges they lacked (empty: the
    /// labels are complete). `within`: the Mercator box (min, max) of a tile past the source's deepest level, cut from
    /// `tile`, which keeps the labels placed in it alone (its neighbours have the others). `now`: the
    /// time (ms) the ranges that failed are asked for again by
    #[must_use]
    pub fn label(
        &self,
        style: &LabelStyle,
        layers: &[TileLayer],
        tile: &LabelTile,
        within: Option<[DVec2; 2]>,
        now: f64,
    ) -> (TileLabels, Vec<GlyphRange>) {
        let Ok(read) = self.fonts.read() else {
            return (TileLabels::default(), Vec::new());
        };
        let fonts = Lookup {
            fonts: &read,
            now,
            missing: RefCell::default(),
        };
        let mut found = candidates(style, layers, tile, |font, c| fonts.advance(font, c));
        // Ranges the candidates' measures lacked are asked for with those of their shaping
        let measured_missing = fonts.missing.take();

        // The higher style layers first, each in the order it lists them: a tile's labels of a layer follow each other
        found.sort_by_key(|c| std::cmp::Reverse(c.layer));

        // Each numbered in that order before a tile past the source's deepest level keeps its own: the page puts the
        // labels of the tiles cut from one source tile back in that order (`MapLibre` places an overscaled tile's
        // symbols as its source lists them)
        let mut found: Vec<(u32, Candidate)> = (0..).zip(found).collect();

        if let Some([lo, hi]) = within {
            found.retain(|(_, c)| {
                let at = mercator(c.at.x, c.at.y);

                at.cmpge(lo).all() && at.cmplt(hi).all()
            });
        }

        let (labels, shaping_missing) = label_candidates((&read, now), &found, &style.sprite);
        let mut missing = measured_missing;

        missing.extend(shaping_missing);

        (labels, missing.into_iter().collect())
    }
}

/// Candidates shaped with the glyphs of `fonts` (at `now`, ms: `Fonts::failed`) and their icons laid out with
/// `sprite`'s images, as the symbol layers take them (`found`: each with its number in its tile's list), and the glyph
/// ranges their texts lacked (empty: the labels are complete)
#[must_use]
pub fn label_candidates<S: BuildHasher>(
    (fonts, now): (&Fonts, f64),
    found: &[(u32, Candidate)],
    sprite: &HashMap<String, IconImage, S>,
) -> (TileLabels, Vec<GlyphRange>) {
    let lookup = Lookup {
        fonts,
        now,
        missing: RefCell::default(),
    };
    let labels = shaped(found, &lookup, sprite);

    (labels, lookup.missing.take().into_iter().collect())
}

/// Whether a glyph range that failed may answer later: a passing reason, or a request that did not go to its end
fn passes(error: &FetchError) -> bool {
    may_pass(error) || matches!(error, FetchError::TimedOut | FetchError::Aborted)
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
    /// Each label's place in its source tile's labels (the tiles cut from one source tile share its numbering): a
    /// style layer's labels of those tiles are placed in that order
    pub ranks: Vec<u32>,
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
    /// The glyphs the quads name, each once: its font's number, its code point, its bitmap's width and height
    pub glyphs: Vec<u32>,
    /// Their bitmaps one after the other (a byte a texel)
    pub bitmaps: Vec<u8>,
    /// Each label's icon, its number in `icons` (-1: none); its quads are those of a negative scale, at the image's
    /// own texels
    pub label_icons: Vec<i32>,
    /// The sprite's images the icons show
    pub icons: Vec<String>,
}

/// Where a candidate is labelled, in Mercator: its point, or the middle of its line (`line_middle`)
struct Place {
    at: DVec2,
    /// The direction of its line there
    along: Option<DVec2>,
    /// Its line with its anchor put in, and the anchor's index there
    path: Vec<DVec2>,
    path_anchor: usize,
}

/// The middle of a line (longitudes and latitudes), measured in Mercator as the map draws it: the point, the direction of
/// its segment, and the line with the point put in. A line of no length: its first point, no direction
fn line_middle(line: &[DVec2]) -> Option<Place> {
    let mut line: Vec<DVec2> = line.iter().map(|p| mercator(p.x, p.y)).collect();
    let segments: Vec<f64> = line.windows(2).map(|w| w[0].distance(w[1])).collect();
    let mut rest = segments.iter().sum::<f64>() / 2.0;

    for (i, &d) in segments.iter().enumerate() {
        let (a, b) = (line[i], line[i + 1]);

        if d >= rest && d > 0.0 {
            let at = a + (b - a) * (rest / d);

            line.insert(i + 1, at);

            return Some(Place {
                at,
                along: Some(b - a),
                path: line,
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
            at: mercator(c.at.x, c.at.y),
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

/// A size as the labels' styles hold it: four zooms then four values, more stops resampled at four zooms over their
/// range, a number the same at every zoom
fn four_stops(size: &Size, over: f64) -> [f32; 8] {
    match size {
        Size::Fixed(v) => Stops::constant(v / over),
        Size::Stops(stops) => Stops::of(&stops.iter().map(|&[zoom, v]| [zoom, v / over]).collect::<Vec<_>>()),
    }
    .floats()
}

/// The size a text is shaped at: its largest; the engine scales it by its zoom stops
fn shaped_size(size: &Size) -> f64 {
    match size {
        Size::Fixed(v) => *v,
        Size::Stops(s) => s.iter().map(|&[_, v]| v).fold(1e-6, f64::max),
    }
}

/// A text's number in its style layer for the engine to tell labels apart (from one set of labels to the next, and a
/// text repeated in the layer), the same for the same layer and text in every tile and worker: 24 bits of their hash
/// (FNV-1a), exact as a float, from 1
fn text_number(layer: usize, text: &str) -> f32 {
    let hash = (layer as u64)
        .to_le_bytes()
        .into_iter()
        .chain(text.bytes())
        .fold(0x811c_9dc5_u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));

    ((hash & 0x00ff_ffff) + 1) as f32
}

/// Room round an icon's box, CSS pixels (`MapLibre`'s default `icon-padding`)
const ICON_PADDING: f32 = 2.0;

/// An icon laid out for a label: its quads, its box, its color, its scale's stops, its flags, whether it turns with the
/// map and whether it is stretched round its text
struct LabelIcon {
    quads: Vec<[f32; QUAD_FLOATS]>,
    bounds: [f32; 4],
    color: [f32; 4],
    scale: [f32; 8],
    flags: u32,
    turns: bool,
    fitted: bool,
}

/// A candidate's icon laid out with its sprite's image (at the image's own place: the icon atlas adds its place
/// there), beside its text or stretched round it; None without an icon or with an image the sprite lacks
fn laid_icon<S: BuildHasher>(
    c: &Candidate,
    sprite: &HashMap<String, IconImage, S>,
    text: Option<&Shaped>,
    text_scale: [f32; 8],
) -> Option<LabelIcon> {
    let icon = c.icon.as_ref()?;
    let image = sprite.get(&icon.image)?;
    let fit = IconFit::from_name(&icon.fit);
    let fitted = fit != IconFit::None && text.is_some();
    let size = if fitted { 1.0 } else { shaped_size(&icon.size) };
    let laid = layout_icon(
        image,
        &IconLayout {
            size,
            anchor: Anchor::from_name(&icon.anchor),
            offset: icon.offset,
            rotate: icon.rotate,
            fit,
            padding: icon.padding,
            text: text.map(|t| t.layout),
        },
    )?;
    let flags = flag::ICON
        | overlap_flags(icon.overlap, flag::ICON_ALLOW_OVERLAP, flag::ICON_IGNORE_PLACEMENT)
        | if icon.optional { flag::ICON_OPTIONAL } else { 0 }
        | if fitted { flag::ICON_UPRIGHT } else { 0 };
    let [r, g, b, a] = icon.color.0.map(|v| v as f32);
    let [x0, y0, x1, y1] = laid.bounds;

    Some(LabelIcon {
        quads: laid.quads,
        bounds: [
            x0 - ICON_PADDING,
            y0 - ICON_PADDING,
            x1 + ICON_PADDING,
            y1 + ICON_PADDING,
        ],
        color: [r, g, b, a * icon.opacity.clamp(0.0, 1.0) as f32],
        scale: if fitted {
            text_scale
        } else {
            four_stops(&icon.size, size)
        },
        flags,
        turns: icon.with_map,
        fitted,
    })
}

/// A label's line, as the symbol layers take it: its number of points, its anchor's index, its points (Mercator);
/// 0, 0 for a text that does not follow its bends
fn push_path(paths: &mut Vec<f64>, place: &Place, curved: bool) {
    if curved {
        paths.extend([place.path.len() as f64, place.path_anchor as f64]);
        paths.extend(place.path.iter().flat_map(DVec2::to_array));
    } else {
        paths.extend([0.0, 0.0]);
    }
}

/// A name's number in a tile's list (its fonts, its icons' images), the name added the first time
fn numbered<'a>(icons: &mut Vec<String>, numbers: &mut HashMap<&'a str, i32>, image: &'a str) -> i32 {
    let next = numbers.len() as i32;
    let number = *numbers.entry(image).or_insert(next);

    if number == next {
        icons.push(image.to_owned());
    }

    number
}

/// The bitmap of the glyph a quad names, once per tile, a glyph with ink only
fn add_bitmap(out: &mut TileLabels, added: &mut HashSet<(u32, u32)>, fonts: &Lookup, quad: &[f32; QUAD_FLOATS]) {
    let (code, number) = (quad[5] as u32, quad[6] as u32);

    if quad[7] > quad[5]
        && added.insert((number, code))
        && let Some(bitmap) = fonts.bitmap(&out.fonts[number as usize], code)
    {
        out.glyphs
            .extend([number, code, (quad[7] - quad[5]) as u32, (quad[8] - quad[6]) as u32]);
        out.bitmaps.extend_from_slice(bitmap);
    }
}

/// A label's style as the symbol layers take it (`LABEL_FLOATS`): its colors, its halo, its flags and direction, its
/// text's and its icon's sizes, its box and color, its height, its text's number and repeat distance
fn label_style(
    c: &Candidate,
    (halo, repeat): (f64, f64),
    (flags, direction): (u32, DVec2),
    text_scale: [f32; 8],
    icon: Option<&LabelIcon>,
) -> [f32; LABEL_FLOATS] {
    let mut style = [0f32; LABEL_FLOATS];
    let rgba = |color: [f64; 4]| color.map(|v| v as f32);

    style[..4].copy_from_slice(&rgba(c.color.0));
    style[4..8].copy_from_slice(&rgba(c.halo_color.0));
    style[8] = halo as f32;
    style[9] = flags as f32;
    style[10..12].copy_from_slice(&[direction.x as f32, direction.y as f32]);
    style[12..20].copy_from_slice(&text_scale);
    match icon {
        Some(i) => {
            style[20..24].copy_from_slice(&i.bounds);
            style[24..28].copy_from_slice(&i.color);
            style[28..36].copy_from_slice(&i.scale);
        }
        None => style[28..36].copy_from_slice(&four_stops(&Size::Fixed(1.0), 1.0)),
    }
    style[36] = c.height.unwrap_or(0.0).max(0.0) as f32;
    style[37] = text_number(c.layer, &c.text);
    style[38] = repeat as f32;

    style
}

/// A candidate's text in its runs, each font named with its number in the tile's list (`fonts`, the number of each
/// name in `numbers`)
fn text_parts<'a>(
    c: &'a Candidate,
    fonts: &mut Vec<String>,
    numbers: &mut HashMap<&'a str, i32>,
) -> Vec<TextPart<'a, (&'a str, u32)>> {
    let mut font = |name: &'a str| (name, numbered(fonts, numbers, name) as u32);

    if c.parts.is_empty() {
        return vec![TextPart {
            text: c.text.as_str(),
            scale: 1.0,
            font: font(c.font.as_str()),
        }];
    }

    c.parts
        .iter()
        .map(|part| TextPart {
            text: part.text.as_str(),
            scale: part.scale,
            font: font(part.font.as_str()),
        })
        .collect()
}

/// The candidates' texts shaped and their icons laid out as the symbol layers take them, with the glyphs their quads
/// name
fn shaped<S: BuildHasher>(
    found: &[(u32, Candidate)],
    fonts: &Lookup,
    sprite: &HashMap<String, IconImage, S>,
) -> TileLabels {
    let mut out = TileLabels::default();
    let mut font_numbers: HashMap<&str, i32> = HashMap::new();
    let mut icon_numbers: HashMap<&str, i32> = HashMap::new();
    let mut glyphs_named: HashSet<(u32, u32)> = HashSet::new();
    let mut text_quads: Vec<f32> = Vec::new();

    for (rank, c) in found {
        let size = shaped_size(&c.size);
        let layout = TextLayout {
            size,
            // Along a line, one line of text (`MapLibre` does not wrap it)
            max_width: if c.text_along { f64::INFINITY } else { c.max_width },
            line_height: c.line_height,
            anchor: Anchor::from_name(&c.anchor),
            offset: c.offset,
        };
        let parts = text_parts(c, &mut out.fonts, &mut font_numbers);
        // Each glyph named by its code point and its font's number
        let glyph = |(name, number): (&str, u32), ch: char| {
            fonts.glyph(name, ch).map(|g| Placed {
                at: Some((u32::from(ch), number)),
                ..g
            })
        };
        let Some(place) = place_of(c) else {
            continue;
        };
        let text = if c.text.is_empty() {
            None
        } else {
            shape(&parts, glyph, &layout).filter(|t| !t.quads.is_empty())
        };
        let text_scale = four_stops(&c.size, size);
        let icon = laid_icon(c, sprite, text.as_ref(), text_scale);

        if text.is_none() && icon.is_none() {
            continue;
        }

        let (label, at) = (out.layers.len() as f32, place.at);
        // The text along its line, kept upright; the icon turning with the map (along its line, or with the east at
        // a point), or with its text when stretched round it
        let text_along = c.text_along && place.along.is_some() && text.is_some();
        let icon_along = icon
            .as_ref()
            .is_some_and(|i| if i.fitted { text_along } else { i.turns });
        let direction = match place.along {
            Some(along) if text_along || icon_along => along,
            _ => DVec2::new(if icon_along { 1.0 } else { 0.0 }, 0.0),
        };
        // A text alone along its line follows its bends (with an icon, both stay straight)
        let curved = text_along && icon.is_none() && place.path.len() >= 2;
        let text_flags = overlap_flags(c.overlap, flag::TEXT_ALLOW_OVERLAP, flag::TEXT_IGNORE_PLACEMENT)
            | if c.text_optional { flag::TEXT_OPTIONAL } else { 0 }
            | if text.is_some() { flag::TEXT } else { 0 };
        let mut flags = text_flags | icon.as_ref().map_or(0, |i| i.flags);

        if direction != DVec2::ZERO {
            flags |= if text_along { flag::TEXT_ALONG } else { 0 }
                | if icon_along { flag::ICON_ALONG } else { 0 }
                | if curved { flag::TEXT_CURVED } else { 0 };
        }
        push_path(&mut out.paths, &place, curved);

        // The collision box: the ink, with the halo and a little room (no halo without a text)
        let halo = if text.is_some() { c.halo_width } else { 0.0 };
        let pad = (halo + 1.0) as f32;
        let repeat = if text.is_some() {
            c.repeat.unwrap_or(0.0).max(0.0)
        } else {
            0.0
        };
        let style = label_style(c, (halo, repeat), (flags, direction), text_scale, icon.as_ref());

        out.layers.push(c.layer as u32);
        out.ranks.push(*rank);
        out.anchors.extend([at.x, at.y]);
        out.boxes.extend(text.as_ref().map_or([0.0; 4], |t| {
            [
                t.bounds[0] - pad,
                t.bounds[1] - pad,
                t.bounds[2] + pad,
                t.bounds[3] + pad,
            ]
        }));

        let icon_number = icon.map_or(-1, |i| {
            // The icons under the texts
            for mut quad in i.quads {
                quad[0] = label;
                out.quads.extend(quad);
            }

            numbered(
                &mut out.icons,
                &mut icon_numbers,
                c.icon.as_ref().map_or("", |i| i.image.as_str()),
            )
        });

        out.label_icons.push(icon_number);
        out.styles.extend(style);
        for mut quad in text.map(|t| t.quads).unwrap_or_default() {
            quad[0] = label;
            add_bitmap(&mut out, &mut glyphs_named, fonts, &quad);
            text_quads.extend(quad);
        }
    }
    out.quads.extend(text_quads);
    debug_assert_eq!(out.quads.len() % QUAD_FLOATS, 0);

    out
}

/// A tile's labels, their glyph ranges fetched first when its texts lack some: the worker's first tiles of a font
/// label twice
pub async fn label_with_glyphs<F: Fetch<Body: IntoBytes>>(
    (fetch, clock): (&F, &impl Clock),
    glyphs: &GlyphRanges,
    style: &LabelStyle,
    layers: &[TileLayer],
    tile: &LabelTile,
) -> TileLabels {
    let (labels, missing) = glyphs.label(style, layers, tile, None, clock.now());

    if missing.is_empty() {
        return labels;
    }
    glyphs.load(fetch, clock, &missing).await;

    glyphs.label(style, layers, tile, None, clock.now()).0
}

/// A tile's quads (`TileLabels::quads`) moved to their places in the map's atlases, as the symbol layers draw them:
/// each glyph the tile gives (`glyphs`: its font's number in `fonts`, its code point, its bitmap's width and height;
/// `bitmaps` one after the other) added to `atlas`, which packs it, each glyph quad's texels moved from its code point
/// and font number to its glyph's place; each icon quad's from its image's corner (`icons`: x, y of each of the tile's
/// images in the icon atlas, negative for one not there; `label_icons`: each label's image among them). A quad whose
/// glyph or image has no place keeps no area
pub fn in_atlases(
    quads: &mut [f32],
    (fonts, glyphs, bitmaps): (&[String], &[u32], &[u8]),
    (label_icons, icons): (&[i32], &[i32]),
    atlas: &mut GlyphAtlas,
) {
    let glyph_places: HashMap<(u32, u32), (u32, u32)> = atlas
        .add_list(fonts, glyphs, bitmaps)
        .into_iter()
        .filter_map(|(glyph, place)| Some((glyph, place?)))
        .collect();

    let icon_place = |label: f32| {
        let image = usize::try_from(*label_icons.get(label as usize)?).ok()?;
        let (x, y) = (*icons.get(2 * image)?, *icons.get(2 * image + 1)?);

        (x >= 0 && y >= 0).then_some((x as u32, y as u32))
    };

    for quad in quads.as_chunks_mut::<QUAD_FLOATS>().0 {
        let icon = quad[9] < 0.0;
        let place = if icon {
            icon_place(quad[0])
        } else {
            glyph_places.get(&(quad[6] as u32, quad[5] as u32)).copied()
        };
        let Some((x, y)) = place else {
            quad[3] = 0.0;
            quad[4] = 0.0;
            continue;
        };
        // An icon's texels from its image's corner; a glyph's from its code point and font number to its place
        let (dx, dy) = if icon {
            (x as f32, y as f32)
        } else {
            (x as f32 - quad[5], y as f32 - quad[6])
        };

        quad[5] += dx;
        quad[6] += dy;
        quad[7] += dx;
        quad[8] += dy;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_that_failed_is_asked_for_again_after_a_pause_twice_as_long_each_time() {
        let mut fonts = Fonts::default();
        let range = ("f".to_owned(), 0);
        let asks = |fonts: &Fonts, now: f64| {
            let lookup = Lookup {
                fonts,
                now,
                missing: RefCell::default(),
            };

            assert!(lookup.glyph("f", 'a').is_none());

            !lookup.missing.take().is_empty()
        };

        assert!(asks(&fonts, 0.0));
        assert_eq!(fonts.failed(range.clone(), 0.0), 5_000.0);
        assert_eq!([4_999.0, 5_000.0].map(|now| asks(&fonts, now)), [false, true]);
        assert_eq!(fonts.failed(range.clone(), 5_000.0), 10_000.0);
        assert_eq!([14_999.0, 15_000.0].map(|now| asks(&fonts, now)), [false, true]);

        // Not there, or malformed: never again
        for file in [None, Some(&[0xff_u8][..])] {
            assert_eq!(fonts.read(range.clone(), file).is_err(), file.is_some());
            assert!(!asks(&fonts, 1e12));
        }
    }

    #[test]
    fn the_quads_move_to_their_glyphs_and_images_places_and_those_without_keep_no_area() {
        let mut atlas = GlyphAtlas::default();
        let fonts = ["Noto Sans Regular".to_owned()];
        // Glyph 65 of font 0, 2 × 2 texels of ink; glyph 66 named by a quad but not given
        let glyphs = [0, 65, 2, 2];
        let bitmaps = [255; 4];
        let quad = |label: f32, uv: [f32; 4], scale: f32| {
            [label, -1.0, -1.0, 1.0, 1.0, uv[0], uv[1], uv[2], uv[3], scale, 0.0]
        };
        let mut quads = [
            quad(0.0, [65.0, 0.0, 67.0, 2.0], 1.0),
            quad(0.0, [66.0, 0.0, 68.0, 2.0], 1.0),
            quad(0.0, [0.0, 0.0, 8.0, 8.0], -1.0),
            quad(1.0, [0.0, 0.0, 8.0, 8.0], -1.0),
        ]
        .concat();

        // Label 0 shows image 1 (at 16, 32 in the icon atlas), label 1 image 0 (not in the atlas)
        in_atlases(
            &mut quads,
            (&fonts, &glyphs, &bitmaps),
            (&[1, 0], &[-1, -1, 16, 32]),
            &mut atlas,
        );

        let (x, y) = atlas.place("Noto Sans Regular", 65).expect("a place");
        let quads = quads.as_chunks::<QUAD_FLOATS>().0;

        assert_eq!(quads[0][5..9], [x as f32, y as f32, x as f32 + 2.0, y as f32 + 2.0]);
        assert_eq!(quads[1][3..5], [0.0, 0.0]);
        assert_eq!(quads[2][5..9], [16.0, 32.0, 24.0, 40.0]);
        assert_eq!(quads[3][3..5], [0.0, 0.0]);
    }

    #[test]
    fn a_line_is_labelled_at_its_middle_in_mercator() {
        let line = [DVec2::new(0.0, 0.0), DVec2::new(1.0, 0.0), DVec2::new(3.0, 0.0)];
        let place = line_middle(&line).expect("a middle");

        assert!((place.at.x - mercator(1.5, 0.0).x).abs() < 1e-12);
        assert_eq!(place.path_anchor, 2);
        assert_eq!(place.path.len(), 4);
        assert!((place.along.expect("a direction").x - 2.0 / 360.0).abs() < 1e-12);
    }

    #[test]
    fn a_long_oblique_line_is_labelled_on_the_line_drawn() {
        let line = [DVec2::ZERO, DVec2::new(60.0, 60.0)];
        let place = line_middle(&line).expect("a middle");

        // The middle of the straight line between the two on a Mercator map: ln(tan(75°)) / 2 up,
        // 35.2644° N = atan(sinh(0.658479)), not 30° N
        assert!((place.at - (mercator(0.0, 0.0) + mercator(60.0, 60.0)) / 2.0).length() < 1e-12);
        assert!((isard_geodesy::crs::lon_lat(place.at).y - 35.2644).abs() < 1e-4);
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
    }

    #[test]
    fn a_text_number_tells_layers_and_texts_apart() {
        assert_eq!(text_number(3, "Rue de Rivoli"), text_number(3, "Rue de Rivoli"));
        assert_ne!(text_number(3, "Rue de Rivoli"), text_number(3, "Rue du Bac"));
        assert_ne!(text_number(3, "Opéra"), text_number(4, "Opéra"));
    }
}
