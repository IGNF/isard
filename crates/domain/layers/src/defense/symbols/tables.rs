//! The symbols' definitions: `data/defense/symbols.bin`, milsymbol's parts written by
//! `scripts/dev/military-symbols.ts` (its header says what each table holds, the comment above its writer how the
//! bytes are laid out), and `data/defense/glyphs.bin`, the letters' outlines written by
//! `scripts/dev/military-glyphs.py`. Read once, at the first symbol and the first text, in one pass over the bytes:
//! no text is parsed, and the outlines stay where they are until drawn.

use std::collections::HashMap;
use std::sync::OnceLock;

/// The index that stands for nothing drawn
pub(super) const NONE: i32 = -1;

/// The embedded files in turn: what the scripts wrote is read back in the same order. A file cut short would be a
/// broken build, and stops there
struct Reader {
    bytes: &'static [u8],
}

impl Reader {
    /// The next `length` bytes
    fn take(&mut self, length: usize) -> &'static [u8] {
        let (taken, rest) = self.bytes.split_at(length);

        self.bytes = rest;

        taken
    }

    /// The next bytes as a key of fixed length
    fn key<const N: usize>(&mut self) -> [u8; N] {
        self.take(N).try_into().expect("as many bytes as asked")
    }

    fn u8(&mut self) -> u8 {
        self.key::<1>()[0]
    }

    fn u16(&mut self) -> u16 {
        u16::from_le_bytes(self.key())
    }

    fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.key())
    }

    fn i32(&mut self) -> i32 {
        i32::from_le_bytes(self.key())
    }

    fn f32(&mut self) -> f32 {
        f32::from_le_bytes(self.key())
    }

    fn f64(&mut self) -> f64 {
        f64::from_le_bytes(self.key())
    }

    /// A table: its count, then each entry read by `each`
    fn table<T, C: FromIterator<T>>(&mut self, each: impl Fn(&mut Self) -> T) -> C {
        let count = self.u32();

        (0..count).map(|_| each(self)).collect()
    }

    /// A file's head: its four letters, its version, its notice (skipped)
    fn head(&mut self, letters: [u8; 4], version: u32) {
        assert_eq!(
            (self.take(4), self.u32()),
            (&letters[..], version),
            "the file the scripts write"
        );

        let notice = self.u16();

        self.take(usize::from(notice));
    }

    /// A text of `length` bytes
    fn text(&mut self, length: usize) -> String {
        String::from_utf8_lossy(self.take(length)).into_owned()
    }

    fn row(&mut self) -> Row {
        if self.u8() == 0 {
            return Row::Same(self.i32());
        }

        let length = self.u16();

        Row::Each((0..length).map(|_| self.i32()).collect())
    }

    /// For each row, the frame's part and the affiliation letter's part
    fn frame_rows(&mut self) -> Vec<Vec<i32>> {
        self.table(|reader| {
            let length = reader.u16();

            (0..length).map(|_| reader.i32()).collect()
        })
    }

    /// The modifiers' table, the modifier written in `N` characters
    fn modifiers<const N: usize>(&mut self) -> HashMap<(u32, [u8; 3]), Modifier> {
        self.table(|reader| {
            let set = reader.u32();
            let mut value = [0; 3];

            value[..N].copy_from_slice(&reader.key::<N>());

            let part = reader.i32();
            let anchor = (reader.u8() == 1).then(|| [reader.f64(), reader.f64()]);

            ((set, value), (part, anchor))
        })
    }

    /// The codes' or the entities' table, by a key of `N` characters
    fn entries<const N: usize>(&mut self) -> HashMap<[u8; N], Entry> {
        self.table(|reader| (reader.key(), (reader.u32() as usize, reader.row(), reader.row())))
    }

    /// A table of rows by two characters
    fn rows(&mut self) -> HashMap<[u8; 2], Row> {
        self.table(|reader| (reader.key(), reader.row()))
    }

    fn shape(&mut self) -> Shape {
        let (kind, flags, ends) = (self.u8(), self.u8(), self.u8());
        let outline = match kind {
            0 => Outline::Path(self.u32() as usize),
            1 => Outline::Circle([self.f32(), self.f32(), self.f32()]),
            _ => {
                let length = self.u8();

                Outline::Text(Text {
                    string: self.text(usize::from(length)),
                    x: self.f32(),
                    y: self.f32(),
                    size: self.f32(),
                    bold: self.u8() == 1,
                    anchor: self.u8(),
                    centered: self.u8() == 1,
                })
            }
        };
        let fill = (flags & 1 != 0).then(|| self.key());
        let stroke = (flags & 2 != 0).then(|| (self.key(), self.f32()));
        let dashes = if flags & 4 == 0 {
            Vec::new()
        } else {
            let count = self.u8();

            (0..count).map(|_| self.f32()).collect()
        };

        Shape {
            outline,
            fill,
            stroke: stroke.map(|(color, _)| color),
            width: stroke.map_or(1.0, |(_, width)| width),
            dashes,
            ends,
            transform: (flags & 8 != 0).then(|| std::array::from_fn(|_| self.f32())),
            given_width: (flags & 16 != 0).then(|| self.f32()),
        }
    }
}

