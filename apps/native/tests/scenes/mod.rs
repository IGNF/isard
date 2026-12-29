//! The scenes both backends' tests draw alike: `tests/wgpu.rs` through the application's map (`wgpu_map`), `tests/metal.rs` from the scene's
//! layers, and `tests/feature_draws.rs` without a GPU. Their data alone (a scene's layers' points, polygons, styles,
//! fields, labels, the points picked): each test makes its layers from them its own way, the same scene drawn twice.

pub mod adapter;
pub mod comparison;

use comparison::*;
use glam::DVec2;
use isard_data::style::{self, Extrusion, FeatureStyle, Fill, Primitive, TileStyles};

/// A point picked (CSS pixels) and what is under it: the layer's place among those picked and the feature
pub type Picked = ((u32, u32), Option<(u32, u32)>);

/// A block of `blocks_alone`: its place (metres east and north of the center), its side, its height, its color
pub type Block = ((f64, f64), f64, [f32; 4]);

/// `blocks_alone`'s translucent tower
pub const TOWER: [Block; 1] = [((190.0, 0.0), 150.0, [0.9, 0.3, 0.2, 0.5])];

/// A line of `vector_lines`: its sublayer, its points (metres east and north of the center), its width (CSS pixels)
/// and color
pub type Line = (u16, &'static [(f64, f64)], f32, [f32; 4]);

/// A tile's pixels as the native tests serve them: its color, darker squares of 32 pixels, a border of 2
#[must_use]
pub fn tile_pixels(z: u32, x: u32, y: u32) -> Vec<u8> {
    let hash = (z.wrapping_mul(73_856_093) ^ x.wrapping_mul(19_349_663) ^ y.wrapping_mul(83_492_791)).to_le_bytes();
    let base = [96 + hash[0] / 2, 96 + hash[1] / 2, 96 + hash[2] / 2];

    (0..256u32 * 256)
        .flat_map(|i| {
            let (px, py) = (i % 256, i / 256);
            let border = px < 2 || py < 2 || px > 253 || py > 253;
            let dark = (px / 32 + py / 32) % 2 == 1;
            let shade = |c: u8| match (border, dark) {
                (true, _) => c / 3,
                (false, true) => c - c / 5,
                (false, false) => c,
            };

            [shade(base[0]), shade(base[1]), shade(base[2]), 255]
        })
        .collect()
}

/// A square of a vector tile: its sublayer, its place (metres east and north of the center), its side, its height, its
/// color
pub type TileSquare = (u16, ((f64, f64), f64, f64, [f32; 4]));

/// Tile `key` of `vector_blocks_alone` (`isard-bindings-engine`'s `vector_tile`): a ground under it, blocks rising east, a
/// translucent tower in the east tile
#[must_use]
pub fn vector_tile(key: u32) -> Vec<TileSquare> {
    let west = if key == 0 { -120.0 } else { 60.0 };
    let ground = (0, ((west + 60.0, 0.0), 200.0, 0.0, [0.35, 0.5, 0.3, 1.0]));
    let blocks = (0..9).map(move |i| {
        let (column, row) = (f64::from(i % 3), f64::from(i / 3) - 1.0);
        let shade = 0.4 + 0.15 * column;

        (
            1,
            (
                (west + column * 60.0, row * 60.0),
                30.0,
                15.0 + 5.0 * f64::from(i) + 40.0 * f64::from(key),
                [shade as f32, 0.5, 0.85 - shade as f32 / 2.0, 1.0],
            ),
        )
    });
    let tower = (2, ((190.0, 90.0), 40.0, 160.0, [0.9, 0.3, 0.2, 0.5]));

    std::iter::once(ground)
        .chain(blocks)
        .chain((key == 1).then_some(tower))
        .collect()
}

/// `isard-bindings-engine`'s `EFFECTS`: the frame greyed (its colors, filtered), then what stands solid warmed (where the scene's
/// depth has something)
pub const EFFECTS: [(&str, bool); 2] = [
    (
        "fn effect(p: vec2<f32>, uv: vec2<f32>) -> vec4<f32> {
  let c = color(uv);
  let grey = dot(c.rgb, vec3<f32>(0.3, 0.59, 0.11));

  return vec4<f32>(mix(c.rgb, vec3<f32>(grey), fx.values[0].x), c.a);
}",
        false,
    ),
    (
        "fn effect(p: vec2<f32>, uv: vec2<f32>) -> vec4<f32> {
  let c = color_at(vec2<i32>(p));
  let d = depth_at(vec2<i32>(p));

  if (d >= 1.0) {
    return c;
  }

  return vec4<f32>(mix(c.rgb, vec3<f32>(1.0, 0.55, 0.2), 0.35), c.a);
}",
        true,
    ),
];

/// Their colors: translucent, the triangle's over the square's
pub const FILL_COLORS: [[f32; 4]; 2] = [[0.9, 0.3, 0.2, 0.7], [0.2, 0.4, 0.9, 0.8]];

/// `feature_fills`' polygons (metres east and north round the center, outer ring first): a square with a hole, a
/// triangle over it
pub const FILL_POLYGONS: [&[&[(f64, f64)]]; 2] = [
    &[
        &[(-250.0, -150.0), (150.0, -150.0), (150.0, 200.0), (-250.0, 200.0)],
        &[(-120.0, -40.0), (20.0, -40.0), (20.0, 80.0), (-120.0, 80.0)],
    ],
    &[&[(-50.0, -250.0), (250.0, -50.0), (-50.0, 250.0)]],
];

/// `flow`'s colors of its speeds (RGBA, one each)
pub const FLOW_COLORS: [f32; 8] = [0.2, 0.4, 0.9, 1.0, 0.9, 0.2, 0.2, 1.0];

/// `flow`'s speeds: blue to red from 0 to 10 m/s (its look: 2 CSS pixels wide, opaque, on the ground, 80 pixels a
/// second for 10 m/s, 40 particles each 100 × 100 CSS pixels)
pub const FLOW_SPEEDS: [f32; 2] = [0.0, 10.0];

/// `flow`'s steps: a second at 30 frames a second
pub const FLOW_STEPS: usize = 30;

/// `globe_alone`'s zoom: the whole globe in the frame
pub const GLOBE_ALONE_ZOOM: f64 = 1.2;

/// `isard-bindings-engine`'s native tests' hill (metres, its radius in degrees) round `CENTER`
pub const HILL: (f64, f64) = (1500.0, 0.05);

/// `effect_ids`' effect: each feature tinted by its index, its layer's drawn or not, the rest as it is
pub const IDS_EFFECT: &str = "fn effect(p: vec2<f32>, uv: vec2<f32>) -> vec4<f32> {
  let c = color(uv);
  let at = vec2<i32>(p);
  let feature = feature_at(at);

  if (feature == 0xffffffffu || layer_at(at) == 0u) {
    return c;
  }

  let h = f32(feature % 7u) / 6.0;

  return vec4<f32>(mix(c.rgb, vec3<f32>(h, 1.0 - h, 0.5), 0.6), c.a);
}";

/// `vector_lines`' lines: a road zigzagging across the fill, then a translucent line crossing itself over it
pub const LINES: [Line; 2] = [
    (
        1,
        &[(-180.0, -60.0), (-60.0, 40.0), (60.0, -40.0), (180.0, 60.0)],
        8.0,
        [0.25, 0.25, 0.3, 1.0],
    ),
    (
        2,
        &[(-120.0, -100.0), (120.0, 100.0), (120.0, -100.0), (-120.0, 100.0)],
        14.0,
        [0.9, 0.3, 0.2, 0.5],
    ),
];

/// `picking_over_relief`'s radius (CSS pixels: the nearest feature within it)
pub const PICK_RADIUS: f64 = 16.0;

/// `raster_alone`'s zoom: between two levels, its tiles enlarged
pub const RASTER_ALONE_ZOOM: f64 = 10.6;

/// `picking_over_relief`'s discs: `circles`' spread this many times wider, over kilometres
pub const RELIEF_CIRCLES: f64 = 120.0;

/// `fills_over_relief`'s polygon over the hill (kilometres, outer ring first): a square with a hole, of one color
pub const RELIEF_POLYGON: [&[(f64, f64)]; 2] = [
    &[(-14.0, -10.0), (12.0, -10.0), (12.0, 14.0), (-14.0, 14.0)],
    &[(-5.0, -2.0), (3.0, -2.0), (3.0, 5.0), (-5.0, 5.0)],
];

