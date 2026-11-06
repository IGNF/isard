//! What a layer of vector tiles drawn as geometry keeps besides its GPU objects, shared by the engines: its style
//! layers (`Sublayer`: what each draws, its dashes, joins, translation, zoom range), as the page gives them, the
//! prisms its fills are drawn as over the relief, the features of each sublayer in a tile.

use crate::mesh::shapes;
use crate::style::LayerStyle;
use glam::DVec2;

/// Grid cells across a tile of the ground: the engines' tile mesh
const GROUND_CELLS: f64 = 16.0;
/// Metres a margin of the prisms adds, below and above what they must hold
const PRISM_MARGIN: f64 = 10.0;
/// CSS pixels across a tile at zoom 0: the world
const TILE_SIZE: f64 = 512.0;

/// What a sublayer draws
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Polygons (a style's `fill` and `background` layers)
    Fill,
    /// Polylines (a style's `line` layers)
    Line,
    /// Polygons raised into blocks (a style's `fill-extrusion` layers): their height and base height are the features'
    Extrusion,
    /// Points drawn as circles facing the screen (a style's `circle` layers): their radius and stroke width are the
    /// features' sizes, their stroke color their second color
    Circle,
}

/// A style layer drawn: what it draws, its dashes (lines), its zoom range and visibility
#[derive(Clone, Copy, Debug)]
pub struct Sublayer {
    /// Fill, line, extrusion or circle
    pub kind: Kind,
    /// Dash, gap, dash, gap (line widths); 0: solid
    pub dash: [f32; 4],
    /// The caps of its lines' ends: 0 butt, 1 round, 2 square
    pub cap: u8,
    /// The joins of its lines' pieces: 0 round, 1 miter, 2 bevel
    pub join: u8,
    /// A miter longer than this many line widths is bevelled (`line-miter-limit`)
    pub miter_limit: f32,
    /// Its lines glow at night (streets)
    pub lit: bool,
    /// How far its fills or lines are moved on screen (CSS pixels, x right, y down: `fill-translate`,
    /// `line-translate`), turning with the map unless `translate_viewport` (`*-translate-anchor`)
    pub translate: [f32; 2],
    /// Its translation stays on the screen as the map turns
    pub translate_viewport: bool,
    /// Its fills have patterns (`fill-pattern`): over the relief they read the ground's depth
    pub patterned: bool,
    /// Zoom range and visibility (the opacity is the features')
    pub style: LayerStyle,
}

/// A vector (x, y) turned by `degrees` (clockwise on a screen whose y runs down)
fn rotate((x, y): (f64, f64), degrees: f64) -> (f64, f64) {
    let (sin, cos) = degrees.to_radians().sin_cos();

    (x * cos - y * sin, x * sin + y * cos)
}

/// The arrays of the page's style layers (`setVectorSublayers`), per layer: its kind (0 fill, 1 line, 2 extrusion, 3
/// circle), its zoom range (two numbers), whether it shows, its dashes (four numbers), its opacity as zoom stops (eight
/// numbers), its caps, whether it glows at night, its joins (two numbers: the join, the miter limit), its translation
/// (three numbers: x, y, 1 when anchored to the viewport), whether its fills have patterns
#[expect(missing_docs, reason = "the fields as the struct's comment lists them")]
pub struct SublayerArrays<'a> {
    pub kinds: &'a [u8],
    pub zooms: &'a [f64],
    pub visible: &'a [u8],
    pub dashes: &'a [f32],
    pub opacities: &'a [f32],
    pub caps: &'a [u8],
    pub lit: &'a [u8],
    pub joins: &'a [f32],
    pub translates: &'a [f32],
    pub patterned: &'a [u8],
}

impl Sublayer {
    /// The style layers of the page's arrays, whatever their lengths (a value missing or not a number: its default)
    #[must_use]
    pub fn parse(a: &SublayerArrays) -> Vec<Self> {
        a.kinds
            .iter()
            .enumerate()
            .map(|(i, &kind)| {
                let zoom = |k: usize, fallback: f64| {
                    a.zooms
                        .get(i * 2 + k)
                        .copied()
                        .filter(|z| !z.is_nan())
                        .unwrap_or(fallback)
                };
                let finite = |values: &[f32], k: usize| values.get(k).copied().filter(|v| v.is_finite());

                Self {
                    kind: match kind {
                        1 => Kind::Line,
                        2 => Kind::Extrusion,
                        3 => Kind::Circle,
                        _ => Kind::Fill,
                    },
                    dash: std::array::from_fn(|k| finite(a.dashes, i * 4 + k).unwrap_or(0.0).max(0.0)),
                    cap: a.caps.get(i).copied().unwrap_or(1).min(2),
                    // A join that is not a number is round, a limit that is not one MapLibre's default
                    join: finite(a.joins, i * 2).map_or(0, |j| j.clamp(0.0, 2.0) as u8),
                    miter_limit: finite(a.joins, i * 2 + 1).unwrap_or(2.0).max(1.0),
                    translate: [0, 1].map(|k| finite(a.translates, i * 3 + k).unwrap_or(0.0)),
                    translate_viewport: a.translates.get(i * 3 + 2).is_some_and(|&v| v > 0.5),
                    patterned: a.patterned.get(i).is_some_and(|&p| p != 0),
                    lit: a.lit.get(i).is_some_and(|&l| l != 0),
                    style: LayerStyle {
                        min_zoom: zoom(0, 0.0),
                        max_zoom: zoom(1, 24.0),
                        visible: a.visible.get(i).is_none_or(|&v| v != 0),
                        ..LayerStyle::default()
                    }
                    .with_opacity(a.opacities.get(i * 8..)),
                }
            })
            .collect()
    }

