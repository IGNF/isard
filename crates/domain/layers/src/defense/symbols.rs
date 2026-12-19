//! Military symbols drawn from their code: a unit's, an equipment's or an installation's symbol of MIL-STD-2525 and
//! APP-6 as an image, in a browser and natively alike, without a JavaScript library (a field terminal has none).
//!
//! A symbol is put together from parts, as milsymbol does (the free reference these symbols are checked against):
//! its frame by affiliation and dimension, its icon, its modifiers (echelon, headquarters' staff, task force, feint,
//! mobility) and its affiliation's letter (an exercise's `X`). The parts are data (`tables`, written from milsymbol
//! by `scripts/dev/military-symbols.ts`); this module chooses them from the code, lays them out and `raster` fills
//! and strokes them. What is drawn and what is not yet: the crate's `README.md`.

mod raster;
mod tables;

use tables::{Modifier, NONE, Outline, Part, Row, Shape, Tables};

use std::collections::HashMap;

use super::sidc::Sidc;

pub use super::symbol_images::SymbolImage;
use super::symbol_images::SymbolImageProvider;

/// isard's own symbols as the provider of a layer's images (`symbol_images`): what a native application gives when
/// it has no provider of its own. A symbol's fields (its designation, its higher formation) are not drawn
#[derive(Clone, Copy, Debug, Default)]
pub struct DrawnSymbols;

impl SymbolImageProvider for DrawnSymbols {
    fn symbol_image(&mut self, sidc: &str, size: f64, _fields: &str) -> Option<SymbolImage> {
        image(sidc, size)
    }
}

/// A symbol laid out in milsymbol's units (a frame is about 150 wide), before its size is chosen
struct Layout {
    /// What to fill and stroke, in order
    shapes: Vec<Shape>,
    /// The corner of the image
    origin: [f64; 2],
    width: f64,
    height: f64,
    /// Where the symbol stands
    anchor: [f64; 2],
}

/// The margin around a symbol's box: milsymbol's, the width of a frame's line
const MARGIN: f64 = 4.0;

/// The icon's box when it stays within the frame's octagon
const OCTAGON: [f64; 4] = [50.0, 50.0, 150.0, 150.0];

/// The symbol of a code as an image, `size` being milsymbol's (a frame's icon is `size` pixels across; the image
/// is larger). The code is MIL-STD-2525C's letters or MIL-STD-2525D's 20 digits. None for a code not drawn here:
/// another form, a function or an entity not known, a status other than present and planned
#[must_use]
pub fn image(sidc: &str, size: f64) -> Option<SymbolImage> {
    if !(size.is_finite() && size > 0.0) {
        return None;
    }

    drawn(&layout(sidc, None)?, size)
}

/// A deliberate fault in a symbol's drawing. Only the test that compares the symbols with milsymbol's draws one
/// (`tests/defense_symbols.rs`), to show that its comparison refuses each of them
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub enum Fault {
    /// The icon without its shape of this rank
    IconShapeMissing(usize),
    /// The icon's text of this rank without its last letter
    LetterMissing(usize),
    /// The modifier (echelon, headquarters' staff, task force) not drawn, its room in the image kept
    ModifierMissing,
    /// Every fill of the first color painted in the second
    Fill([u8; 4], [u8; 4]),
}

/// A symbol drawn with a fault, as `image` draws it otherwise. None also when the symbol has nothing the fault
/// would change: no shape or text of that rank, no modifier, no fill of that color
#[doc(hidden)]
#[must_use]
pub fn image_with_fault(sidc: &str, size: f64, fault: Fault) -> Option<SymbolImage> {
    drawn(&layout(sidc, Some(fault))?, size)
}

/// A symbol laid out drawn at a size
fn drawn(layout: &Layout, size: f64) -> Option<SymbolImage> {
    let scale = size / 100.0;
    let width = (layout.width * scale).ceil() as u32;
    let height = (layout.height * scale).ceil() as u32;
    let rgba = raster::draw(&layout.shapes, layout.origin, scale, width, height)?;

    Some(SymbolImage {
        width,
        height,
        anchor: [
            (layout.anchor[0] - layout.origin[0]) * scale,
            (layout.anchor[1] - layout.origin[1]) * scale,
        ],
        rgba,
    })
}

/// A symbol's parts in milsymbol's order: its frame, its icon, its modifier, its affiliation's letter
type Parts = [Option<Part>; 4];

