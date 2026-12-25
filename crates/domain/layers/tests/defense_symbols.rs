//! The military symbols against `tests/fixtures/military-symbols.json` and `.png`: what milsymbol draws for a few
//! hundred symbol codes (MIL-STD-2525C's letters, MIL-STD-2525D's digits), its SVG rasterized by Chrome with the
//! letters' font isard draws (`scripts/test/military-symbols-fixture.ts`), at a size of 100 so that the thinnest
//! line of an icon is three pixels wide.
//!
//! Same size and anchor exactly. The pixels are compared where they are, not on average over the symbol: a line
//! missing in an icon changes a few dozen pixels out of twenty thousand, and an average does not see it. Two
//! rasterizers do not blend an edge alike, and Chrome places a text on whole pixels, so a pixel is compared with
//! what the other image shows within one pixel around it (`apart`); what is left is counted, and a symbol passes
//! with very few pixels left (`STRONG_TOLERANCE`, `FAINT_TOLERANCE`).
//!
//! Some cases carry fields (designation, higher formation, quantity…), written around the frame: the image is
//! wider for them, its anchor the same point of the symbol, and their letters are compared as the rest.
//!
//! The second test shows what this comparison catches: it draws the same codes with a fault made on purpose (a
//! shape of the icon left out, a letter, the modifier, a fill of another affiliation's color, the frame of another
//! affiliation or of another status, a field left out or written on the next line) and requires each to be
//! refused.

use isard_layers::defense::symbols::{self, Fault, SymbolImage};
use serde::Deserialize;

use std::collections::BTreeMap;

#[derive(Deserialize)]
struct Case {
    sidc: String,
    /// Whether isard draws it; the others are recorded as not drawn yet
    drawn: bool,
    #[serde(default)]
    x: usize,
    #[serde(default)]
    y: usize,
    #[serde(default)]
    width: usize,
    #[serde(default)]
    height: usize,
    #[serde(default)]
    anchor: [f64; 2],
    /// Its fields, milsymbol's options (`uniqueDesignation`…); most cases have none
    #[serde(default)]
    fields: serde_json::Map<String, serde_json::Value>,
}

impl Case {
    /// Its fields as JSON text, as the layer's provider is given them
    fn fields(&self) -> String {
        serde_json::Value::Object(self.fields.clone()).to_string()
    }
}

/// The recorded symbols: their codes and places, and the image that holds them all
struct Reference {
    /// milsymbol's size of the symbols
    size: f64,
    cases: Vec<Case>,
    /// The image's width, pixels
    width: usize,
    /// The image's pixels (red, green, blue, opacity)
    pixels: Vec<u8>,
}

impl Reference {
    fn read() -> Self {
        #[derive(Deserialize)]
        struct Fixture {
            size: f64,
            cases: Vec<Case>,
        }

        let fixture: Fixture =
            serde_json::from_str(include_str!("../../../../tests/fixtures/military-symbols.json")).unwrap();
        let decoder = png::Decoder::new(std::io::Cursor::new(
            &include_bytes!("../../../../tests/fixtures/military-symbols.png")[..],
        ));
        let mut reader = decoder.read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut pixels).unwrap();

        assert_eq!(info.color_type, png::ColorType::Rgba);

        Self {
            size: fixture.size,
            cases: fixture.cases,
            width: info.width as usize,
            pixels,
        }
    }

    /// The cases isard draws
    fn drawn(&self) -> impl Iterator<Item = &Case> {
        self.cases.iter().filter(|case| case.drawn)
    }

    /// The pixels of a case, row by row
    fn image(&self, case: &Case) -> Vec<u8> {
        (0..case.height)
            .flat_map(|row| {
                let from = ((case.y + row) * self.width + case.x) * 4;

                &self.pixels[from..from + case.width * 4]
            })
            .copied()
            .collect()
    }
}

/// A difference of a pixel beyond which it is counted as strong, out of 255: a black line on a frame's fill, there
/// in one image and not in the other, differs by 128 to 255
const STRONG: f64 = 96.0;

/// A difference of a pixel beyond which it is counted as faint, out of 255: a friend's blue and a neutral's green
/// differ by 85 in a channel
const FAINT: f64 = 32.0;