/// `feature_lines`' lines: on the ground a road and a translucent line crossing itself (`LINES`' points), in space a line
/// rising from the ground to 300 metres over them (metres east and north, then its heights)
pub const SPACE_LINE: [(f64, f64, f64); 4] = [
    (-200.0, 120.0, 0.0),
    (-60.0, 120.0, 150.0),
    (60.0, 120.0, 300.0),
    (200.0, 120.0, 300.0),
];

/// Floats of a feature's style (`styleFeatures`): its color, its second color, its two sizes as zoom stops
pub const STYLE_FLOATS: usize = 32;

/// A vector tile's features of these styles, each the same at every zoom (`TileStyles`)
#[must_use]
pub fn vector_tile_styles(primitives: impl IntoIterator<Item = Primitive>) -> TileStyles {
    TileStyles {
        zooms: [0.0; 4],
        features: primitives
            .into_iter()
            .map(|primitive| FeatureStyle {
                zoom_range: [0.0, 0.0],
                primitive,
            })
            .collect(),
        patterns: Vec::new(),
    }
}

/// A vector tile's fill of a color
#[must_use]
pub fn vector_fill(color: [f32; 4]) -> Primitive {
    Primitive::Fill(Fill {
        color,
        end_color: color,
        pattern: None,
    })
}

/// A vector tile's line of a color, `width` CSS pixels across
#[must_use]
pub fn vector_line(color: [f32; 4], width: f32) -> Primitive {
    Primitive::Line(style::Line {
        color,
        end_color: color,
        width: [width; 4],
        offset: [0.0; 4],
        blur: 0.0,
        pattern: None,
    })
}

/// A vector tile's building of a color, `height` metres high
#[must_use]
pub fn vector_block(color: [f32; 4], height: f32) -> Primitive {
    Primitive::Extrusion(Extrusion {
        color,
        end_color: color,
        height: [height; 4],
        base: [0.0; 4],
        pattern: None,
        landmark: false,
    })
}

/// `symbols`' layer style: its shaped size at every zoom, opaque, shown at every zoom, not hidden by buildings
pub const SYMBOL_STOPS: [f32; 8] = [0.0, 10.0, 15.0, 22.0, 1.0, 1.0, 1.0, 1.0];

/// Frames a timing draws, after as many to warm up
pub const TIMED_FRAMES: usize = 200;

/// `feature_volumes`' heights: per feature its floor and ceiling (metres), above the ground; `FILL_POLYGONS` their
/// polygons
pub const VOLUME_HEIGHTS: [f32; 8] = [0.0, 60.0, 0.0, 0.0, 40.0, 120.0, 0.0, 0.0];

/// Metres per Mercator unit at the equator (the world's width)
pub const WORLD_METRES: f64 = 40_075_016.686;

/// `isard-bindings-engine`'s `circles`' points: a grid of 7 × 5, 40 metres apart round the center (metres east and north)
#[must_use]
pub fn circle_points() -> Vec<(f64, f64)> {
    (0..35)
        .map(|i| (f64::from(i % 7 - 3) * 40.0, f64::from(i / 7 - 2) * 40.0))
        .collect()
}

/// `isard-bindings-engine`'s `circles`' style of point `i`: its color across the grid, a dark stroke, its radius growing (CSS pixels)
#[must_use]
pub fn circle_style(i: usize) -> [f32; STYLE_FLOATS] {
    let mut floats = [0.0; STYLE_FLOATS];
    let shade = i as f32 / 35.0;

    floats[..4].copy_from_slice(&[0.9 - 0.6 * shade, 0.4, 0.2 + 0.7 * shade, 1.0]);
    floats[4..8].copy_from_slice(&[0.1, 0.1, 0.15, 1.0]);
    floats[12..16].fill(4.0 + (i % 7) as f32 * 1.5);
    floats[20..24].fill(1.5);

    floats
}

/// A fill layer's points (Mercator, interleaved), its rings' first points and its polygons' first rings, from
/// `polygons` (each its rings, the outer first; metres round `center`, `unit` Mercator units a metre)
#[must_use]
pub fn fill_geometry(center: DVec2, unit: f64, polygons: &[&[&[(f64, f64)]]]) -> (Vec<f64>, Vec<u32>, Vec<u32>) {
    let rings: Vec<&[(f64, f64)]> = polygons.iter().flat_map(|rings| rings.iter().copied()).collect();
    let points = rings
        .iter()
        .flat_map(|ring| ring.iter())
        .flat_map(|&(east, north)| [center.x + east * unit, center.y - north * unit])
        .collect();
    let ring_start = std::iter::once(0)
        .chain(rings.iter().scan(0, |end, ring| {
            *end += ring.len() as u32;
            Some(*end)
        }))
        .collect();
    let polygon_start = std::iter::once(0)
        .chain(polygons.iter().scan(0, |end, rings| {
            *end += rings.len() as u32;
            Some(*end)
        }))
        .collect();

    (points, ring_start, polygon_start)
}

/// A fill's style: its color
#[must_use]
pub fn fill_style(color: [f32; 4]) -> [f32; STYLE_FLOATS] {
    let mut floats = [0.0; STYLE_FLOATS];

    floats[..4].copy_from_slice(&color);
    floats[4..8].copy_from_slice(&color);

    floats
}

/// `flow`'s field: 4 × 4 points over a tenth of a degree round the center, a wind of 5 m/s towards the east and 2
/// towards the north; its bounds (west, south, east, north)
#[must_use]
pub fn flow_field() -> (Vec<f32>, Vec<f32>, [f64; 4]) {
    (
        vec![5.0; 16],
        vec![2.0; 16],
        [CENTER.0 - 0.05, CENTER.1 - 0.05, CENTER.0 + 0.05, CENTER.1 + 0.05],
    )
}

/// `symbols`' glyph atlas: a page of 64 × 64 texels holding 16 glyphs of 16 × 16, each a disc of signed distances
/// (its edge at 0.75, 192 of 255, as the glyph ranges have it), a little smaller from one glyph to the next
#[must_use]
pub fn glyph_page() -> Vec<u8> {
    (0..64 * 64)
        .map(|i| {
            let (x, y) = (i % 64, i / 64);
            let glyph = (y / 16) * 4 + x / 16;
            let (dx, dy) = (f64::from(x % 16) - 7.5, f64::from(y % 16) - 7.5);
            let radius = 6.0 - f64::from(glyph) * 0.2;
            let distance = (dx * dx + dy * dy).sqrt() - radius;

            ((0.75 - distance / 16.0).clamp(0.0, 1.0) * 255.0) as u8
        })
        .collect()
}

/// `glyph_page`'s 16 glyphs as a map's glyph atlas takes them (`Atlases::add_glyphs`): for each its font's number (0),
/// its code point (its number), its width and height, then their bitmaps one after the other
#[must_use]
pub fn glyph_bitmaps() -> (Vec<u32>, Vec<u8>) {
    let page = glyph_page();
    let glyphs = (0..16u32).flat_map(|glyph| [0, glyph, 16, 16]).collect();
    let bitmaps = (0..16usize)
        .flat_map(|glyph| {
            let (left, top) = ((glyph % 4) * 16, (glyph / 4) * 16);

            (0..16).flat_map(move |row| (0..16).map(move |column| (top + row) * 64 + left + column))
        })
        .map(|texel| page[texel])
        .collect();

    (glyphs, bitmaps)
}

/// `symbol_labels`' quads moved from `glyph_page` to the places `Atlases::add_glyphs` gave its glyphs (x, y each)
#[must_use]
pub fn quads_at(quads: &[f32], places: &[i32]) -> Vec<f32> {
    let (quads, _) = quads.as_chunks::<11>();

    quads
        .iter()
        .flat_map(|&quad| {
            let (u, v) = (quad[5], quad[6]);
            let glyph = (v / 16.0) as usize * 4 + (u / 16.0) as usize;
            let (x, y) = (places[glyph * 2] as f32, places[glyph * 2 + 1] as f32);
            let mut moved = quad;

            moved[5..9].copy_from_slice(&[x, y, x + 16.0, y + 16.0]);
            moved
        })
        .collect()
}

/// A line layer's points (Mercator, interleaved), its lines' first points and their features, from `lines` (metres round
/// `center`, `unit` Mercator units a metre)
#[must_use]
pub fn line_geometry(center: DVec2, unit: f64, lines: &[&[(f64, f64)]]) -> (Vec<f64>, Vec<u32>, Vec<u32>) {
    let points = lines
        .iter()
        .flat_map(|points| points.iter())
        .flat_map(|&(east, north)| [center.x + east * unit, center.y - north * unit])
        .collect();
    let start = std::iter::once(0)
        .chain(lines.iter().scan(0, |end, points| {
            *end += points.len() as u32;
            Some(*end)
        }))
        .collect();

    (points, start, (0..lines.len() as u32).collect())
}