/// One value for every row, or one per row
pub(super) enum Row {
    /// The same value whatever the row
    Same(i32),
    /// A value per row
    Each(Vec<i32>),
}

/// A text of an icon or an affiliation
#[derive(Clone)]
pub(super) struct Text {
    pub string: String,
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub bold: bool,
    /// Where `x` is in the text: 0 its start, 1 its middle, 2 its end
    pub anchor: u8,
    /// Whether `y` is the middle of the lower-case letters rather than the baseline
    pub centered: bool,
}

/// What a shape is
#[derive(Clone)]
pub(super) enum Outline {
    /// An outline, by its index in the paths
    Path(usize),
    /// A circle: its center and radius
    Circle([f32; 3]),
    /// A text
    Text(Text),
}

/// A shape ready to fill and stroke
#[derive(Clone)]
pub(super) struct Shape {
    pub outline: Outline,
    /// Its fill color (red, green, blue, opacity), none when not filled
    pub fill: Option<[u8; 4]>,
    /// Its stroke color, none when not stroked
    pub stroke: Option<[u8; 4]>,
    /// Its stroke's width
    pub width: f32,
    /// Its stroke's dashes, none when empty
    pub dashes: Vec<f32>,
    /// Its stroke's ends: 1 round caps and joins, 2 square caps
    pub ends: u8,
    /// Its transform (a b c d e f), the identity when absent
    pub transform: Option<[f32; 6]>,
    /// The stroke's width as milsymbol was given it, when a scaled group made `width` differ
    pub given_width: Option<f32>,
}

