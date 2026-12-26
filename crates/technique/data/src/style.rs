//! The style of each feature as the engine draws it: per primitive (fill, line, circle, extrusion) a struct of named
//! values, evaluated on the CPU at the four zooms of its tile (`TileStyles::zooms`) and interpolated on the GPU
//! between them. Declared once, here: the domain writes them (a MapLibre style, `isard-layers::maplibre_style`), the
//! renderer packs them into the texels its shaders read (`isard-graphic-engine::renderer`).
//!
//! A tile's styles cross from the task that evaluates them to the engine as floats (`TileStyles::to_floats`, read back
//! feature by feature by `EncodedStyles`): the only place where a value has an offset.
//!
//! - `layer`: how a vector layer draws each style layer at every zoom, evaluated at the frame's zoom

pub mod layer;

/// A color, red, green, blue and alpha from 0 to 1, not premultiplied
pub type Rgba = [f32; 4];

/// A value at each of the four zooms of its tile (`TileStyles::zooms`), linear between them
pub type AtZooms = [f32; 4];

/// A fill (a polygon, a background)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fill {
    /// At the first zoom of the range its tile is drawn over
    pub color: Rgba,
    /// At the last zoom of that range
    pub end_color: Rgba,
    /// Its pattern, by its index in the tile's pattern names (`TileStyles::patterns`): drawn instead of its color
    pub pattern: Option<u32>,
}

/// A line (a line, a polygon's outline)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    /// At the first zoom of the range its tile is drawn over
    pub color: Rgba,
    /// At the last zoom of that range
    pub end_color: Rgba,
    /// CSS pixels across (a casing: its gap and twice its width)
    pub width: AtZooms,
    /// CSS pixels to the right of the line
    pub offset: AtZooms,
    /// CSS pixels of blur
    pub blur: f32,
    /// Its pattern, as a fill's
    pub pattern: Option<u32>,
}

/// A circle (a point)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Circle {
    /// At the middle of the zooms its tile is drawn over
    pub color: Rgba,
    /// Its stroke's color, at the same zoom
    pub stroke_color: Rgba,
    /// CSS pixels
    pub radius: AtZooms,
    /// CSS pixels of its stroke
    pub stroke_width: AtZooms,
    /// The share of the circle, its stroke included, its edge fades over (`MapLibre`'s `circle-blur`): 0 sharp, 1
    /// opaque at its center only; at the middle of the zooms
    pub blur: f32,
}

/// A building raised from its polygon
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Extrusion {
    /// At the first zoom of the range its tile is drawn over
    pub color: Rgba,
    /// At the last zoom of that range
    pub end_color: Rgba,
    /// Metres over the ground of its top
    pub height: AtZooms,
    /// Metres over the ground of its base
    pub base: AtZooms,
    /// Its pattern, as a fill's
    pub pattern: Option<u32>,
    /// Drawn as a monument: no office windows, floodlit at night
    pub landmark: bool,
}

/// What a feature is drawn as, with its values
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Primitive {
    /// A fill
    Fill(Fill),
    /// A line
    Line(Line),
    /// A circle
    Circle(Circle),
    /// A building
    Extrusion(Extrusion),
}

/// A feature's style
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FeatureStyle {
    /// The zooms it is drawn from (included) and to (excluded), its filter's (99: on past the deepest level); a range
    /// whose end is not past its start (0 to 0, a filter that does not read the zoom) draws it at every zoom
    pub zoom_range: [f32; 2],
    /// What it is drawn as, with its values
    pub primitive: Primitive,
}

/// The styles of a tile's features, in their order
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TileStyles {
    /// The zooms its values are at, increasing: over the range the tile is drawn at
    pub zooms: [f32; 4],
    /// Its features' styles
    pub features: Vec<FeatureStyle>,
    /// The names of the patterns its features point at, in the order they first do
    pub patterns: Vec<String>,
}

/// Floats per feature in `TileStyles::to_floats`, after the four zooms
const FLOATS: usize = 22;

// Where each value is among a feature's `FLOATS`; the numbers of the primitives
const PRIMITIVE: usize = 0;
const ZOOM_RANGE: usize = 1;
const COLOR: usize = 3;
const SECOND_COLOR: usize = 7;
const FIRST_VALUES: usize = 11;
const SECOND_VALUES: usize = 15;
const BLUR: usize = 19;
/// The pattern's index past one, 0 for none
const PATTERN: usize = 20;
const LANDMARK: usize = 21;
const FILL: f32 = 0.0;
const LINE: f32 = 1.0;
const CIRCLE: f32 = 2.0;
const EXTRUSION: f32 = 3.0;