/// A line's style: its color, its width (CSS pixels)
#[must_use]
pub fn line_style(color: [f32; 4], width: f32) -> [f32; STYLE_FLOATS] {
    let mut floats = [0.0; STYLE_FLOATS];

    floats[..4].copy_from_slice(&color);
    floats[4..8].copy_from_slice(&color);
    floats[12..16].fill(width);

    floats
}

/// `isard-bindings-engine`'s `models`' instances (`Instance::parse`'s numbers each)
#[must_use]
pub fn model_instances() -> Vec<f64> {
    [
        (-0.0012, 0.0006, 0.0, 3.0),
        (0.0013, 0.0004, 35.0, 3.5),
        (0.0, -0.0010, 70.0, 2.5),
    ]
    .iter()
    .flat_map(|&(dlon, dlat, heading, scale)| [CENTER.0 + dlon, CENTER.1 + dlat, 0.0, heading, 0.0, 0.0, scale])
    .collect()
}

/// A network's grid: `side` × `side` nodes `spacing` metres apart round `center` (`unit` Mercator units a metre), each
/// joined to its east and south neighbours; its nodes (Mercator, interleaved), its edges, and the values of a front
/// from the north-west corner (one node unreached)
#[must_use]
pub fn network_grid(center: DVec2, unit: f64, (side, spacing): (u32, f64)) -> (Vec<f64>, Vec<u32>, Vec<f32>) {
    let half = f64::from(side - 1) / 2.0;
    let nodes: Vec<(u32, u32)> = (0..side).flat_map(|j| (0..side).map(move |i| (i, j))).collect();
    let mercator = nodes
        .iter()
        .flat_map(|&(i, j)| {
            let (east, north) = ((f64::from(i) - half) * spacing, (half - f64::from(j)) * spacing);

            [center.x + east * unit, center.y - north * unit]
        })
        .collect();
    let edges = nodes
        .iter()
        .flat_map(|&(i, j)| {
            let n = j * side + i;
            let east = (i + 1 < side).then_some([n, n + 1]);
            let south = (j + 1 < side).then_some([n, n + side]);

            east.into_iter().chain(south).flatten()
        })
        .collect();
    let values = nodes
        .iter()
        .map(|&(i, j)| {
            if (i, j) == (side - 1, 0) {
                -1.0
            } else {
                (i + j) as f32 * 60.0
            }
        })
        .collect();

    (mercator, edges, values)
}

/// A network's style: its width and halo's (CSS pixels, at every zoom), its maximum, contours every 120, opaque,
/// its halo's opacity, grey where unreached, no fade
#[must_use]
pub fn network_style(width: f64, halo: (f64, f64), max: f64) -> isard_layers::networks::style::NetworkStyle {
    use isard_layers::networks::style::{NetworkStyle, Width};

    NetworkStyle {
        width: Width::Constant(width),
        halo: Width::Constant(halo.0),
        max,
        contour: 120.0,
        opacity: 1.0,
        halo_opacity: halo.1,
        unreached_color: "rgb(128, 128, 128)".to_owned(),
        ..NetworkStyle::default()
    }
}

/// `picking`'s answers as written: a line a point, `x y` then the layer's place among those picked and the feature, or
/// `-` for none
#[must_use]
pub fn pick_lines(hits: &[Picked]) -> String {
    hits.iter()
        .map(|&((x, y), hit)| match hit {
            Some((layer, index)) => format!("{x} {y} {layer} {index}\n"),
            None => format!("{x} {y} -\n"),
        })
        .collect()
}

/// `picking`'s points (CSS pixels): a grid of 16 × 10 over the frame
#[must_use]
pub fn pick_points() -> Vec<(u32, u32)> {
    (0..10)
        .flat_map(|j| (0..16).map(move |i| (20 + 40 * i, 20 + 40 * j)))
        .collect()
}

/// The pictures that differ from another one by less than `MAX_DIFF`, with that other one, which is drawn by the same
/// scene without what the picture is about (the cut, the fifth layer). A test of the first also wants its frame nearer to
/// it than to the second: within the tolerance alone, it would pass with nothing cut and no fifth layer
pub const NEAR_PICTURES: [(&str, &str); 3] = [
    ("tiles3d_clipped", "tiles3d"),
    ("tiles3d_splats_clipped", "tiles3d_splats"),
    ("five-raster-layers-over-relief", "raster-layers-over-relief"),
];

/// The other picture `name` must be told from, if it has one (`NEAR_PICTURES`)
#[must_use]
pub fn near_picture(name: &str) -> Option<&'static str> {
    NEAR_PICTURES
        .iter()
        .find(|(picture, _)| *picture == name)
        .map(|&(_, other)| other)
}

/// The colors of `symbols`' four words, in the order of `symbol_labels`
pub const SYMBOL_FILLS: [[f32; 4]; 4] = [
    [0.1, 0.1, 0.15, 1.0],
    [0.6, 0.1, 0.1, 1.0],
    [0.1, 0.3, 0.6, 1.0],
    [0.1, 0.45, 0.2, 1.0],
];

/// Checks that each of `symbols`' words is in the frame `drawn` as in `picture`: at least half as many pixels of its
/// color. The words cover about 1 % of the picture, one of them less than `MAX_DIFF`
///
/// # Panics
///
/// A word missing from the frame or from the picture
pub fn assert_words_drawn(drawn: &[u8], picture: &[u8]) {
    let max = 35_215.0 * THRESHOLD * THRESHOLD;

    for fill in SYMBOL_FILLS {
        let color = fill.map(|channel| (channel * 255.0).round() as u8);
        let count = |pixels: &[u8]| {
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|&&pixel| color_delta(pixel, color) <= max)
                .count()
        };
        let (shown, expected) = (count(drawn), count(picture));

        assert!(expected > 0, "no word of color {color:?} in the picture");
        assert!(
            shown * 2 >= expected,
            "the word of color {color:?}: {shown} pixels, {expected} in the picture"
        );
    }
}

/// `symbols`' labels (metres east and north round the center): four words of four glyphs, the glyph atlas's in turn;
/// their anchors (Mercator, interleaved), boxes, styles and quads as `setSymbols` takes them
#[must_use]
pub fn symbol_labels(center: DVec2, unit: f64) -> (Vec<f64>, Vec<f32>, Vec<f32>, Vec<f32>) {
    const PLACES: [(f64, f64); 4] = [(-150.0, 100.0), (120.0, 80.0), (-60.0, -90.0), (160.0, -120.0)];
    let anchors = PLACES
        .iter()
        .flat_map(|&(east, north)| [center.x + east * unit, center.y - north * unit])
        .collect();
    let boxes = PLACES.iter().flat_map(|_| [-24.0, -8.0, 24.0, 8.0]).collect();
    let styles = SYMBOL_FILLS
        .iter()
        .flat_map(|&fill| isard_layers::labels::placement::text_style(fill, [1.0; 4], 2.0))
        .collect();
    let quads = (0..4u32)
        .flat_map(|label| {
            (0..4u32).flat_map(move |k| {
                let glyph = (label * 4 + k) % 16;
                let (u, v) = (f64::from(glyph % 4) * 16.0, f64::from(glyph / 4) * 16.0);

                [
                    label as f32,
                    -24.0 + k as f32 * 12.0,
                    -8.0,
                    12.0,
                    16.0,
                    u as f32,
                    v as f32,
                    (u + 16.0) as f32,
                    (v + 16.0) as f32,
                    1.0,
                    0.0,
                ]
            })
        })
        .collect();

    (anchors, boxes, styles, quads)
}

/// A volume's style: its color, its outline's color and width (CSS pixels)
#[must_use]
pub fn volume_style(color: [f32; 4]) -> [f32; STYLE_FLOATS] {
    let mut floats = [0.0; STYLE_FLOATS];

    floats[..4].copy_from_slice(&color);
    floats[4..8].copy_from_slice(&[0.1, 0.1, 0.15, 1.0]);
    floats[12..16].fill(2.0);

    floats
}

/// The screen's center in Mercator
#[must_use]
pub fn mercator_center() -> DVec2 {
    DVec2::new(
        (CENTER.0 + 180.0) / 360.0,
        (1.0 - CENTER.1.to_radians().tan().asinh() / std::f64::consts::PI) / 2.0,
    )
}

/// `tiles3d`'s zoom: its tile across a third of the frame
pub const TILESET_ZOOM: f64 = 16.8;
/// Where `tiles3d`'s camera looks: 90 metres south of its tile, on the bare ground (a camera over the tile rests on its
/// top, measured by the engine's probe: the scene's frame has none)
pub const TILESET_VIEW: (f64, f64) = (CENTER.0, CENTER.1 - 0.000_81);