/// The symbol of a code laid out, with a fault when a test asks for one
fn layout(sidc: &str, fault: Option<Fault>) -> Option<Layout> {
    let tables = tables::tables();
    let (mut parts, anchor) = match Sidc::read(sidc)? {
        Sidc::Letters(code) => letter_parts(tables, &code)?,
        Sidc::Digits(code) => digit_parts(tables, &code)?,
    };

    if let Some(fault) = fault {
        fault.spoil(&mut parts)?;
    }

    let parts: Vec<Part> = parts.into_iter().flatten().collect();

    // milsymbol's order: what each part draws first, the last part's first, then what each draws after
    let shapes = parts
        .iter()
        .rev()
        .flat_map(|part| &part.before)
        .chain(parts.iter().flat_map(|part| &part.after))
        .cloned()
        .collect();
    // The box that holds every part, from the middle of the symbol
    let mut bounds = [100.0_f64; 4];

    for part in &parts {
        let [x1, y1, x2, y2] = part.bounds;

        bounds[0] = bounds[0].min(x1.unwrap_or(bounds[0]));
        bounds[1] = bounds[1].min(y1.unwrap_or(bounds[1]));
        bounds[2] = bounds[2].max(x2.unwrap_or(bounds[2]));
        bounds[3] = bounds[3].max(y2.unwrap_or(bounds[3]));
    }

    Some(Layout {
        shapes,
        origin: [bounds[0] - MARGIN, bounds[1] - MARGIN],
        width: bounds[2] - bounds[0] + 2.0 * MARGIN,
        height: bounds[3] - bounds[1] + 2.0 * MARGIN,
        anchor: anchor.unwrap_or([100.0, 100.0]),
    })
}

/// A modifier's part and, for a headquarters, where its staff stands: the entry of a modifiers' table, by the set
/// of the code's frame (a row's value) and the code's modifier characters
fn modifier(
    tables: &Tables,
    of: &HashMap<(u32, [u8; 3]), Modifier>,
    set: i32,
    value: [u8; 3],
) -> (Option<Part>, Option<[f64; 2]>) {
    u32::try_from(set)
        .ok()
        .and_then(|set| of.get(&(set, value)))
        .map_or((None, None), |(part, anchor)| (tables.part(*part), *anchor))
}

/// The parts of a letter code (frame, icon, modifiers, affiliation's letter) and the anchor when it is not the
/// middle of the symbol
fn letter_parts(tables: &Tables, code: &str) -> Option<(Parts, Option<[f64; 2]>)> {
    let code = code.as_bytes();
    let affiliation = tables
        .letter_affiliations
        .iter()
        .position(|letter| *letter == code[1])?;
    // The status: present (the default), anticipated or planned; the conditions (damaged, destroyed) are not drawn
    let planned = match code[3] {
        b'P' | b'-' => 0,
        b'A' => 1,
        _ => return None,
    };
    let row = affiliation * 2 + planned;
    let letters = &tables.letters;
    // The scheme, the dimension and the function
    let key = [code[0], code[2], code[4], code[5], code[6], code[7], code[8], code[9]];
    let (frames, icons, modifiers) = letters.codes.get(&key)?;
    let frames = letters.frame_rows.get(*frames)?;
    let (modifier, anchor) = modifier(tables, &letters.modifiers, modifiers.at(row), [code[10], code[11], 0]);
    let parts = [
        tables.part(*frames.get(row * 2)?),
        tables.part(icons.at(row)),
        modifier,
        tables.part(*frames.get(row * 2 + 1)?),
    ];

    Some((parts, anchor))
}

/// The parts of a numeric code and the anchor when it is not the middle of the symbol
fn digit_parts(tables: &Tables, code: &str) -> Option<(Parts, Option<[f64; 2]>)> {
    let digit = |index: usize| usize::from(code.as_bytes()[index] - b'0');
    let (context, identity, status) = (digit(2), digit(3), digit(6));

    // MIL-STD-2525D and APP-6D's codes; a status beyond present and planned (a condition) is not drawn
    if &code[..2] != "10" || context >= tables.contexts || identity >= tables.identities || status > 1 {
        return None;
    }

    let row = (context * tables.identities + identity) * 2 + status;
    let numbers = &tables.numbers;
    let bytes = code.as_bytes();
    let key = |from: usize| -> [u8; 2] { [bytes[from], bytes[from + 1]] };
    let set = numbers.sets.get(&key(4))?;
    let entity: [u8; 6] = std::array::from_fn(|index| bytes[10 + index]);
    let (sector1, sector2) = (key(16), key(18));
    // An entity ending in 95 to 98 is its kind (the same ending in 00) with a headquarters or support mark
    let (frames, icon, modifiers) = set.entities.get(&entity).or_else(|| {
        ([entity[4], entity[5]] >= *b"95")
            .then(|| {
                set.entities
                    .get(&[entity[0], entity[1], entity[2], entity[3], b'0', b'0'])
            })
            .flatten()
    })?;
    let mut shapes = tables.draw(icon.at(row)).to_vec();

    // Land equipment's icon is drawn smaller beside its sector modifiers, and its lines as wide as they were
    // given, except the icons that leave room already
    if &code[4..6] == "15" && !tables.keeps_size.contains(&code[10..16].parse().ok()?) {
        let (scale, x, y) = match (&sector1 != b"00", &sector2 != b"00") {
            (true, true) => (0.45, 55.0, 55.0),
            (false, true) => (0.7, 30.0, 20.0),
            (true, false) => (0.7, 30.0, 40.0),
            (false, false) => (1.0, 0.0, 0.0),
        };

        for shape in &mut shapes {
            shape.shrink(scale, x, y);
        }
    }
    if let Some(support) = set.support.get(&key(14)) {
        shapes.extend_from_slice(tables.draw(support.at(row)));
    }
    for (sector, of) in [(sector1, &set.m1), (sector2, &set.m2)] {
        if &sector != b"00" {
            shapes.extend_from_slice(tables.draw(of.get(&sector)?.at(row)));
        }
    }

    let icon = (!shapes.is_empty()).then(|| Part {
        before: Vec::new(),
        after: shapes,
        bounds: set.boxes.get(&entity).copied().unwrap_or(OCTAGON).map(Some),
    });
    let frames = numbers.frame_rows.get(*frames)?;
    let (modifier, anchor) = modifier(
        tables,
        &numbers.modifiers,
        modifiers.at(row),
        [bytes[7], bytes[8], bytes[9]],
    );
    let parts = [
        tables.part(*frames.get(row * 2)?),
        icon,
        modifier,
        tables.part(*frames.get(row * 2 + 1)?),
    ];

    Some((parts, anchor))
}