impl FeatureStyle {
    fn write(&self, out: &mut [f32; FLOATS]) {
        let pattern = |pattern: Option<u32>| pattern.map_or(0.0, |p| (p + 1) as f32);

        out[ZOOM_RANGE..ZOOM_RANGE + 2].copy_from_slice(&self.zoom_range);

        let (number, color, second, first_values, second_values) = match self.primitive {
            Primitive::Fill(f) => {
                out[PATTERN] = pattern(f.pattern);
                (FILL, f.color, f.end_color, [0.0; 4], [0.0; 4])
            }
            Primitive::Line(l) => {
                out[BLUR] = l.blur;
                out[PATTERN] = pattern(l.pattern);
                (LINE, l.color, l.end_color, l.width, l.offset)
            }
            Primitive::Circle(c) => {
                out[BLUR] = c.blur;
                (CIRCLE, c.color, c.stroke_color, c.radius, c.stroke_width)
            }
            Primitive::Extrusion(e) => {
                out[PATTERN] = pattern(e.pattern);
                out[LANDMARK] = f32::from(u8::from(e.landmark));
                (EXTRUSION, e.color, e.end_color, e.height, e.base)
            }
        };

        out[PRIMITIVE] = number;
        out[COLOR..COLOR + 4].copy_from_slice(&color);
        out[SECOND_COLOR..SECOND_COLOR + 4].copy_from_slice(&second);
        out[FIRST_VALUES..FIRST_VALUES + 4].copy_from_slice(&first_values);
        out[SECOND_VALUES..SECOND_VALUES + 4].copy_from_slice(&second_values);
    }

    #[expect(
        clippy::inline_always,
        reason = "inlined where the engine packs a tile's features, once a feature"
    )]
    #[inline(always)]
    fn read(s: &[f32; FLOATS]) -> Option<Self> {
        let four = |at: usize| [s[at], s[at + 1], s[at + 2], s[at + 3]];
        let pattern = (s[PATTERN] >= 1.0).then(|| s[PATTERN] as u32 - 1);
        let (color, second) = (four(COLOR), four(SECOND_COLOR));
        let primitive = match s[PRIMITIVE] {
            FILL => Primitive::Fill(Fill {
                color,
                end_color: second,
                pattern,
            }),
            LINE => Primitive::Line(Line {
                color,
                end_color: second,
                width: four(FIRST_VALUES),
                offset: four(SECOND_VALUES),
                blur: s[BLUR],
                pattern,
            }),
            CIRCLE => Primitive::Circle(Circle {
                color,
                stroke_color: second,
                radius: four(FIRST_VALUES),
                stroke_width: four(SECOND_VALUES),
                blur: s[BLUR],
            }),
            EXTRUSION => Primitive::Extrusion(Extrusion {
                color,
                end_color: second,
                height: four(FIRST_VALUES),
                base: four(SECOND_VALUES),
                pattern,
                landmark: s[LANDMARK] != 0.0,
            }),
            _ => return None,
        };

        Some(Self {
            zoom_range: [s[ZOOM_RANGE], s[ZOOM_RANGE + 1]],
            primitive,
        })
    }
}

impl TileStyles {
    /// Its zooms, then `FLOATS` per feature (its names apart)
    #[must_use]
    pub fn to_floats(&self) -> Vec<f32> {
        let mut out = vec![0.0; 4 + self.features.len() * FLOATS];
        let (zooms, features) = out.split_at_mut(4);

        zooms.copy_from_slice(&self.zooms);
        for (style, floats) in self.features.iter().zip(features.as_chunks_mut::<FLOATS>().0) {
            style.write(floats);
        }

        out
    }
}

/// A tile's styles as `TileStyles::to_floats` wrote them, read feature by feature where they are (the engine packs
/// them so, without a list of them first)
#[derive(Clone, Copy, Debug)]
pub struct EncodedStyles<'a> {
    /// The zooms the values are at
    pub zooms: [f32; 4],
    records: &'a [[f32; FLOATS]],
}

impl<'a> EncodedStyles<'a> {
    /// The styles of `to_floats`'s floats; None if they are not that
    #[must_use]
    pub fn of(floats: &'a [f32]) -> Option<Self> {
        let (zooms, features) = floats.split_first_chunk::<4>()?;
        let (records, rest) = features.as_chunks::<FLOATS>();

        rest.is_empty().then_some(Self { zooms: *zooms, records })
    }

    /// Its number of features
    #[must_use]
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// Whether it has no feature
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// Each feature's style, None for floats that are not one
    pub fn features(&self) -> impl ExactSizeIterator<Item = Option<FeatureStyle>> + 'a {
        self.records.iter().map(FeatureStyle::read)
    }
}