/// A box cutting what is inside it, as an engine keeps it: `numbers` its foot's center (longitude, latitude in
/// degrees, metres above the ellipsoid), its width, length and height (metres), its heading (degrees clockwise from
/// north of its length); `section` the color of the faces the cut opens (RGB 0-1), None to leave them open
#[must_use]
pub fn clip_box(numbers: [f64; 7], section: Option<[f32; 3]>) -> isard_analysis::visibility::clip::PlacedVolume {
    let [lon, lat, altitude, width, length, height, heading] = numbers;

    isard_analysis::visibility::clip::PlacedVolume {
        foot: glam::DVec3::new(lon, lat, altitude),
        reference: isard_map::ground::AltitudeReference::Ellipsoid,
        height,
        heading: heading.to_radians(),
        shape: isard_analysis::visibility::clip::Shape::Box(glam::DVec2::new(width, length) / 2.0),
        inside: true,
        section,
    }
}

/// A clipping volume cutting `tiles3d`'s tile (`clip_box`'s numbers): a box of 16 × 16 metres at its center from 6
/// metres up, turned by 30°, what is inside cut away, the faces the cut opens filled (`TILESET_SECTION`)
pub const TILESET_CLIP: [f64; 7] = [CENTER.0, CENTER.1, 6.0, 16.0, 16.0, 60.0, 30.0];
/// The color of the faces `TILESET_CLIP` opens (RGB 0-1)
pub const TILESET_SECTION: [f32; 3] = [0.85, 0.8, 0.75];
/// A clipping volume cutting the city's blocks and models (`blocks-alone`, `models`): a box of 110 × 110 metres at the
/// center from 12 metres up, turned by 30°, what is inside cut away, the faces it opens filled (`TILESET_SECTION`)
pub const CITY_CLIP: [f64; 7] = [CENTER.0, CENTER.1, 12.0, 110.0, 110.0, 200.0, 30.0];

/// Where `tiles3d`'s tileset is served (its tile beside it: `TILESET_MODEL`)
pub const TILESET_URL: &str = "https://tiles3d.test/tileset.json";
/// Where its tile is served: the models' file (`data/pictures/model.glb`)
pub const TILESET_MODEL: &str = "https://tiles3d.test/model.glb";

/// `tiles3d`'s tileset: a tile of the models' file (a textured box and a glass pyramid, `y` up as glTF), its frame the
/// ground's at `CENTER` (east, north, up; column-major), refined no further
#[must_use]
pub fn tileset_json() -> String {
    tileset_json_at(1.0)
}

/// `tileset_json`, its models at `scale` times their size about their origin
fn tileset_json_at(scale: f64) -> String {
    let (lon, lat) = CENTER;
    let [east, north, up] = isard_geodesy::body::enu(lon, lat);
    let origin = isard_geodesy::body::to_ecef(lon, lat, 0.0);
    let transform: Vec<String> = [east, north, up]
        .iter()
        .flat_map(|axis| [axis.x * scale, axis.y * scale, axis.z * scale, 0.0])
        .chain([origin.x, origin.y, origin.z, 1.0])
        .map(|v| format!("{v}"))
        .collect();

    format!(
        r#"{{"asset":{{"version":"1.1"}},"geometricError":100,"root":{{"transform":[{}],"boundingVolume":{{"sphere":[0,0,0,200]}},"geometricError":0,"refine":"REPLACE","content":{{"uri":"model.glb"}}}}}}"#,
        transform.join(",")
    )
}

/// Where `tiles3d`'s tileset at half its size is served (`half_tileset_json`), and its tile
pub const HALF_TILESET_URL: &str = "https://tiles3d.test/half/tileset.json";
pub const HALF_TILE: &str = "https://tiles3d.test/half/model.glb";
/// Where the tileset whose finer tile never arrives is served (`waiting_tileset_json`), its coarse tile, and the
/// finer one a test's server keeps waiting
pub const WAITING_TILESET_URL: &str = "https://tiles3d.test/waiting/tileset.json";
pub const WAITING_TILE: &str = "https://tiles3d.test/waiting/model.glb";
pub const WAITING_FINER_TILE: &str = "https://tiles3d.test/waiting/finer.glb";

/// `tiles3d`'s tileset, its models at half their size about their origin on the ground: inside `tiles3d`'s
#[must_use]
pub fn half_tileset_json() -> String {
    tileset_json_at(0.5)
}

