//! The symbols' definitions: `data/defense/symbols.json`, milsymbol's parts written by
//! `scripts/dev/military-symbols.ts` (its header says what each table holds), and `data/defense/glyphs.json`, the
//! letters' outlines written by `scripts/dev/military-glyphs.py`. Read once, at the first symbol.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Deserialize;

/// The index that stands for nothing drawn
pub(super) const NONE: i32 = -1;

/// One value for every row, or one per row
#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Row {
    /// The same value whatever the row
    Same(i32),
    /// A value per row
    Each(Vec<i32>),
}

/// A text: the string, its x and y, its size, whether it is bold, its anchor (0 start, 1 middle, 2 end), whether
/// y is the middle of the lower-case letters rather than the baseline
#[derive(Clone, Deserialize)]
pub(super) struct Text(pub String, pub f64, pub f64, pub f64, pub u8, pub u8, pub u8);

/// A shape ready to fill and stroke
#[derive(Clone, Deserialize)]
pub(super) struct Shape {
    /// Its outline, an index in the paths
    #[serde(rename = "p")]
    pub path: Option<usize>,
    /// Or a circle: its center and radius
    #[serde(rename = "c")]
    pub circle: Option<[f64; 3]>,
    /// Or a text
    #[serde(rename = "t")]
    pub text: Option<Text>,
    /// Its fill color (`rrggbb` or `rrggbbaa`), none when not filled
    #[serde(rename = "f")]
    pub fill: Option<String>,
    /// Its stroke color, none when not stroked
    #[serde(rename = "s")]
    pub stroke: Option<String>,
    /// Its stroke's width
    #[serde(rename = "w")]
    pub width: Option<f64>,
    /// Its stroke's dashes
    #[serde(rename = "d")]
    pub dashes: Option<Vec<f64>>,
    /// Its stroke's ends: 1 round caps and joins, 2 square caps
    #[serde(rename = "r")]
    pub ends: Option<u8>,
    /// Its transform (a b c d e f), the identity when absent
    #[serde(rename = "m")]
    pub transform: Option<[f64; 6]>,
    /// The stroke's width as milsymbol was given it, when a scaled group made `width` differ
    #[serde(rename = "n")]
    pub given_width: Option<f64>,
}

impl Shape {
    /// The shape drawn smaller and moved (`scale`, then `x` and `y`), its stroke as wide as it was given: what
    /// milsymbol does to an equipment's icon beside its modifiers
    pub(super) fn shrink(&mut self, scale: f64, x: f64, y: f64) {
        let [a, b, c, d, e, f] = self.transform.unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

        self.transform = Some([scale * a, scale * b, scale * c, scale * d, scale * e + x, scale * f + y]);
        self.width = self.width.map(|width| self.given_width.unwrap_or(width) / scale);
    }
}

/// What a part of a symbol draws and the box it takes
#[derive(Clone)]
pub(super) struct Part {
    /// Its shapes drawn before the other parts'
    pub before: Vec<Shape>,
    /// Its shapes drawn after
    pub after: Vec<Shape>,
    /// Its box (x1, y1, x2, y2); a side it does not say leaves the symbol's as it is
    pub bounds: [Option<f64>; 4],
}

/// A code's frames (an index in the frame rows), its icon by row and its modifiers' set by row
type Entry = (usize, Row, Row);

/// MIL-STD-2525C's letter codes
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Letters {
    /// By scheme, dimension and function (`S-G-UCI---`); the icon is a part
    pub codes: HashMap<String, Entry>,
    /// For each row, the frame's part and the affiliation letter's part
    pub frame_rows: Vec<Vec<i32>>,
    /// By modifiers' set and modifier characters (`12:AD`): the part, then the anchor of a headquarters
    pub modifiers: HashMap<String, Vec<f64>>,
}

/// A symbol set of the numeric codes
#[derive(Deserialize)]
pub(super) struct SymbolSet {
    /// By entity (6 digits); the icon is a draw
    pub entities: HashMap<String, Entry>,
    /// The sector 1 modifiers' draws
    pub m1: HashMap<String, Row>,
    /// The sector 2 modifiers' draws
    pub m2: HashMap<String, Row>,
    /// The boxes of the icons larger than the frame's octagon
    pub boxes: HashMap<String, [f64; 4]>,
    /// What an entity's ending 95 to 98 adds
    pub support: HashMap<String, Row>,
}

/// MIL-STD-2525D and APP-6D's numeric codes
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Numbers {
    /// By symbol set (2 digits)
    pub sets: HashMap<String, SymbolSet>,
    /// For each row, the frame's part and the affiliation letter's part
    pub frame_rows: Vec<Vec<i32>>,
    /// By modifiers' set and the code's headquarters digit and amplifier (`12:215`)
    pub modifiers: HashMap<String, Vec<f64>>,
}

/// The symbols' tables
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Tables {
    /// A letter code's affiliations in the order of a row
    pub letter_affiliations: String,
    /// How many contexts and standard identities a numeric code's row counts
    pub contexts: usize,
    pub identities: usize,
    /// The land equipment whose icon keeps its size beside its modifiers
    pub keeps_size: Vec<u32>,
    /// The outlines: `M`, `L`, `Q`, `C`, `Z` and their absolute numbers
    pub paths: Vec<String>,
    draws: Vec<Vec<Shape>>,
    parts: Vec<(i32, i32, [Option<f64>; 4])>,
    pub letters: Letters,
    pub numbers: Numbers,
}

impl Tables {
    /// The shapes of a draw; none for the index of nothing
    pub(super) fn draw(&self, index: i32) -> &[Shape] {
        usize::try_from(index)
            .ok()
            .and_then(|index| self.draws.get(index))
            .map_or(&[], Vec::as_slice)
    }

    /// A part; none for the index of nothing
    pub(super) fn part(&self, index: i32) -> Option<Part> {
        let (before, after, bounds) = self.parts.get(usize::try_from(index).ok()?)?;

        Some(Part {
            before: self.draw(*before).to_vec(),
            after: self.draw(*after).to_vec(),
            bounds: *bounds,
        })
    }
}

/// A weight of the letters: for each character, its advance and its outline in font units, y up
pub(super) type Glyphs = HashMap<char, (f64, String)>;

/// The letters' outlines
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Font {
    /// Font units per text size
    pub units_per_em: f64,
    /// The height of the lower-case letters, font units
    pub x_height: f64,
    pub regular: Glyphs,
    pub bold: Glyphs,
}

/// The symbols' tables, read at the first call
pub(super) fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();

    TABLES.get_or_init(|| {
        serde_json::from_str(include_str!("../../../data/defense/symbols.json"))
            .expect("data/defense/symbols.json is written by scripts/dev/military-symbols.ts")
    })
}

/// The letters' outlines, read at the first text
pub(super) fn font() -> &'static Font {
    static FONT: OnceLock<Font> = OnceLock::new();

    FONT.get_or_init(|| {
        serde_json::from_str(include_str!("../../../data/defense/glyphs.json"))
            .expect("data/defense/glyphs.json is written by scripts/dev/military-glyphs.py")
    })
}