/// The pixels of a symbol allowed a strong difference. Measured on the 487 recorded codes at their size of 100:
/// 9 at worst (the top of one letter, a row of pixels which Chrome draws one pixel higher), 3 or fewer for all
/// but two codes, none for 478. The least of the faults made on purpose leaves 18 (the smallest mark of an
/// icon), a letter missing 43, a modifier 100, a dashed frame for a plain one 454: the figures of the second
/// test, which prints them. A fault that changes fewer pixels than this tolerance cannot be told from the two
/// rasterizers' difference: 3 of the 1 054 shapes of the recorded icons are that small (and 4 are hidden)
const STRONG_TOLERANCE: usize = 13;

/// The pixels of a symbol allowed a faint difference: 19 at worst on the recorded codes (the edges of the fields'
/// letters, 18 for the outline of an icon's letters that are stroked), 508 at least for a fill of another
/// affiliation's color. A field left out leaves 240 strong pixels at least, a field on the next line 280
const FAINT_TOLERANCE: usize = 27;

/// The mean difference of a symbol's pixels allowed, over its four channels premultiplied, out of 255, without
/// looking around a pixel: 1.82 at worst on the recorded codes. It catches nothing the two counts
/// do not: it stays as the measure of the rasterizers' difference as a whole
const MEAN_TOLERANCE: f64 = 2.5;

/// How two images of a symbol differ
#[derive(Debug)]
struct Difference {
    /// The mean difference of their pixels, out of 255
    mean: f64,
    /// The pixels further than `FAINT` from what the other image shows around them
    faint: usize,
    /// The pixels further than `STRONG`
    strong: usize,
}

impl Difference {
    /// Between two images of the same size (red, green, blue, opacity)
    fn between(ours: &[u8], theirs: &[u8], width: usize) -> Self {
        let (ours, theirs) = (premultiplied(ours), premultiplied(theirs));
        let sum: f64 = ours
            .iter()
            .zip(&theirs)
            .flat_map(|(ours, theirs)| ours.iter().zip(theirs).map(|(ours, theirs)| (ours - theirs).abs()))
            .sum();
        // Both ways: a line only in theirs is far from ours, where every pixel of ours is near one of theirs
        let apart: Vec<f64> = apart(&ours, &theirs, width)
            .into_iter()
            .zip(apart(&theirs, &ours, width))
            .map(|(ours, theirs)| ours.max(theirs))
            .collect();

        Self {
            mean: sum / (ours.len() * 4) as f64,
            faint: apart.iter().filter(|apart| **apart > FAINT).count(),
            strong: apart.iter().filter(|apart| **apart > STRONG).count(),
        }
    }

    /// Whether the two images are the same symbol, as far as two rasterizers draw one alike
    fn tolerated(&self) -> bool {
        self.strong <= STRONG_TOLERANCE && self.faint <= FAINT_TOLERANCE && self.mean <= MEAN_TOLERANCE
    }

    /// How many times its tolerance the nearest count is: above 1 when refused by a count
    fn margin(&self) -> f64 {
        (self.strong as f64 / STRONG_TOLERANCE as f64).max(self.faint as f64 / FAINT_TOLERANCE as f64)
    }
}

/// An image's pixels with their color multiplied by their opacity, as two images are compared: a transparent
/// pixel has no color to differ by
fn premultiplied(image: &[u8]) -> Vec<[f64; 4]> {
    image
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| {
            let alpha = f64::from(pixel[3]) / 255.0;

            [
                f64::from(pixel[0]) * alpha,
                f64::from(pixel[1]) * alpha,
                f64::from(pixel[2]) * alpha,
                f64::from(pixel[3]),
            ]
        })
        .collect()
}

/// For each pixel of `image`, how far it is from what `other` shows within one pixel around it: nothing when each
/// of its channels lies between the least and the greatest of the nine pixels of `other` there (an edge blended
/// otherwise, or drawn up to one pixel aside, is between the two colors it parts), else the greatest distance of
/// a channel to that range. Outside the image is transparent
fn apart(image: &[[f64; 4]], other: &[[f64; 4]], width: usize) -> Vec<f64> {
    let height = image.len() / width;

    (0..image.len())
        .map(|index| {
            // The same pixel at the same place is one of the nine: most of a symbol, and quickly said
            #[expect(clippy::float_cmp, reason = "exactly the same pixel: both come from whole numbers")]
            if image[index] == other[index] {
                return 0.0;
            }

            let (x, y) = (index % width, index / width);
            let (mut least, mut greatest) = ([f64::MAX; 4], [f64::MIN; 4]);

            for (dx, dy) in (0..9).map(|around| (around % 3, around / 3)) {
                // The neighbor at (x + dx - 1, y + dy - 1)
                let inside = (1..=width).contains(&(x + dx)) && (1..=height).contains(&(y + dy));
                let neighbor = if inside {
                    other[(y + dy - 1) * width + x + dx - 1]
                } else {
                    [0.0; 4]
                };

                for channel in 0..4 {
                    least[channel] = least[channel].min(neighbor[channel]);
                    greatest[channel] = greatest[channel].max(neighbor[channel]);
                }
            }

            (0..4)
                .map(|channel| (least[channel] - image[index][channel]).max(image[index][channel] - greatest[channel]))
                .fold(0.0, f64::max)
        })
        .collect()
}

