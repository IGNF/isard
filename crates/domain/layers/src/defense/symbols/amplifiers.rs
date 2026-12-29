//! A symbol's text amplifiers (its fields: designation, higher formation, date and time, quantity…) written around
//! its frame as milsymbol writes them (its `symbolfunctions/textfields.js`, after MIL-STD-2525 and APP-6): five
//! lines on the left of the frame and five on its right, the quantity above it, a headquarters element below it, a
//! special headquarters in it. Which field goes on which line depends on the symbol's dimension and on whether it
//! is a unit.

use super::tables::{self, Outline, Part, Shape, Text};

/// The text size of the fields, milsymbol's `infoSize`
const FONT_SIZE: f64 = 40.0;

/// The room between the frame and a text beside it
const SPACE: f64 = 20.0;

/// The texts' color: milsymbol's icon color, black
const BLACK: [u8; 4] = [0, 0, 0, 255];

/// The fields milsymbol looks for a text in, by its option names: when none has one, nothing is written. `country`,
/// which it writes beside others, is not among them: a symbol with a country alone goes without it, there as here
const NAMES: [&str; 26] = [
    "quantity",
    "reinforcedReduced",
    "staffComments",
    "additionalInformation",
    "evaluationRating",
    "combatEffectiveness",
    "signatureEquipment",
    "higherFormation",
    "hostile",
    "iffSif",
    "sigint",
    "uniqueDesignation",
    "type",
    "dtg",
    "altitudeDepth",
    "location",
    "speed",
    "specialHeadquarters",
    "platformType",
    "equipmentTeardownTime",
    "commonIdentifier",
    "auxiliaryEquipmentIndicator",
    "headquartersElement",
    "installationComposition",
    "guardedUnit",
    "specialDesignator",
];

/// A symbol's fields, as the layer's provider is given them: a JSON object of texts by milsymbol's option names
pub(super) struct Fields(serde_json::Map<String, serde_json::Value>);

impl Fields {
    /// The fields of a JSON object; none from a text that is not one. A value that is not a text is left out
    pub(super) fn read(json: &str) -> Self {
        Self(serde_json::from_str(json).unwrap_or_default())
    }

    /// A field's text, empty when absent
    fn get(&self, name: &str) -> &str {
        self.0.get(name).and_then(serde_json::Value::as_str).unwrap_or("")
    }

    /// The texts of some fields that have one, joined by slashes, as one line holds them
    fn joined(&self, names: &[&str]) -> String {
        names
            .iter()
            .map(|name| self.get(name))
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("/")
    }
}

/// The dimension a symbol's fields are laid out for (milsymbol's `baseDimension`)
#[derive(Clone, Copy)]
pub(super) enum Dimension {
    Air,
    Ground,
    Sea,
    Subsurface,
}

/// What of a symbol chooses its fields' lines
#[derive(Clone, Copy)]
pub(super) struct Kind {
    /// A letter code: laid out as on the ground whatever its dimension
    pub letters: bool,
    pub dimension: Dimension,
    /// A unit (or an activity) rather than an equipment or an installation
    pub unit: bool,
    pub activity: bool,
}

/// The width milsymbol counts for a text at a size, with `space` added (its `strWidth`): what the symbol's box is
/// widened by, not the letters' own widths. Nothing for an empty text
fn width(text: &str, size: f64, space: f64) -> f64 {
    if text.is_empty() {
        return 0.0;
    }

    let tables = tables::tables();

    text.encode_utf16()
        .map(|unit| f64::from(tables.widths.get(&unit).copied().unwrap_or(tables.unknown_width)))
        .fold(0.0, |sum, character| sum + size / 30.0 * character)
        + space
}

/// A text to write: its string, where (`anchor` 0 its start, 1 its middle, 2 its end), its size and weight
fn written(string: &str, x: f64, y: f64, size: f64, bold: bool, anchor: u8, centered: bool) -> Shape {
    Shape {
        outline: Outline::Text(Text {
            string: string.to_owned(),
            x: x as f32,
            y: y as f32,
            size: size as f32,
            bold,
            anchor,
            centered,
        }),
        fill: Some(BLACK),
        stroke: None,
        width: 0.0,
        dashes: Vec::new(),
        ends: 0,
        transform: None,
        given_width: None,
    }
}

/// The five lines on each side of the frame, from the top
type Lines = [String; 5];