    /// Its translation in clip units (what a clip position moves by, times its w) on a screen of `width` × `height`
    /// CSS pixels: turned with the map's `bearing` (degrees) unless anchored to the viewport
    #[must_use]
    pub fn clip_translation(&self, bearing: f64, (width, height): (f64, f64)) -> [f32; 2] {
        let [x, y] = self.translate.map(f64::from);
        let (x, y) = if self.translate_viewport {
            (x, y)
        } else {
            // A vector of the map's frame (east, south) on the screen of a camera turned by its bearing
            rotate((x, y), -bearing)
        };

        // Screen y runs down, clip y up
        [(2.0 * x / width) as f32, (-2.0 * y / height) as f32]
    }

    /// Where a point of the ground was before its translation (Mercator), as the picking on the CPU tests it, under a
    /// camera at `zoom` turned by `bearing` (degrees)
    #[must_use]
    pub fn untranslated(&self, m: DVec2, zoom: f64, bearing: f64) -> DVec2 {
        let [x, y] = self.translate.map(f64::from);
        // Anchored to the viewport: the screen's vector back in the map's frame (east, south)
        let (x, y) = if self.translate_viewport {
            rotate((x, y), bearing)
        } else {
            (x, y)
        };

        m - DVec2::new(x, y) / (TILE_SIZE * 2f64.powf(zoom))
    }
}

/// How far a chord `length` metres long sags under a sphere of `radius`
fn sag(length: f64, radius: f64) -> f64 {
    length * length / (8.0 * radius)
}

/// Bottom and top of the prisms of a tile `size` across (Mercator) in relief (metres, exaggerated as the ground is):
/// the ground's lowest and highest altitudes over it (`ground`, before exaggeration), the bottom lowered by how far the
/// ground's chords sag under the globe (the ground drawn at most one level coarser than the tile: 16 cells across
/// twice its size) and by its skirts (5 % of a tile of its size), the top raised by how far the fills' own chords sag
/// (cut at `shapes::SQUARE`); never past the body's whole range (`whole`), which holds any ground. Tight prisms are
/// what keeps the shadow volumes cheap: their walls cover the screen in a tilted view
#[must_use]
pub fn prism_heights(ground: (f32, f32), exaggeration: f32, size: f64, radius: f64, whole: (f64, f64)) -> (f64, f64) {
    let exaggeration = f64::from(exaggeration);
    let (low, high) = (f64::from(ground.0) * exaggeration, f64::from(ground.1) * exaggeration);
    let (lo, hi) = (low.min(high), low.max(high));
    // Metres across the tile at the equator: no less anywhere else
    let metres = size * std::f64::consts::TAU * radius;
    let ground_chord = 2.0 * metres / GROUND_CELLS * std::f64::consts::SQRT_2;
    let fill_chord = metres.min(shapes::SQUARE * std::f64::consts::TAU * radius) * std::f64::consts::SQRT_2;
    let bottom = lo - sag(ground_chord, radius) - 0.05 * metres - PRISM_MARGIN;
    let top = hi + sag(fill_chord, radius) + PRISM_MARGIN;

    (bottom.max(whole.0).min(lo), top.min(whole.1).max(hi))
}

/// Per sublayer, its features (first, end) from the sublayer of each feature (those of a sublayer come together, after
/// the sublayer before's); a sublayer with none: (0, 0)
#[must_use]
pub fn feature_ranges(sublayer: &[u16]) -> Vec<(u32, u32)> {
    let count = sublayer.iter().map(|&s| usize::from(s) + 1).max().unwrap_or(0);
    let mut ranges = vec![(u32::MAX, 0); count];

    for (feature, &s) in sublayer.iter().enumerate() {
        let (first, end) = &mut ranges[usize::from(s)];

        *first = (*first).min(feature as u32);
        *end = (*end).max(feature as u32 + 1);
    }

    ranges.into_iter().map(|r| if r.1 > 0 { r } else { (0, 0) }).collect()
}

/// Pairs of numbers read as `N` ranges (first, end) each: the ranges of each sublayer as the page sends them (the
/// engines clamp them to what they index)
#[must_use]
pub fn ranges<const N: usize>(numbers: &[u32]) -> Vec<[(u32, u32); N]> {
    numbers
        .chunks_exact(2 * N)
        .map(|c| std::array::from_fn(|k| (c[2 * k], c[2 * k + 1])))
        .collect()
}