/// `tiles3d`'s tileset with a finer tile under its root, replacing it: while that tile is loading, the root is drawn
/// in its place (a stand-in, at its level in the stencil)
#[must_use]
pub fn waiting_tileset_json() -> String {
    let finer =
        r#""children":[{"boundingVolume":{"sphere":[0,0,0,200]},"geometricError":0,"content":{"uri":"finer.glb"}}]"#;

    tileset_json().replace(
        r#""geometricError":0,"refine":"REPLACE","#,
        &format!(r#""geometricError":100,"refine":"REPLACE",{finer},"#),
    )
}

/// Where `tiles3d_ktx2`'s tileset is served (its tile beside it: `KTX2_TILE`)
pub const KTX2_TILESET_URL: &str = "https://tiles3d.test/ktx2/tileset.json";
/// Where its tile is served: the Lille photomesh tile, its images in KTX2 (`crates/technique/graphic-engine/data/lille_ktx2.glb`)
pub const KTX2_TILE: &str = "https://tiles3d.test/ktx2/lille_ktx2.glb";
/// The centre of that tile's mesh (ECEF metres): its glb was cut from a b3dm without its `RTC_CENTER`
pub const KTX2_CENTER: [f64; 3] = [4_056_896.270_481_2, 202_047.449_822_138, 4_900_910.163_547_64];
/// `tiles3d_ktx2`'s zoom
pub const KTX2_ZOOM: f64 = 12.0;

/// `tiles3d_ktx2`'s tileset: the Lille tile at its centre (`y` up as glTF), refined no further
#[must_use]
pub fn ktx2_tileset_json() -> String {
    let [x, y, z] = KTX2_CENTER;

    format!(
        r#"{{"asset":{{"version":"1.1"}},"geometricError":1000,"root":{{"transform":[1,0,0,0,0,1,0,0,0,0,1,0,{x},{y},{z},1],"boundingVolume":{{"sphere":[0,0,0,7000]}},"geometricError":0,"refine":"REPLACE","content":{{"uri":"lille_ktx2.glb"}}}}}}"#
    )
}

/// Where `tiles3d_ktx2`'s camera looks: 5.5 km south of the tile's centre, on the bare ground (as `TILESET_VIEW`)
#[must_use]
pub fn ktx2_view() -> (f64, f64) {
    let [x, y, z] = KTX2_CENTER;
    let geodetic = isard_geodesy::body::from_ecef(glam::DVec3::new(x, y, z));

    (geodetic.x, geodetic.y - 0.05)
}

/// Where `tiles3d_features`' tileset is served (its tile beside it: `FEATURES_TILE`)
pub const FEATURES_TILESET_URL: &str = "https://tiles3d.test/features/tileset.json";
/// Where its tile is served: the 3D Tiles samples' instanced tile, 25 instances each a feature of its batch table
/// (`crates/domain/layers/data/tiles3d/instancedWithBatchTable.i3dm`)
pub const FEATURES_TILE: &str = "https://tiles3d.test/features/instanced.i3dm";
/// The centre of its instances (ECEF metres)
pub const FEATURES_CENTER: [f64; 3] = [1_215_013.84, -4_736_316.76, 4_081_608.45];
/// `tiles3d_features`' zoom
pub const FEATURES_ZOOM: f64 = 16.4;

/// `tiles3d_features`' tileset: the instanced tile (its instances in ECEF), as 3D Tiles 1.0 (`y` up), refined no
/// further
#[must_use]
pub fn features_tileset_json() -> String {
    let [x, y, z] = FEATURES_CENTER;

    format!(
        r#"{{"asset":{{"version":"1.0"}},"geometricError":100,"root":{{"boundingVolume":{{"sphere":[{x},{y},{z},200]}},"geometricError":0,"refine":"REPLACE","content":{{"uri":"instanced.i3dm"}}}}}}"#
    )
}

/// Where `tiles3d_features`' camera looks: 250 metres south of the instances, on the bare ground (as `TILESET_VIEW`)
#[must_use]
pub fn features_view() -> (f64, f64) {
    let [x, y, z] = FEATURES_CENTER;
    let geodetic = isard_geodesy::body::from_ecef(glam::DVec3::new(x, y, z));

    (geodetic.x, geodetic.y - 0.002_25)
}

/// `tiles3d_features`' colors of a tile's `count` features: each its own (RGBA, opaque), every fifth hidden (alpha
/// 1/255), as an application's function gives them
#[must_use]
pub fn feature_rgba(count: u32) -> Vec<u8> {
    (0..count)
        .flat_map(|i| {
            let alpha = if i % 5 == 4 { 1 } else { 255 };

            [(i * 37 % 256) as u8, (i * 91 % 256) as u8, 180, alpha]
        })
        .collect()
}

/// Where `tiles3d_splats`' tileset is served (its tile beside it: `SPLATS_TILE`)
pub const SPLATS_TILESET_URL: &str = "https://tiles3d.test/splats/tileset.json";
/// Where its tile is served: `splats_glb`
pub const SPLATS_TILE: &str = "https://tiles3d.test/splats/splats.glb";

/// `tiles3d_splats`' tileset: `splats_glb` at the center, in the ground's frame (as `tileset_json`), refined no further
#[must_use]
pub fn splats_tileset_json() -> String {
    tileset_json().replace("model.glb", "splats.glb")
}

/// A clipping volume cutting `splats_glb`'s splats (`clip_box`'s numbers): a box of 30 × 30 metres at the
/// tileset's center, from 50 metres under the ground to 250 over it, what is inside cut away (the projection's kernel
/// moves each cut splat out of the view)
pub const SPLATS_CLIP: [f64; 7] = [CENTER.0, CENTER.1, -50.0, 30.0, 30.0, 300.0, 0.0];

/// A GLB of 36 Gaussian splats (`KHR_gaussian_splatting`, its accessors): a grid of 6 × 6 rising in steps, each at
/// its own depth along any view (the sort's places within one of its 65,536 bins are not stable), its own color,
/// round, 3 metres across, a little translucent
#[must_use]
pub fn splats_glb() -> Vec<u8> {
    let count = 36usize;
    let positions: Vec<f32> = (0..count)
        .flat_map(|i| {
            let (column, row) = ((i % 6) as f32 - 2.5, (i / 6) as f32 - 2.5);

            // glTF's y up: east, up, south
            [column * 12.0, 10.0 + i as f32 * 1.7, row * 12.0 + i as f32 * 0.37]
        })
        .collect();
    let rotations: Vec<f32> = (0..count).flat_map(|_| [0.0, 0.0, 0.0, 1.0]).collect();
    let scales: Vec<f32> = (0..count).flat_map(|_| [3.0, 3.0, 3.0]).collect();
    let colors: Vec<f32> = (0..count)
        .flat_map(|i| {
            let t = i as f32 / 35.0;

            [0.9 - 0.7 * t, 0.3 + 0.4 * t, 0.2 + 0.7 * t, 0.85]
        })
        .collect();
    let mut bin = Vec::new();
    let mut views = Vec::new();

    for part in [&positions, &rotations, &scales, &colors] {
        let bytes: &[u8] = bytemuck::cast_slice(part);

        views.push(format!(
            r#"{{"buffer":0,"byteOffset":{},"byteLength":{}}}"#,
            bin.len(),
            bytes.len()
        ));
        bin.extend_from_slice(bytes);
    }

    let json = format!(
        r#"{{"asset":{{"version":"2.0"}},"extensionsUsed":["KHR_gaussian_splatting"],"scene":0,"scenes":[{{"nodes":[0]}}],"nodes":[{{"mesh":0}}],"meshes":[{{"primitives":[{{"mode":0,"attributes":{{"POSITION":0,"KHR_gaussian_splatting:ROTATION":1,"KHR_gaussian_splatting:SCALE":2,"COLOR_0":3}},"extensions":{{"KHR_gaussian_splatting":{{}}}}}}]}}],"accessors":[{{"bufferView":0,"componentType":5126,"count":{count},"type":"VEC3","min":[-30,10,-30],"max":[30,80,40]}},{{"bufferView":1,"componentType":5126,"count":{count},"type":"VEC4"}},{{"bufferView":2,"componentType":5126,"count":{count},"type":"VEC3"}},{{"bufferView":3,"componentType":5126,"count":{count},"type":"VEC4"}}],"bufferViews":[{}],"buffers":[{{"byteLength":{}}}]}}"#,
        views.join(","),
        bin.len()
    );
    let mut json = json.into_bytes();

    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }

    let mut glb = Vec::new();

    glb.extend_from_slice(b"glTF");
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&((12 + 8 + json.len() + 8 + bin.len()) as u32).to_le_bytes());
    glb.extend_from_slice(&(json.len() as u32).to_le_bytes());
    glb.extend_from_slice(b"JSON");
    glb.extend_from_slice(&json);
    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(b"BIN\0");
    glb.extend_from_slice(&bin);

    glb
}

/// Where `copc`'s point cloud is served, a range at a time (`copc_file`)
pub const COPC_URL: &str = "https://points.test/cloud.copc.laz";
/// Where `copc_file`'s points are served as an EPT (`ept_files`): its `ept.json`, its hierarchy and its node beside
pub const EPT_URL: &str = "https://points.test/ept/ept.json";
/// Where `copc_file`'s points are served as a Potree 2.0 (`potree_files`): its `metadata.json`, `hierarchy.bin` and
/// `octree.bin` beside
pub const POTREE_URL: &str = "https://points.test/potree/metadata.json";
/// Where `copc_file`'s points are served as a Potree 1.x (`potree1_files`): its `cloud.js`, its octree in `data/`
pub const POTREE1_URL: &str = "https://points.test/potree1/cloud.js";
/// Where its points in Lambert-93 are served (`copc_lambert93_file`)
pub const COPC_LAMBERT93_URL: &str = "https://points.test/lambert93.copc.laz";
/// Where `copc`'s camera looks (longitude, latitude, zoom, pitch, bearing): 45 metres south of the cloud, on the bare
/// ground, the cloud filling the middle of the picture
pub const COPC_VIEW: (f64, f64, f64, f64, f64) = (CENTER.0, CENTER.1 - 0.000_4, 18.2, 55.0, 20.0);
/// A clipping volume cutting `copc_file`'s cloud (`clip_box`'s numbers): a box of 24 × 24 × 40 metres at its
/// center, turned by 30°, what is inside cut away; each point tested in its vertex shader and moved out of the view
/// when cut
pub const COPC_CLIP: [f64; 7] = [CENTER.0, CENTER.1, -5.0, 24.0, 24.0, 40.0, 30.0];

/// Metres of the earth's radius the cloud's CRS takes (`copc_inverse`)
const COPC_RADIUS: f64 = 6_371_000.0;

/// `copc_file`'s CRS: its x, y pairs (metres east and north of `CENTER`, an equirectangular plane) to longitudes,
/// latitudes; its altitudes above the ellipsoid
#[must_use]
pub fn copc_inverse(xy: &[f64]) -> Vec<f64> {
    let (lon, lat) = CENTER;
    let degrees = 180.0 / std::f64::consts::PI / COPC_RADIUS;

    xy.as_chunks::<2>()
        .0
        .iter()
        .flat_map(|[x, y]| [lon + x * degrees / lat.to_radians().cos(), lat + y * degrees])
        .collect()
}

/// Where `copc_file`'s points are in a CRS: their metres east and north of `CENTER` as they are (`copc_inverse`'s
/// plane), or in Lambert-93 (EPSG:2154) about `CENTER`'s, the file's offset
#[derive(Clone, Copy, PartialEq, Eq)]
enum CopcCrs {
    Plane,
    Lambert93,
}

impl CopcCrs {
    /// The file's coordinates of a point `x`, `y` metres east and north of `CENTER`, and of `CENTER` itself (the
    /// header's offset, the octree's center)
    fn place(self, x: f64, y: f64) -> ([f64; 2], [f64; 2]) {
        match self {
            Self::Plane => ([x, y], [0.0, 0.0]),
            Self::Lambert93 => {
                let lambert = isard_geodesy::crs::Crs::from_epsg(2154).expect("Lambert-93");
                let lonlat = copc_inverse(&[x, y]);
                let at = lambert.forward(lonlat[0], lonlat[1]);
                let center = lambert.forward(CENTER.0, CENTER.1);

                ([at.x, at.y], [center.x, center.y])
            }
        }
    }
}