/// A ramp's colors at `texels` values evenly spaced from its lowest stop to its highest (at least 2), as RGBA bytes:
/// each stop's color (red, green, blue and alpha from 0 to 1) reached at its value, linear between two stops. The stops
/// in any order; without any, black. A feature layer's ramp of values and a point cloud's ramp of altitudes are both
/// sampled here
#[must_use]
pub fn ramp_texels(stops: &[(f64, [f64; 4])], texels: usize) -> Vec<u8> {
    let unordered = stops;
    let mut stops: Vec<(f64, [f64; 4])> = Vec::with_capacity(unordered.len());

    // Each put in its place: a ramp has a few stops, and the standard sort is 7 KB of the map module
    for &stop in unordered {
        stops.insert(stops.partition_point(|s| s.0.total_cmp(&stop.0).is_le()), stop);
    }

    let Some(&(min, _)) = stops.first() else {
        return [0, 0, 0, 255].repeat(texels);
    };
    let max = stops[stops.len() - 1].0;
    let mut rgba = Vec::with_capacity(texels * 4);

    for i in 0..texels {
        let value = min + (max - min) * i as f64 / (texels - 1) as f64;
        // The stop at or below the value, the next one above it
        let below = stops.iter().skip(1).take_while(|stop| stop.0 < value).count();
        let (v0, c0) = stops[below];
        let (v1, c1) = stops.get(below + 1).copied().unwrap_or((v0, c0));
        let t = if v1 > v0 {
            ((value - v0) / (v1 - v0)).clamp(0.0, 1.0)
        } else {
            0.0
        };

        rgba.extend((0..4).map(|j| ((c0[j] + (c1[j] - c0[j]) * t) * 255.0).round() as u8));
    }

    rgba
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tile_s_styles_come_back_from_their_floats() {
        let styles = TileStyles {
            zooms: [13.5, 14.0, 17.0, 20.0],
            features: vec![
                FeatureStyle {
                    zoom_range: [0.0, 99.0],
                    primitive: Primitive::Fill(Fill {
                        color: [1.0, 0.0, 0.0, 1.0],
                        end_color: [1.0, 0.0, 0.0, 0.5],
                        pattern: Some(0),
                    }),
                },
                FeatureStyle {
                    zoom_range: [14.0, 99.0],
                    primitive: Primitive::Line(Line {
                        color: [0.0, 0.0, 1.0, 1.0],
                        end_color: [0.0, 0.0, 1.0, 1.0],
                        width: [1.0, 2.0, 3.0, 4.0],
                        offset: [0.0; 4],
                        blur: 0.5,
                        pattern: None,
                    }),
                },
                FeatureStyle {
                    zoom_range: [0.0, 0.0],
                    primitive: Primitive::Circle(Circle {
                        color: [0.0, 1.0, 0.0, 1.0],
                        stroke_color: [0.0; 4],
                        radius: [5.0; 4],
                        stroke_width: [1.0; 4],
                        blur: 0.25,
                    }),
                },
                FeatureStyle {
                    zoom_range: [15.0, 99.0],
                    primitive: Primitive::Extrusion(Extrusion {
                        color: [0.5; 4],
                        end_color: [0.5; 4],
                        height: [12.0; 4],
                        base: [2.0; 4],
                        pattern: None,
                        landmark: true,
                    }),
                },
            ],
            patterns: vec!["dots".to_owned()],
        };
        let floats = styles.to_floats();

        assert_eq!(floats.len(), 4 + 4 * FLOATS);
        let read = EncodedStyles::of(&floats).expect("styles");

        assert_eq!(read.zooms, styles.zooms);
        assert_eq!(read.features().collect::<Option<Vec<_>>>(), Some(styles.features));
    }

    #[test]
    fn floats_that_are_not_styles_are_none() {
        assert!(EncodedStyles::of(&[0.0; 3]).is_none());
        assert!(EncodedStyles::of(&[0.0; 4 + FLOATS + 1]).is_none());

        let mut unknown = vec![0.0; 4 + FLOATS];

        unknown[4] = 9.0;
        assert_eq!(
            EncodedStyles::of(&unknown).map(|s| s.features().next()),
            Some(Some(None))
        );
        assert_eq!(
            EncodedStyles::of(&[1.0, 2.0, 3.0, 4.0]).map(|s| s.zooms),
            Some([1.0, 2.0, 3.0, 4.0])
        );
    }

    #[test]
    fn a_ramp_runs_from_its_lowest_stop_to_its_highest() {
        // Blue at 10, red at 30, given high first: blue at the first texel, red at the last, purple halfway
        let texels = ramp_texels(&[(30.0, [1.0, 0.0, 0.0, 1.0]), (10.0, [0.0, 0.0, 1.0, 1.0])], 256);

        assert_eq!(texels.len(), 256 * 4);
        assert_eq!(&texels[..4], &[0, 0, 255, 255]);
        assert_eq!(&texels[texels.len() - 4..], &[255, 0, 0, 255]);
        // Texel 128 at 10 + 20 × 128 / 255: 50.2 % of the way
        assert_eq!(&texels[128 * 4..128 * 4 + 4], &[128, 0, 127, 255]);
    }

    #[test]
    fn a_ramp_of_one_stop_is_its_color_and_of_none_black() {
        assert_eq!(
            &ramp_texels(&[(5.0, [0.2, 0.4, 0.6, 1.0])], 256)[..4],
            &[51, 102, 153, 255]
        );
        assert_eq!(ramp_texels(&[], 256), [0, 0, 0, 255].repeat(256));
    }
}