impl Fault {
    /// The fault made in a symbol's parts; none when they have nothing it would change
    fn spoil(self, parts: &mut Parts) -> Option<()> {
        let [_, icon, modifier, _] = parts;

        match self {
            Self::IconShapeMissing(rank) => {
                let icon = icon.as_mut()?;

                if rank < icon.before.len() {
                    icon.before.remove(rank);
                } else {
                    let rank = rank - icon.before.len();

                    (rank < icon.after.len()).then(|| icon.after.remove(rank))?;
                }
            }
            Self::LetterMissing(rank) => {
                let icon = icon.as_mut()?;
                let text = icon
                    .before
                    .iter_mut()
                    .chain(&mut icon.after)
                    .filter_map(|shape| match &mut shape.outline {
                        Outline::Text(text) => Some(text),
                        _ => None,
                    })
                    .nth(rank)?;

                text.string.pop()?;
            }
            Self::ModifierMissing => {
                let modifier = modifier.as_mut()?;

                (!(modifier.before.is_empty() && modifier.after.is_empty())).then_some(())?;
                modifier.before.clear();
                modifier.after.clear();
            }
            Self::Fill(from, to) => {
                let mut painted = false;

                for part in parts.iter_mut().flatten() {
                    for shape in part.before.iter_mut().chain(&mut part.after) {
                        if shape.fill == Some(from) {
                            shape.fill = Some(to);
                            painted = true;
                        }
                    }
                }

                painted.then_some(())?;
            }
        }

        Some(())
    }
}

impl Row {
    /// The value of a row (an affiliation and status, or a context, identity and status)
    fn at(&self, row: usize) -> i32 {
        match self {
            Self::Same(value) => *value,
            Self::Each(values) => values.get(row).copied().unwrap_or(NONE),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_symbols_drawn_here_are_a_provider_of_the_layers_images() {
        let drawn = DrawnSymbols.symbol_image("SFGPUCI----D---", 60.0, r#"{"uniqueDesignation":"A"}"#);

        assert_eq!(drawn, image("SFGPUCI----D---", 60.0));
        assert!(drawn.is_some());
        assert_eq!(DrawnSymbols.symbol_image("unknown", 60.0, "{}"), None);
    }

    #[test]
    fn a_friendly_infantry_platoon_has_milsymbols_size_and_anchor() {
        // milsymbol 3.0.6, `new ms.Symbol('SFGPUCI----D---', { size: 100 })`: 158 × 135.5, anchor (79, 81.5)
        let symbol = layout("SFGPUCI----D---", None).unwrap();

        assert_eq!((symbol.width, symbol.height), (158.0, 135.5));
        assert_eq!(
            [symbol.anchor[0] - symbol.origin[0], symbol.anchor[1] - symbol.origin[1]],
            [79.0, 81.5]
        );
    }

    #[test]
    fn a_headquarters_stands_on_the_foot_of_its_staff() {
        // milsymbol 3.0.6, 'SHGPUCA---AH---': 152 × 292, anchor (4, 288)
        let symbol = layout("SHGPUCA---AH---", None).unwrap();

        assert_eq!((symbol.width, symbol.height), (152.0, 292.0));
        assert_eq!(
            [symbol.anchor[0] - symbol.origin[0], symbol.anchor[1] - symbol.origin[1]],
            [4.0, 288.0]
        );
    }

    #[test]
    fn a_code_not_drawn_gives_nothing() {
        // A tactical graphic, a function no table has, a destroyed unit, a size that is none
        assert!(image("GFGPGLB----KUSX", 30.0).is_none());
        assert!(image("SFGPZZZZZZ-----", 30.0).is_none());
        assert!(image("SFGXUCI--------", 30.0).is_none());
        assert!(image("SFGPUCI--------", 0.0).is_none());
    }

    #[test]
    fn an_image_has_its_pixels_and_some_are_drawn() {
        let symbol = image("10031000151211000000", 40.0).unwrap();

        assert_eq!(symbol.rgba.len(), (symbol.width * symbol.height * 4) as usize);
        assert!(symbol.rgba.as_chunks::<4>().0.iter().any(|pixel| pixel[3] == 255));
        assert!(symbol.rgba.as_chunks::<4>().0.iter().any(|pixel| pixel[3] == 0));
    }
}