/// Lambert-93's WKT as a LAS file holds it, NGF-IGN69 its heights: the engine reads EPSG:2154 from it, and the geoid
const LAMBERT_93_WKT: &str = r#"COMPD_CS["RGF93 v1 / Lambert-93 + NGF-IGN69 height",PROJCS["RGF93 v1 / Lambert-93",GEOGCS["RGF93 v1",DATUM["Reseau_Geodesique_Francais_1993_v1",SPHEROID["GRS 1980",6378137,298.257222101]],PRIMEM["Greenwich",0],UNIT["degree",0.0174532925199433]],PROJECTION["Lambert_Conformal_Conic_2SP"],PARAMETER["latitude_of_origin",46.5],PARAMETER["central_meridian",3],PARAMETER["standard_parallel_1",49],PARAMETER["standard_parallel_2",44],PARAMETER["false_easting",700000],PARAMETER["false_northing",6600000],UNIT["metre",1],AUTHORITY["EPSG","2154"]],VERT_CS["NGF-IGN69 height",VERT_DATUM["Nivellement General de la France - IGN69",2005],UNIT["metre",1],AUTHORITY["EPSG","5720"]]]"#;

/// The records of `copc_file`'s points (LAS point format 7: x, y, z, intensity, returns, class, RGB of 16 bits): a
/// square of 40 × 40 points 1.5 metres apart on the ground, a dome of 600 over it, colored by height and by class; in
/// `crs` (millimetres from its offset)
fn copc_records(crs: CopcCrs) -> Vec<[u8; 36]> {
    let mut points: Vec<([f64; 3], u8)> = Vec::new();

    for i in 0..40 {
        for j in 0..40 {
            points.push((
                [
                    (f64::from(i) - 19.5) * 1.5,
                    (f64::from(j) - 19.5) * 1.5,
                    0.3 * f64::from((i + j) % 3),
                ],
                2,
            ));
        }
    }
    for k in 0..600 {
        // A golden spiral over a hemisphere of 18 metres
        let t = (f64::from(k) + 0.5) / 600.0;
        let (polar, azimuth) = (t.acos(), f64::from(k) * 2.399_963);

        points.push((
            [
                18.0 * polar.sin() * azimuth.cos(),
                18.0 * polar.sin() * azimuth.sin(),
                18.0 * polar.cos(),
            ],
            6,
        ));
    }

    points
        .iter()
        .enumerate()
        .map(|(n, &([x, y, z], class))| {
            let mut r = [0u8; 36];
            let height = (z / 18.0).clamp(0.0, 1.0);
            let rgb = if class == 6 {
                [0.95 - 0.5 * height, 0.35 + 0.4 * height, 0.2 + 0.7 * height]
            } else {
                [0.45, 0.55, 0.3]
            };

            // Millimetres (the header's scale) from the offset, the CRS's metres
            let ([cx, cy], [ox, oy]) = crs.place(x, y);

            [cx - ox, cy - oy, z].iter().enumerate().for_each(|(i, v)| {
                r[i * 4..i * 4 + 4].copy_from_slice(&((v * 1000.0).round() as i32).to_le_bytes());
            });
            r[12..14].copy_from_slice(&((n * 37 % 4000) as u16).to_le_bytes());
            r[14] = 0x11;
            r[16] = class;
            rgb.iter().enumerate().for_each(|(i, c)| {
                r[30 + i * 2..32 + i * 2].copy_from_slice(&((c * 65535.0) as u16).to_le_bytes());
            });

            r
        })
        .collect()
}

/// A VLR or an EVLR: its header (`long`: an EVLR's, its length in 64 bits) and its data
fn las_record(user: &str, record: u16, data: &[u8], long: bool) -> Vec<u8> {
    let mut out = vec![0u8; 2];
    let mut id = [0u8; 16];

    id[..user.len()].copy_from_slice(user.as_bytes());
    out.extend_from_slice(&id);
    out.extend_from_slice(&record.to_le_bytes());
    if long {
        out.extend_from_slice(&(data.len() as u64).to_le_bytes());
    } else {
        out.extend_from_slice(&(data.len() as u16).to_le_bytes());
    }
    out.extend_from_slice(&[0u8; 32]);
    out.extend_from_slice(data);

    out
}

/// A COPC file of one node (its root) of 2,200 points (`copc_records`) about `CENTER`, its CRS `copc_inverse`'s
/// (no WKT): a LAS 1.4 header, the COPC info and LAZ VLRs, the root's chunk compressed by `laz`, the hierarchy's
/// page in an EVLR
#[must_use]
pub fn copc_file() -> Vec<u8> {
    copc_file_in(CopcCrs::Plane)
}

/// The same points in Lambert-93, the file's WKT saying so (`LASF_Projection`): what the engine reads its CRS from,
/// as an IGN `LiDAR HD` file
#[must_use]
pub fn copc_lambert93_file() -> Vec<u8> {
    copc_file_in(CopcCrs::Lambert93)
}

/// `copc_file`'s points in `crs`, its WKT with them when it has one
///
/// # Panics
///
/// If `laz` cannot compress point format 7
fn copc_file_in(crs: CopcCrs) -> Vec<u8> {
    use laz::las::laszip::LazVlr;
    use laz::record::{LayeredPointRecordCompressor, RecordCompressor};

    let records = copc_records(crs);
    let (_, [ox, oy]) = crs.place(0.0, 0.0);
    let items = laz::LazItemRecordBuilder::default_for_point_format_id(7, 0).expect("format 7");
    let vlr = LazVlr::from_laz_items(items);
    let mut laz_data = Vec::new();

    vlr.write_to(&mut laz_data).expect("the LAZ VLR");

    let mut compressor = LayeredPointRecordCompressor::new(std::io::Cursor::new(Vec::new()));

    compressor.set_fields_from(vlr.items()).expect("format 7's fields");
    compressor
        .compress_many(&records.concat())
        .expect("the root compressed");
    compressor.done().expect("the root compressed");

    let chunk = compressor.into_inner().into_inner();
    let (half, spacing) = (64.0, 2.0);
    let info = |page: (u64, u64)| -> Vec<u8> {
        let mut data = Vec::new();

        for v in [ox, oy, 0.0, half, spacing] {
            data.extend_from_slice(&f64::to_le_bytes(v));
        }
        data.extend_from_slice(&page.0.to_le_bytes());
        data.extend_from_slice(&page.1.to_le_bytes());
        data.resize(160, 0);

        data
    };
    let laz_vlr = las_record("laszip encoded", 22_204, &laz_data, false);
    let wkt_vlr = (crs == CopcCrs::Lambert93).then(|| {
        let mut wkt = LAMBERT_93_WKT.as_bytes().to_vec();

        wkt.push(0);
        las_record("LASF_Projection", 2112, &wkt, false)
    });
    let point_data = 375 + (54 + 160) + laz_vlr.len() + wkt_vlr.as_ref().map_or(0, Vec::len);
    // The point data: the chunk table's offset (8 bytes, unread), then the root's chunk; the hierarchy after
    let chunk_at = point_data + 8;
    let evlr_at = chunk_at + chunk.len();
    let page_at = evlr_at + 60;
    let mut page = Vec::new();

    for v in [0i32, 0, 0, 0] {
        page.extend_from_slice(&v.to_le_bytes());
    }
    page.extend_from_slice(&(chunk_at as u64).to_le_bytes());
    page.extend_from_slice(&(chunk.len() as i32).to_le_bytes());
    page.extend_from_slice(&(records.len() as i32).to_le_bytes());

    let mut header = vec![0u8; 375];
    let put = |header: &mut Vec<u8>, at: usize, bytes: &[u8]| header[at..at + bytes.len()].copy_from_slice(bytes);

    put(&mut header, 0, b"LASF");
    put(&mut header, 24, &[1, 4]);
    put(&mut header, 94, &375u16.to_le_bytes());
    put(&mut header, 96, &(point_data as u32).to_le_bytes());
    put(&mut header, 100, &(2 + u32::from(wkt_vlr.is_some())).to_le_bytes());
    put(&mut header, 104, &[0x80 | 7]);
    put(&mut header, 105, &36u16.to_le_bytes());
    for i in 0..3 {
        put(&mut header, 131 + i * 8, &0.001f64.to_le_bytes());
    }
    for (i, v) in [ox, oy, 0.0].iter().enumerate() {
        put(&mut header, 155 + i * 8, &f64::to_le_bytes(*v));
    }
    for (k, v) in [ox + 30.0, ox - 30.0, oy + 30.0, oy - 30.0, 18.0, 0.0]
        .iter()
        .enumerate()
    {
        put(&mut header, 179 + k * 8, &f64::to_le_bytes(*v));
    }
    put(&mut header, 235, &(evlr_at as u64).to_le_bytes());
    put(&mut header, 243, &1u32.to_le_bytes());
    put(&mut header, 247, &(records.len() as u64).to_le_bytes());

    let mut file = header;

    file.extend(las_record("copc", 1, &info((page_at as u64, page.len() as u64)), false));
    file.extend(laz_vlr);
    if let Some(wkt) = wkt_vlr {
        file.extend(wkt);
    }
    file.extend_from_slice(&[0u8; 8]);
    file.extend(chunk);
    file.extend(las_record("copc", 1000, &page, true));

    file
}