/// Which field goes on which line, as milsymbol chooses (letter codes and the ground's, then the air's, the sea's,
/// under the sea's)
fn lines(fields: &Fields, kind: Kind) -> (Lines, Lines) {
    let (mut left, mut right) = (Lines::default(), Lines::default());
    let one = |name| fields.get(name).to_owned();
    let dimension = if kind.letters {
        Dimension::Ground
    } else {
        kind.dimension
    };

    match dimension {
        Dimension::Ground => {
            left[0] = one("dtg");
            left[1] = fields.joined(&["altitudeDepth", "location"]);
            left[3] = one("uniqueDesignation");
            left[4] = one("speed");
            right[1] = one("staffComments");
            right[3] = one("higherFormation");
            right[4] = fields.joined(&[
                "evaluationRating",
                "combatEffectiveness",
                "signatureEquipment",
                "hostile",
                "iffSif",
            ]);
            if kind.letters || kind.unit {
                left[2] = fields.joined(&["type", "platformType", "equipmentTeardownTime"]);
                right[0] = one(if kind.activity { "country" } else { "reinforcedReduced" });
                right[2] = fields.joined(&["additionalInformation", "commonIdentifier"]);
            } else {
                left[2] = fields.joined(&["type", "platformType", "commonIdentifier", "installationComposition"]);
                right[0] = one("country");
                right[2] = fields.joined(&["additionalInformation", "equipmentTeardownTime"]);
            }
        }
        Dimension::Air => {
            right[0] = one("uniqueDesignation");
            right[1] = one("iffSif");
            right[2] = one("type");
            right[3] = fields.joined(&["speed", "altitudeDepth"]);
            right[4] = fields.joined(&["staffComments", "additionalInformation"]);
        }
        Dimension::Sea => {
            left[0] = fields.joined(&["guardedUnit", "specialDesignator"]);
            right[0] = one("uniqueDesignation");
            right[1] = one("type");
            right[2] = one("iffSif");
            right[3] = fields.joined(&["staffComments", "additionalInformation"]);
            right[4] = fields.joined(&["location", "speed"]);
        }
        Dimension::Subsurface => {
            left[0] = one("specialDesignator");
            right[0] = one("uniqueDesignation");
            right[1] = one("type");
            right[2] = one("altitudeDepth");
            right[3] = one("staffComments");
            right[4] = one("additionalInformation");
        }
    }

    (left, right)
}

/// The fields of a symbol whose frame takes `frame` (x1, y1, x2, y2) written around it, and the box they take;
/// none when no field has a text
pub(super) fn part(fields: &Fields, kind: Kind, frame: [f64; 4]) -> Option<Part> {
    if NAMES.iter().all(|name| fields.get(name).is_empty()) {
        return None;
    }

    let [x1, y1, x2, y2] = frame;
    let mut texts = Vec::new();
    // milsymbol's box of the fields starts at the middle of the symbol
    let mut bounds = [100.0_f64; 4];
    let special = fields.get("specialHeadquarters");
    let quantity = fields.get("quantity");
    let element = fields.get("headquartersElement");

    // In the frame, the smaller the longer
    if !special.is_empty() {
        let size = match special.encode_utf16().count() {
            3 => 39.0,
            count if count >= 4 => 33.0,
            _ => 45.0,
        };

        texts.push(written(special, 100.0, 103.0, size, true, 1, true));
    }
    if !quantity.is_empty() {
        texts.push(written(quantity, 100.0, y1 - 10.0, FONT_SIZE, false, 1, false));
        bounds[1] = y1 - 10.0 - FONT_SIZE;
    }
    if !element.is_empty() {
        texts.push(written(element, 100.0, y2 + 35.0, 35.0, true, 1, false));
        bounds[3] = y2 + 35.0;
    }

    let (left, right) = lines(fields, kind);
    // A special headquarters or a quantity wider than the frame takes room on both sides
    let centered = [special, quantity]
        .iter()
        .filter(|text| !text.is_empty())
        .map(|text| (width(text, FONT_SIZE, SPACE) - (x2 - x1)) / 2.0)
        .fold(0.0, f64::max);
    let widest = |lines: &Lines| {
        lines
            .iter()
            .map(|line| width(line, FONT_SIZE, SPACE))
            .fold(centered, f64::max)
    };

    bounds[0] = x1 - widest(&left);
    bounds[2] = x2 + widest(&right);

    // Lines 1 and 2 go above the middle, 4 and 5 below
    let said = |line: usize| !left[line].is_empty() || !right[line].is_empty();

    if said(0) {
        bounds[1] = bounds[1].min(100.0 - 2.5 * FONT_SIZE);
    }
    if said(1) {
        bounds[1] = bounds[1].min(100.0 - 1.5 * FONT_SIZE);
    }
    if said(3) {
        bounds[3] = bounds[3].max(100.0 + 1.7 * FONT_SIZE);
    }
    if said(4) {
        bounds[3] = bounds[3].max(100.0 + 2.7 * FONT_SIZE);
    }

    // Each line's baseline, the middle line's half a text below the middle of the symbol
    for (side, x, anchor) in [(&left, x1 - SPACE, 2), (&right, x2 + SPACE, 0)] {
        for (line, text) in side.iter().enumerate() {
            if !text.is_empty() {
                let y = 100.0 + (line as f64 - 1.5) * FONT_SIZE;

                texts.push(written(text, x, y, FONT_SIZE, false, anchor, false));
            }
        }
    }

    Some(Part {
        before: Vec::new(),
        after: texts,
        bounds: bounds.map(Some),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_as_wide_as_milsymbol_counts_it() {
        // milsymbol 3.0.6's strWidth("A1é", 40, 20): (23 + 19 + 28.5) × 40 / 30 + 20
        assert!((width("A1é", 40.0, 20.0) - 114.0).abs() < 1e-9);
        assert!(width("", 40.0, 20.0).abs() < f64::EPSILON);
    }

    #[test]
    fn a_field_that_is_not_a_text_or_unreadable_fields_write_nothing() {
        let kind = Kind {
            letters: true,
            dimension: Dimension::Ground,
            unit: true,
            activity: false,
        };
        let frame = [25.0, 50.0, 175.0, 150.0];

        assert!(part(&Fields::read(r#"{"quantity":12}"#), kind, frame).is_none());
        assert!(part(&Fields::read("not JSON"), kind, frame).is_none());
        assert!(part(&Fields::read(r#"{"uniqueDesignation":"A"}"#), kind, frame).is_some());
    }
}