/// Whether an image has a case's size and anchor exactly
fn placed_as(image: &SymbolImage, case: &Case) -> bool {
    (image.width as usize, image.height as usize) == (case.width, case.height)
        && image
            .anchor
            .iter()
            .zip(case.anchor)
            .all(|(ours, recorded)| (ours - recorded).abs() < 1e-9)
}

#[test]
fn the_symbols_are_milsymbols_within_the_tolerance() {
    let reference = Reference::read();
    let (mut alike, mut differ, mut not_drawn) = (0, Vec::new(), 0);
    let mut worst = Difference {
        mean: 0.0,
        faint: 0,
        strong: 0,
    };

    for case in &reference.cases {
        let ours = symbols::image(&case.sidc, reference.size, &case.fields());

        if !case.drawn {
            assert!(ours.is_none(), "{}: recorded as not drawn", case.sidc);
            not_drawn += 1;
            continue;
        }

        let ours = ours.unwrap_or_else(|| panic!("{}: not drawn", case.sidc));

        assert!(placed_as(&ours, case), "{}: its size or its anchor", case.sidc);

        let difference = Difference::between(&ours.rgba, &reference.image(case), case.width);

        worst.mean = worst.mean.max(difference.mean);
        worst.faint = worst.faint.max(difference.faint);
        worst.strong = worst.strong.max(difference.strong);
        if difference.tolerated() {
            alike += 1;
        } else {
            differ.push(format!("{} {difference:?}", case.sidc));
        }
    }

    println!(
        "{alike} alike, {} differ, {not_drawn} not drawn; worst of each: {worst:?}",
        differ.len()
    );
    assert!(differ.is_empty(), "beyond the tolerance: {differ:#?}");
}

/// The frames' fills: a friend's, a neutral's, a hostile's, an unknown's
const FILLS: [[u8; 4]; 4] = [
    [128, 224, 255, 255],
    [170, 255, 170, 255],
    [255, 128, 128, 255],
    [255, 255, 128, 255],
];

/// The code with its character at `at` exchanged for the other of its pair; none when it is of no pair
fn exchanged(sidc: &str, at: usize, pairs: &[(u8, u8)]) -> Option<String> {
    let mut code = sidc.as_bytes().to_vec();

    code[at] = pairs.iter().find_map(|(one, other)| match code[at] {
        character if character == *one => Some(*other),
        character if character == *other => Some(*one),
        _ => None,
    })?;

    String::from_utf8(code).ok()
}