/// A point (Mercator) in CSS pixels of the world at the `whole` zoom and at the next, worked out in f64 (modulo 65536:
/// exact in a shader's f32): where the patterns are anchored
#[must_use]
pub fn pattern_origin(m: DVec2, whole: f64) -> [f32; 4] {
    let at = |zoom: f64| (m * TILE_SIZE * 2f64.powf(zoom)) % 65536.0;
    let (a, b) = (at(whole), at(whole + 1.0));

    [a.x as f32, a.y as f32, b.x as f32, b.y as f32]
}

/// A range (first, end) clamped to `len`, never backwards
#[must_use]
pub fn clamp_range((first, end): (u32, u32), len: u32) -> (u32, u32) {
    let first = first.min(len);

    (first, end.min(len).max(first))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn translated(translate: [f32; 2], translate_viewport: bool) -> Sublayer {
        Sublayer {
            kind: Kind::Fill,
            dash: [0.0; 4],
            cap: 0,
            join: 0,
            miter_limit: 2.0,
            lit: false,
            translate,
            translate_viewport,
            patterned: false,
            style: LayerStyle::default(),
        }
    }

    #[test]
    fn the_picking_undoes_a_translation_where_it_was_drawn() {
        let m = DVec2::new(0.5, 0.5);
        // 512 CSS pixels at zoom 0: the whole world
        let close = |a: DVec2, b: DVec2| (a - b).length() < 1e-12;

        // Anchored to the map: east by 128 pixels, whatever the bearing
        let map = translated([128.0, 0.0], false);

        assert!(close(map.untranslated(m, 0.0, 90.0), DVec2::new(0.25, 0.5)));
        // Anchored to the viewport: right on the screen, south once the camera looks east (bearing 90)
        let viewport = translated([128.0, 0.0], true);

        assert!(close(viewport.untranslated(m, 0.0, 0.0), DVec2::new(0.25, 0.5)));
        assert!(close(viewport.untranslated(m, 0.0, 90.0), DVec2::new(0.5, 0.25)));
        // Half as far in Mercator one zoom in
        assert!(close(map.untranslated(m, 1.0, 0.0), DVec2::new(0.375, 0.5)));
    }

    #[test]
    fn sublayers_read_the_pages_arrays_whatever_their_lengths() {
        let sublayers = Sublayer::parse(&SublayerArrays {
            kinds: &[1, 3],
            zooms: &[5.0, f64::NAN],
            visible: &[1, 0],
            dashes: &[2.0, -1.0, f32::NAN, 0.0],
            opacities: &[],
            caps: &[7],
            lit: &[1],
            joins: &[1.0, f32::NAN],
            translates: &[3.0, 4.0, 1.0],
            patterned: &[],
        });
        let [line, circle] = &sublayers[..] else { panic!() };

        assert_eq!((line.kind, circle.kind), (Kind::Line, Kind::Circle));
        assert_eq!((line.style.min_zoom, line.style.max_zoom), (5.0, 24.0));
        assert_eq!(line.dash, [2.0, 0.0, 0.0, 0.0]);
        assert_eq!((line.cap, line.join, line.miter_limit), (2, 1, 2.0));
        assert!(line.lit && line.translate_viewport);
        assert_eq!((line.translate, circle.translate), ([3.0, 4.0], [0.0, 0.0]));
        assert!(!circle.style.visible && circle.cap == 1);
    }

    #[test]
    fn prisms_hold_the_ground_of_their_tile_and_no_more() {
        let radius = crate::body::geodesy::Body::EARTH.radius;
        let whole = (-3250.0, 9400.0);
        // A tile of level 14 over Paris: 30 to 130 m
        let (bottom, top) = prism_heights((30.0, 130.0), 1.0, 1.0 / 16384.0, radius, whole);

        assert!(bottom < 30.0 && bottom > -200.0, "{bottom}");
        assert!(top > 130.0 && top < 150.0, "{top}");
        // Exaggerated as the ground is
        let (b2, t2) = prism_heights((30.0, 130.0), 2.0, 1.0 / 16384.0, radius, whole);

        assert!(b2 < 60.0 && t2 > 260.0);
        // A tile of level 3: the ground's chords sag past the body's whole range, held to it; the fills' chords cut at
        // `shapes::SQUARE` sag some 4 km
        let (b3, t3) = prism_heights((0.0, 100.0), 1.0, 1.0 / 8.0, radius, whole);

        assert_eq!(b3, -3250.0);
        assert!(t3 > 3000.0 && t3 < 5000.0, "{t3}");
    }

    #[test]
    fn each_sublayer_has_its_features() {
        // Sublayer 0: two features, 1: none, 2: three
        assert_eq!(feature_ranges(&[0, 0, 2, 2, 2]), [(0, 2), (0, 0), (2, 5)]);
        assert_eq!(feature_ranges(&[]), []);
        assert_eq!(clamp_range((5, 9), 7), (5, 7));
        assert_eq!(clamp_range((9, 3), 7), (7, 7));
    }
}