/// The bytes of `copc_file` a range request asks for (`start..end`, past its end cut short): the answer a server
/// gives (206)
#[must_use]
pub fn copc_range(file: &[u8], range: std::ops::Range<u64>) -> Vec<u8> {
    let end = (range.end as usize).min(file.len());

    file[(range.start as usize).min(end)..end].to_vec()
}

/// A LAS 1.4 file of `copc_file`'s points (point format 7, its records as they are: millimetres in its plane), not
/// compressed: an EPT's node, which the decoder reads whole (`laz::decompress_file`, its points LAZ or not)
#[must_use]
pub fn las_file() -> Vec<u8> {
    let records = copc_records(CopcCrs::Plane);
    let mut header = vec![0u8; 375];
    let put = |header: &mut Vec<u8>, at: usize, bytes: &[u8]| header[at..at + bytes.len()].copy_from_slice(bytes);

    put(&mut header, 0, b"LASF");
    put(&mut header, 24, &[1, 4]);
    put(&mut header, 94, &375u16.to_le_bytes());
    put(&mut header, 96, &375u32.to_le_bytes());
    put(&mut header, 104, &[7]);
    put(&mut header, 105, &36u16.to_le_bytes());
    for i in 0..3 {
        put(&mut header, 131 + i * 8, &0.001f64.to_le_bytes());
    }
    for (k, v) in [30.0, -30.0, 30.0, -30.0, 18.0, 0.0].iter().enumerate() {
        put(&mut header, 179 + k * 8, &f64::to_le_bytes(*v));
    }
    put(&mut header, 247, &(records.len() as u64).to_le_bytes());
    header.extend(records.concat());

    header
}

/// `copc_file`'s points as an EPT beside `EPT_URL`: its `ept.json` (the same cube as the COPC file's, 128 metres a
/// side, a spacing of 2), its hierarchy (the root alone) and its root's node (`las_file`); by path, from the folder
#[must_use]
pub fn ept_files() -> Vec<(&'static str, Vec<u8>)> {
    let count = copc_records(CopcCrs::Plane).len();
    let dimension = |name: &str, size: u32, extra: &str| {
        format!(
            r#"{{"name":"{name}","size":{size},"type":"{}"{extra}}}"#,
            if extra.is_empty() { "unsigned" } else { "signed" }
        )
    };
    let schema = [
        dimension("X", 4, r#","scale":0.001,"offset":0"#),
        dimension("Y", 4, r#","scale":0.001,"offset":0"#),
        dimension("Z", 4, r#","scale":0.001,"offset":0"#),
        dimension("Intensity", 2, ""),
        dimension("Classification", 1, ""),
        dimension("Red", 2, ""),
        dimension("Green", 2, ""),
        dimension("Blue", 2, ""),
    ]
    .join(",");
    let ept = format!(
        r#"{{"bounds":[-64,-64,-64,64,64,64],"boundsConforming":[-30,-30,0,30,30,18],"dataType":"laszip","hierarchyType":"json","points":{count},"schema":[{schema}],"span":64,"srs":{{}},"version":"1.1.0"}}"#
    );

    vec![
        ("ept.json", ept.into_bytes()),
        (
            "ept-hierarchy/0-0-0-0.json",
            format!(r#"{{"0-0-0-0":{count}}}"#).into_bytes(),
        ),
        ("ept-data/0-0-0-0.laz", las_file()),
    ]
}

/// `copc_file`'s points as a Potree 2.0 beside `POTREE_URL` (`DEFAULT` encoding): its `metadata.json` (the same cube,
/// a spacing of 2), its `hierarchy.bin` (the root alone, a leaf) and its `octree.bin` (each point's position, intensity,
/// returns, class and color in turn, as the COPC records hold them); by path, from the folder
#[must_use]
pub fn potree_files() -> Vec<(&'static str, Vec<u8>)> {
    let records = copc_records(CopcCrs::Plane);
    // Position (3 × i32, millimetres), intensity (u16), return number, number of returns, class (u8), RGB (3 × u16)
    let octree: Vec<u8> = records
        .iter()
        .flat_map(|r| {
            let mut point = r[0..12].to_vec();

            point.extend_from_slice(&r[12..14]);
            point.extend_from_slice(&[r[14] & 0x0f, r[14] >> 4, r[16]]);
            point.extend_from_slice(&r[30..36]);
            point
        })
        .collect();
    let mut hierarchy = vec![1u8, 0];

    hierarchy.extend_from_slice(&(records.len() as u32).to_le_bytes());
    hierarchy.extend_from_slice(&0u64.to_le_bytes());
    hierarchy.extend_from_slice(&(octree.len() as u64).to_le_bytes());

    let attribute = |name: &str, size: u32| format!(r#"{{"name":"{name}","size":{size}}}"#);
    let attributes = [
        attribute("position", 12),
        attribute("intensity", 2),
        attribute("return number", 1),
        attribute("number of returns", 1),
        attribute("classification", 1),
        attribute("rgb", 6),
    ]
    .join(",");
    let metadata = format!(
        r#"{{"version":"2.0","name":"copc","points":{},"projection":"","hierarchy":{{"firstChunkSize":{},"stepSize":4,"depth":0}},"offset":[0,0,0],"scale":[0.001,0.001,0.001],"spacing":2,"boundingBox":{{"min":[-64,-64,-64],"max":[64,64,64]}},"encoding":"DEFAULT","attributes":[{attributes}]}}"#,
        records.len(),
        hierarchy.len()
    );

    vec![
        ("metadata.json", metadata.into_bytes()),
        ("hierarchy.bin", hierarchy),
        ("octree.bin", octree),
    ]
}

/// `copc_file`'s points as a Potree 1.8 beside `POTREE1_URL`: its `cloud.js` (the same cube, a spacing of 2), its
/// root's hierarchy (`data/r/r.hrc`: the root alone) and its root's file (`data/r/r.bin`: each point's position from
/// the cube's corner, color as 8-bit RGBA, intensity and class); by path, from the folder
#[must_use]
pub fn potree1_files() -> Vec<(&'static str, Vec<u8>)> {
    let records = copc_records(CopcCrs::Plane);
    let node: Vec<u8> = records
        .iter()
        .flat_map(|r| {
            // Millimetres from the cube's corner (-64 m on each axis)
            let mut point: Vec<u8> = [0, 4, 8]
                .iter()
                .flat_map(|&o| (i32::from_le_bytes([r[o], r[o + 1], r[o + 2], r[o + 3]]) + 64_000).to_le_bytes())
                .collect();

            point.extend_from_slice(&[r[31], r[33], r[35], 255]);
            point.extend_from_slice(&r[12..14]);
            point.push(r[16]);
            point
        })
        .collect();
    let mut hrc = vec![0u8];

    hrc.extend_from_slice(&(records.len() as u32).to_le_bytes());

    let cloud = format!(
        r#"{{"version":"1.8","octreeDir":"data","projection":"","points":{},"boundingBox":{{"lx":-64,"ly":-64,"lz":-64,"ux":64,"uy":64,"uz":64}},"tightBoundingBox":{{"lx":-30,"ly":-30,"lz":0,"ux":30,"uy":30,"uz":18}},"pointAttributes":["POSITION_CARTESIAN","COLOR_PACKED","INTENSITY","CLASSIFICATION"],"spacing":2,"scale":0.001,"hierarchyStepSize":5}}"#,
        records.len()
    );

    vec![
        ("cloud.js", cloud.into_bytes()),
        ("data/r/r.hrc", hrc),
        ("data/r/r.bin", node),
    ]
}

/// A custom layer's WGSL (`isard_graphic_engine::renderer::custom`): its vertices placed in metres at its anchor, red, picked as
/// feature 0
pub const CUSTOM_LAYER: &str = "struct Out {
  @builtin(position) clip: vec4<f32>,
}
@vertex
fn vertex(v: Vertex) -> Out {
  return Out(isard_clip(v.position));
}
@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
  return isard_color(vec4<f32>(0.85, 0.15, 0.1, 1.0), 0u);
}";

/// A custom layer reading its inputs: its `tint` uniform times a texel of its `checker`, the nearest to its UV
pub const CUSTOM_INPUTS: &str = "struct Out {
  @builtin(position) clip: vec4<f32>,
  @location(0) uv: vec2<f32>,
}
@vertex
fn vertex(v: Vertex) -> Out {
  return Out(isard_clip(v.position), v.uv);
}
@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
  let texel = textureSample(checker, isard_nearest, in.uv);
  return isard_color(vec4<f32>(texel.rgb * u.tint.rgb, 1.0), 0u);
}";

/// The square of `CUSTOM_INPUTS`: two triangles' corners (metres east, north, up of `CENTER`), and their UVs
pub const CUSTOM_SQUARE: [f32; 18] = [
    -120.0, -120.0, 10.0, 120.0, -120.0, 10.0, 120.0, 120.0, 10.0, -120.0, -120.0, 10.0, 120.0, 120.0, 10.0, -120.0,
    120.0, 10.0,
];
/// The UVs of `CUSTOM_SQUARE`'s corners
pub const CUSTOM_SQUARE_UV: [f32; 12] = [0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0];

/// The tint of `CUSTOM_INPUTS`: a blue
pub const CUSTOM_TINT: [f64; 4] = [0.3, 0.55, 1.0, 1.0];

/// The checker of `CUSTOM_INPUTS`: two by two texels, white and grey, row after row
pub const CUSTOM_CHECKER: [u8; 16] = [255, 255, 255, 255, 96, 96, 96, 255, 96, 96, 96, 255, 255, 255, 255, 255];

/// The material of `CUSTOM_INPUTS`: a position and a UV a vertex, a `tint` uniform (`CUSTOM_TINT`), an rgba8
/// `checker` (`CUSTOM_CHECKER`)
#[must_use]
pub fn custom_inputs_material() -> isard_graphic_engine::renderer::custom::CustomMaterial {
    use isard_graphic_engine::renderer::custom::{CustomAttribute, CustomTexture};

    let attribute = |name: &str, size| CustomAttribute {
        name: name.to_owned(),
        size,
        instanced: false,
    };

    isard_graphic_engine::renderer::custom::CustomMaterial {
        code: CUSTOM_INPUTS.to_owned(),
        uniforms: vec![("tint".to_owned(), "vec4f".to_owned())],
        textures: vec![CustomTexture {
            name: "checker".to_owned(),
            format: isard_rhi::memory::ArrayFormat::Rgba8,
            array: false,
        }],
        attributes: vec![attribute("position", 3), attribute("uv", 2)],
        ..custom_material()
    }
}

/// A ground layer's code: the checker (`CUSTOM_CHECKER`) stretched over the layer's bounds, tinted by its `tint`
/// uniform and as opaque as the tint's alpha (premultiplied), `span` the bounds' side
pub const GROUND_LAYER: &str = "fn ground(offset: vec2f) -> vec4f {
  let cell = textureSampleLevel(checker, isard_nearest, offset / u.span + 0.5, 0.0);
  return vec4f(u.tint.rgb * cell.r, 1.0) * u.tint.a;
}";