/// A case's symbol drawn with each fault it can have, under the fault's kind
fn faulty(case: &Case, size: f64) -> Vec<(&'static str, SymbolImage)> {
    let (sidc, fields) = (case.sidc.as_str(), case.fields());
    let with = |fault| symbols::image_with_fault(sidc, size, &fields, fault);
    let other =
        |at, pairs: &[(u8, u8)]| exchanged(sidc, at, pairs).and_then(|code| symbols::image(&code, size, &fields));
    // Each shape of the icon in turn, each of its texts, and the frame's fill in the next affiliation's color
    let shapes = (0..).map_while(|rank| with(Fault::IconShapeMissing(rank)));
    let letters = (0..).map_while(|rank| with(Fault::LetterMissing(rank)));
    let fills = (0..4).filter_map(|from| with(Fault::Fill(FILLS[from], FILLS[(from + 1) % 4])));
    // Each field in turn left out, then written a line lower
    let missing = (0..).map_while(|rank| with(Fault::FieldMissing(rank)));
    let misplaced = (0..).map_while(|rank| with(Fault::FieldMisplaced(rank)));
    // Another code's symbol for this one: friend for hostile and neutral for unknown, then the assumed friend,
    // suspect and pending whose frames are the same ones dashed, then present for planned. Letters, then digits
    let codes = if sidc.len() == 15 {
        [
            other(1, &[(b'F', b'H'), (b'N', b'U')]),
            other(1, &[(b'F', b'A'), (b'H', b'S'), (b'U', b'P')]),
            other(3, &[(b'P', b'A')]),
        ]
    } else {
        [
            other(3, &[(b'3', b'6'), (b'4', b'1')]),
            other(3, &[(b'3', b'2'), (b'6', b'5'), (b'1', b'0')]),
            other(6, &[(b'0', b'1')]),
        ]
    };
    let [affiliation, assumed, status] = codes;

    shapes
        .map(|image| ("a shape of the icon missing", image))
        .chain(letters.map(|image| ("a letter of the icon missing", image)))
        .chain(with(Fault::ModifierMissing).map(|image| ("the modifier missing", image)))
        .chain(fills.map(|image| ("the fill of another affiliation", image)))
        .chain(affiliation.map(|image| ("the frame of the opposite affiliation", image)))
        .chain(assumed.map(|image| ("the frame of the assumed affiliation", image)))
        .chain(status.map(|image| ("the frame of the other status", image)))
        .chain(missing.map(|image| ("a field missing", image)))
        .chain(misplaced.map(|image| ("a field on the next line", image)))
        .collect()
}

/// The faults are made on one recorded code in this many, in turn through the affiliations, the statuses and the
/// modifiers as the codes were recorded, and on every code with fields: 1 295 faults, 40 s unoptimized. With 1,
/// every code, three times as long: the figures given with the tolerances are those, none let through either
const ONE_CODE_IN: usize = 3;

/// What became of a kind of fault over the recorded codes
#[derive(Default)]
struct Tally {
    /// Refused for its size or its anchor
    by_place: usize,
    /// Refused for its pixels
    by_pixels: usize,
    /// The least margin of those refused for their pixels, and its code
    least: Option<(f64, String)>,
    /// Drawn the same as without the fault, within the tolerance: nothing to see (a shape under another one, a
    /// frame already dashed)
    unseen: usize,
    /// Seen and let through
    missed: Vec<String>,
}

#[test]
fn a_symbol_drawn_with_a_fault_is_refused() {
    let reference = Reference::read();
    let mut tallies: BTreeMap<&str, Tally> = BTreeMap::new();

    // Every case with fields, and one code in `ONE_CODE_IN` of the others
    let cases = reference
        .drawn()
        .enumerate()
        .filter(|(index, case)| index % ONE_CODE_IN == 0 || !case.fields.is_empty());

    for (_, case) in cases {
        let ours = symbols::image(&case.sidc, reference.size, &case.fields()).unwrap();
        let theirs = reference.image(case);

        for (kind, image) in faulty(case, reference.size) {
            let tally = tallies.entry(kind).or_default();

            if !placed_as(&image, case) {
                tally.by_place += 1;
                continue;
            }
            // What the fault changes in isard's own drawing: when that is within the tolerance, there is nothing
            // a comparison could see
            if Difference::between(&image.rgba, &ours.rgba, case.width).tolerated() {
                tally.unseen += 1;
                continue;
            }

            let difference = Difference::between(&image.rgba, &theirs, case.width);

            if difference.tolerated() {
                tally.missed.push(format!("{} {difference:?}", case.sidc));
                continue;
            }

            tally.by_pixels += 1;
            if tally
                .least
                .as_ref()
                .is_none_or(|(least, _)| difference.margin() < *least)
            {
                tally.least = Some((difference.margin(), format!("{} {difference:?}", case.sidc)));
            }
        }
    }

    for (kind, tally) in &tallies {
        println!(
            "{kind}: {} refused for their place, {} for their pixels, {} with nothing to see, {} missed; the least \
             refused for its pixels: {:?}",
            tally.by_place,
            tally.by_pixels,
            tally.unseen,
            tally.missed.len(),
            tally.least
        );
    }

    assert_eq!(tallies.len(), 9, "every kind of fault is made");
    for (kind, tally) in &tallies {
        assert!(tally.by_place + tally.by_pixels > 0, "{kind}: never made");
        assert!(tally.missed.is_empty(), "{kind}, let through: {:#?}", tally.missed);
    }
}