impl Shape {
    /// The shape drawn smaller and moved (`scale`, then `x` and `y`), its stroke as wide as it was given: what
    /// milsymbol does to an equipment's icon beside its modifiers
    pub(super) fn shrink(&mut self, scale: f32, x: f32, y: f32) {
        let [a, b, c, d, e, f] = self.transform.unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

        self.transform = Some([scale * a, scale * b, scale * c, scale * d, scale * e + x, scale * f + y]);
        self.width = self.given_width.unwrap_or(self.width) / scale;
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
pub(super) type Entry = (usize, Row, Row);

/// A modifier: its part, and the anchor of a headquarters
pub(super) type Modifier = (i32, Option<[f64; 2]>);

/// MIL-STD-2525C's letter codes
pub(super) struct Letters {
    /// By scheme, dimension and function (`SGUCI---`); the icon is a part
    pub codes: HashMap<[u8; 8], Entry>,
    /// For each row, the frame's part and the affiliation letter's part
    pub frame_rows: Vec<Vec<i32>>,
    /// By modifiers' set and the two modifier characters (then a zero)
    pub modifiers: HashMap<(u32, [u8; 3]), Modifier>,
}

/// A symbol set of the numeric codes
pub(super) struct SymbolSet {
    /// By entity (6 digits); the icon is a draw
    pub entities: HashMap<[u8; 6], Entry>,
    /// The sector 1 modifiers' draws
    pub m1: HashMap<[u8; 2], Row>,
    /// The sector 2 modifiers' draws
    pub m2: HashMap<[u8; 2], Row>,
    /// The boxes of the icons larger than the frame's octagon
    pub boxes: HashMap<[u8; 6], [f64; 4]>,
    /// What an entity's ending 95 to 98 adds
    pub support: HashMap<[u8; 2], Row>,
}

/// MIL-STD-2525D and APP-6D's numeric codes
pub(super) struct Numbers {
    /// By symbol set (2 digits)
    pub sets: HashMap<[u8; 2], SymbolSet>,
    /// For each row, the frame's part and the affiliation letter's part
    pub frame_rows: Vec<Vec<i32>>,
    /// By modifiers' set and the code's headquarters digit and amplifier (3 digits)
    pub modifiers: HashMap<(u32, [u8; 3]), Modifier>,
}

/// The symbols' tables
pub(super) struct Tables {
    /// A letter code's affiliations in the order of a row
    pub letter_affiliations: &'static [u8],
    /// How many contexts and standard identities a numeric code's row counts
    pub contexts: usize,
    pub identities: usize,
    /// The land equipment whose icon keeps its size beside its modifiers
    pub keeps_size: Vec<u32>,
    /// The outlines, each its commands: a byte (0 move, 1 line, 2 quadratic, 3 cubic, 4 close) then its points'
    /// coordinates (`f32`, little-endian)
    pub paths: Vec<&'static [u8]>,
    draws: Vec<Vec<Shape>>,
    parts: Vec<(i32, i32, [Option<f64>; 4])>,
    pub letters: Letters,
    pub numbers: Numbers,
    /// The width milsymbol counts for a character of a text amplifier, at a text size of 30, by its UTF-16 code
    /// unit (a JavaScript string's character)
    pub widths: HashMap<u16, f32>,
    /// The width it counts for any other character
    pub unknown_width: f32,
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

/// A weight of the letters, in font units
pub(super) struct Weight {
    /// For each character, its advance and its outline (as the paths'), y up
    pub glyphs: HashMap<char, (f32, &'static [u8])>,
    /// For a pair of characters the font brings closer or apart ("PA", "AT"), what is added to the first one's
    /// advance
    pub kerning: HashMap<(char, char), f32>,
}

/// The letters' outlines
pub(super) struct Font {
    /// Font units per text size
    pub units_per_em: f32,
    /// The height of the lower-case letters, font units
    pub x_height: f32,
    pub regular: Weight,
    pub bold: Weight,
}

/// The symbols' tables, read at the first call
pub(super) fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();

    TABLES.get_or_init(|| {
        let mut reader = Reader {
            bytes: include_bytes!("../../../data/defense/symbols.bin"),
        };

        reader.head(*b"ISMS", 2);

        let affiliations = reader.u8();

        Tables {
            letter_affiliations: reader.take(usize::from(affiliations)),
            contexts: usize::from(reader.u8()),
            identities: usize::from(reader.u8()),
            keeps_size: reader.table(Reader::u32),
            paths: reader.table(|reader| {
                let length = reader.u32();

                reader.take(length as usize)
            }),
            draws: reader.table(|reader| {
                let shapes = reader.u16();

                (0..shapes).map(|_| reader.shape()).collect()
            }),
            parts: reader.table(|reader| {
                let (before, after, said) = (reader.i32(), reader.i32(), reader.u8());
                let sides: [f64; 4] = std::array::from_fn(|_| reader.f64());

                (
                    before,
                    after,
                    std::array::from_fn(|side| (said & (1 << side) != 0).then_some(sides[side])),
                )
            }),
            letters: Letters {
                codes: reader.entries(),
                frame_rows: reader.frame_rows(),
                modifiers: reader.modifiers::<2>(),
            },
            numbers: Numbers {
                sets: reader.table(|reader| {
                    (
                        reader.key(),
                        SymbolSet {
                            entities: reader.entries(),
                            m1: reader.rows(),
                            m2: reader.rows(),
                            boxes: reader.table(|reader| (reader.key(), std::array::from_fn(|_| reader.f64()))),
                            support: reader.rows(),
                        },
                    )
                }),
                frame_rows: reader.frame_rows(),
                modifiers: reader.modifiers::<3>(),
            },
            widths: reader.table(|reader| (reader.u16(), reader.f32())),
            unknown_width: reader.f32(),
        }
    })
}

/// The letters' outlines, read at the first text
pub(super) fn font() -> &'static Font {
    static FONT: OnceLock<Font> = OnceLock::new();

    FONT.get_or_init(|| {
        let mut reader = Reader {
            bytes: include_bytes!("../../../data/defense/glyphs.bin"),
        };
        let character = |reader: &mut Reader| char::from_u32(reader.u32()).unwrap_or(' ');
        let weight = |reader: &mut Reader| Weight {
            glyphs: reader.table(|reader| {
                let (character, advance, length) = (character(reader), reader.f32(), reader.u32());

                (character, (advance, reader.take(length as usize)))
            }),
            kerning: reader.table(|reader| ((character(reader), character(reader)), reader.f32())),
        };

        reader.head(*b"ISGL", 1);

        Font {
            units_per_em: reader.f32(),
            x_height: reader.f32(),
            regular: weight(&mut reader),
            bold: weight(&mut reader),
        }
    })
}