/// The side of the ground layer's bounds (Mercator, the world 1 across), centred on the screen's center
pub const GROUND_LAYER_SPAN: f64 = 0.0004;

/// The tint of the ground layer: a blue, the ground showing through
pub const GROUND_LAYER_TINT: [f64; 4] = [0.3, 0.55, 1.0, 0.6];

/// The custom layer's triangle: three corners in metres east, north, up of `CENTER`, 10 m over the flat ground
pub const CUSTOM_TRIANGLE: [f32; 9] = [-130.0, -100.0, 10.0, 130.0, -100.0, 10.0, 0.0, 130.0, 10.0];

/// The custom layer's material: its WGSL, a position a vertex, triangles, opaque, solid
#[must_use]
pub fn custom_material() -> isard_graphic_engine::renderer::custom::CustomMaterial {
    use isard_graphic_engine::renderer::custom::{CustomAttribute, CustomBlend, CustomMaterial, CustomTopology};

    CustomMaterial {
        code: CUSTOM_LAYER.to_owned(),
        uniforms: Vec::new(),
        textures: Vec::new(),
        attributes: vec![CustomAttribute {
            name: "position".to_owned(),
            size: 3,
            instanced: false,
        }],
        topology: CustomTopology::Triangles,
        blend: CustomBlend::Opaque,
        solid: true,
        cull: false,
        pickable: true,
    }
}

/// Longitude and latitude (degrees) of a place `east` and `north` metres of `CENTER`, on the ellipsoid's equatorial
/// sphere (close enough over a few hundred metres)
fn lon_lat_of(east: f64, north: f64) -> (f64, f64) {
    const RADIUS: f64 = 6_378_137.0;

    (
        CENTER.0 + (east / (RADIUS * CENTER.1.to_radians().cos())).to_degrees(),
        CENTER.1 + (north / RADIUS).to_degrees(),
    )
}

/// `projections`' quad west of the blocks, leaning back: its corners from the image's top left, clockwise, each its
/// longitude, latitude (degrees) and metres above the ground
#[must_use]
pub fn projected_quad() -> [[f64; 3]; 4] {
    [
        (-290.0, 100.0, 90.0),
        (-170.0, 100.0, 90.0),
        (-150.0, 0.0, 0.0),
        (-310.0, 0.0, 0.0),
    ]
    .map(|(east, north, up)| {
        let (lon, lat) = lon_lat_of(east, north);

        [lon, lat, up]
    })
}

/// `viewshed`'s observers over `blocks_alone`'s blocks, as `setViewshed` takes them (JSON): one above the blocks
/// looking all around, the space it reaches drawn as a haze; one south-west of them looking north-east within a cone,
/// its edges drawn
#[must_use]
pub fn viewshed_observers() -> String {
    let (lon, lat) = lon_lat_of(20.0, 10.0);
    let (cone_lon, cone_lat) = lon_lat_of(-220.0, -160.0);

    format!(
        r##"[
            {{ "position": [{lon}, {lat}], "height": 150, "range": 350, "coneColor": "#ffffff", "volume": true }},
            {{ "position": [{cone_lon}, {cone_lat}], "height": 45, "range": 450, "direction": 55, "tilt": -8, "fov": 70 }}
        ]"##
    )
}

/// `projections`' camera an image is thrown from: south of the blocks, above them, looking north down onto them
#[must_use]
pub fn projector_camera() -> isard_layers::imagery::projector::ProjectorCamera {
    let (lon, lat) = lon_lat_of(-40.0, -260.0);

    isard_layers::imagery::projector::ProjectorCamera {
        position: [lon, lat],
        height: Some(220.0),
        range: Some(700.0),
        direction: Some(-10.0),
        tilt: Some(-40.0),
        fov: Some(40.0),
        ..isard_layers::imagery::projector::ProjectorCamera::default()
    }
}

/// `projections`' 360° panorama in the street between the blocks' two eastern columns: its longitude, latitude
/// (degrees), height (metres above the ellipsoid), and its camera facing east
#[must_use]
pub fn panorama_place() -> ((f64, f64, f64), isard_layers::imagery::read::CameraCalibration) {
    let (lon, lat) = lon_lat_of(90.0, -30.0);

    (
        (lon, lat, 3.0),
        isard_layers::imagery::read::CameraCalibration::photo(90.0),
    )
}

/// The panorama's frame turned to east, north, up as it is (row-major)
pub const PANORAMA_ROTATION: [f64; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

/// The panorama's backdrop sphere (metres)
pub const PANORAMA_RADIUS: f64 = 500.0;

/// An image of `projections` of `width` × `height` pixels, opaque: bands of `colors` across, darker squares of 8
/// pixels, a white border of 2, so that its corners, its way up and its sampling show
#[must_use]
pub fn projected_picture(width: u32, height: u32, colors: [[u8; 3]; 3]) -> Vec<u8> {
    (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            let border = x < 2 || y < 2 || x + 2 >= width || y + 2 >= height;
            let [r, g, b] = colors[(x * 3 / width) as usize];
            let dark = if (x / 8 + y / 8) % 2 == 0 { 1.0 } else { 0.7 };
            let shade = |c: u8| (f64::from(c) * dark) as u8;

            if border {
                [255; 4]
            } else {
                [shade(r), shade(g), shade(b), 255]
            }
        })
        .collect()
}

/// The pictures of `projections`: the quad's, the projector's and the panorama's (width, height, pixels)
#[must_use]
pub fn projections_pictures() -> [(u32, u32, Vec<u8>); 3] {
    let picture = |(width, height), colors| (width, height, projected_picture(width, height, colors));

    [
        picture((96, 64), [[220, 60, 40], [240, 200, 40], [60, 160, 70]]),
        picture((128, 72), [[40, 90, 220], [230, 230, 230], [200, 40, 160]]),
        picture((256, 128), [[250, 140, 20], [20, 180, 200], [120, 60, 200]]),
    ]
}
