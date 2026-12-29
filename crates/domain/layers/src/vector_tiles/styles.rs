//! The styles of a tile's features, as `vectorTiles().vectors()` draws them: style layer after style layer, the
//! features of its source layer its filter keeps at the zooms the tile is drawn over, each styled
//! (`maplibre_style::paint`) at the tile's zooms, a fill's outline after it, a background once. A tile past the source's
//! deepest level is styled from its tile there (overzoom), at its own zooms. The geometry of the features listed is
//! cut apart, in the same order (`StyledFeature`).

use super::source::Deeper;
use crate::city::landmark_buildings;
use crate::maplibre_style::expression::{Context, Name, NoProperties, Properties};
use crate::maplibre_style::paint::Part;
use crate::maplibre_style::value::Value;
use crate::maplibre_style::{Drawn, Style, StyleLayer};
use crate::mvt::{self, GeometryType, TileLayer};
use glam::DVec2;
use isard_data::style::{FeatureStyle, Primitive, TileStyles};
use isard_geodesy::crs::{Crs, WEB_MERCATOR_RADIUS, longitude_near};
use std::f64::consts::PI;

/// The last zoom a tile of the deepest level is drawn at (stretched past it)
const LAST_ZOOM: f64 = 24.0;
/// OpenMapTiles' classes of points of interest whose building is a landmark
const LANDMARKS: [&str; 7] = [
    "theatre",
    "museum",
    "place_of_worship",
    "castle",
    "monument",
    "attraction",
    "town_hall",
];
/// The source layer of the points of interest (OpenMapTiles' schema)
const POINTS_OF_INTEREST: &str = "poi";

/// Where a tile is and how it is cut
#[derive(Clone, Copy, Debug)]
pub struct TileAt<'a> {
    /// Its level
    pub z: u8,
    /// Its column, from the west
    pub x: u32,
    /// Its row, from the north
    pub y: u32,
    /// The source's deepest level: a tile past it is cut from its tile there
    pub source_max_zoom: u8,
    /// The deepest level the tiles are cut at; past it, the tiles of that level are stretched
    pub deepest: u8,
    /// Where 3D buildings stand in place of the style's raised ones: boxes of west, south, east, north (degrees)
    pub covered: &'a [[f64; 4]],
}

/// What a styled feature is: a feature of a layer of the tile (by their indices), or a style layer's background
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// A feature of the tile
    Feature {
        /// Its layer's index among the tile's layers read
        layer: u32,
        /// Its index in that layer
        feature: u32,
    },
    /// The style layer's background: the whole tile
    Background,
}

/// A styled feature: its style layer (the sublayer it is drawn in), what it is, what it is drawn as and which part
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StyledFeature {
    /// Its style layer's index
    pub sublayer: u16,
    /// What it is
    pub source: Source,
    /// What its style layer draws
    pub drawn: Drawn,
    /// Its body, or a fill's outline (a line of its sublayer)
    pub part: Part,
}

/// A tile's features styled, in the order they are drawn
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StyledTile {
    /// The features' styles
    pub styles: TileStyles,
    /// What each is, in the same order
    pub features: Vec<StyledFeature>,
}

impl StyledTile {
    /// Per styled feature, its layer's index among the tile's layers read and its index in that layer, two numbers a
    /// feature (a background's layer `u32::MAX`): the column the picking reads a feature by (`pick::TileFeatures`)
    #[must_use]
    pub fn sources(&self) -> Vec<u32> {
        self.features
            .iter()
            .flat_map(|f| match f.source {
                Source::Feature { layer, feature } => [layer, feature],
                Source::Background => [u32::MAX, 0],
            })
            .collect()
    }
}

/// The source layers a style's drawn layers read, and the points of interest (for the landmarks): the only ones of a
/// tile to read
pub fn source_layers(style: &Style) -> impl Fn(&str) -> bool + '_ {
    move |name: &str| {
        name == POINTS_OF_INTEREST || style.layers.iter().any(|l| l.drawn.is_some() && l.source_layer == name)
    }
}

/// Whether styling a tile reads its features' geometry (`mvt::decode`, else `mvt::decode_without_geometry`): past the
/// source's deepest level (a feature in the tile cut from its source tile or not), and for the buildings (where 3D
/// buildings stand, the landmarks)
#[must_use]
pub fn reads_geometry(style: &Style, at: &TileAt) -> bool {
    at.z > at.source_max_zoom || style.layers.iter().any(|l| l.drawn == Some(Drawn::Extrusion))
}

/// The zooms a tile of level `z` is styled at, whole levels as a style's own stops are:
///
/// | tile                                                | zooms                      |
/// |-----------------------------------------------------|----------------------------|
/// | above the deepest level                             | z - 1, z, z + 1, z + 2     |
/// | of the deepest level, its style changing no further | z - 1, z, z + 1, z + 2     |
/// | of the deepest level, its style still changing      | z - 1, z, z + 2, z + 4     |
///
/// The map draws a tile from half a level under its own to half a level past it, and the ground's pages draw it at
/// their own tiles' zooms (`isard_graphic_engine::renderer::draping::tile_zoom`), up to a level off its own: hence one
/// level on each side. Past its last zoom a value is held, a color past the third (`Paint::feature_style` takes two
/// colors, at the second and the third).
///
/// The deepest level's tiles are the ones stretched, as far as the camera goes: when a color changes past the next
/// level (`last_color`) or another value past two (`last_other`; `Style::last_stops` gives both), they are styled up to
/// four levels past theirs (zoom 22 for level 18, where the camera stops by default). A size read between two of these
/// zooms, where the style has a stop, is then off by up to 10 % (a road 8.8 pixels wide for 8.3 at zoom 16)
fn style_zooms(z: f64, deepest: f64, [last_color, last_other]: [f64; 2]) -> [f64; 4] {
    if z >= deepest && (last_color > z + 1.0 || last_other > z + 2.0) {
        [z - 1.0, z, z + 2.0, z + 4.0]
    } else {
        [z - 1.0, z, z + 1.0, z + 2.0]
    }
}

/// A feature's properties as its layer holds them, found by the numbers of the style's names
struct FeatureProperties<'a> {
    layer: &'a TileLayer,
    tags: &'a [[u32; 2]],
    /// Per name of the style, its key's index in the layer
    keys: &'a [Option<u32>],
}

impl Properties for FeatureProperties<'_> {
    fn get(&self, name: &Name) -> Option<Value<'_>> {
        let key = (*self.keys.get(name.id as usize)?)?;
        let &[_, value] = self.tags.iter().rfind(|[k, _]| *k == key)?;

        self.layer.value(value as usize).map(Value::from)
    }

    fn get_text(&self, name: &str) -> Option<Value<'_>> {
        let &[_, value] = self
            .tags
            .iter()
            .rfind(|&&[k, _]| self.layer.key(k as usize) == Some(name))?;

        self.layer.value(value as usize).map(Value::from)
    }
}

/// The zooms a feature shows over by its layer's filter, as MapLibre evaluates a filter (at the whole zoom under the
/// camera's): its filter at each whole zoom of the range a tile of level `z` is drawn over (`z - 1` to `last`), from the
/// first where it holds to past the last (open at the ends of the range, 0 to 0 for a filter that does not read the
/// zoom); None if it holds at none
fn filter_zooms<'a>(layer: &'a StyleLayer, feature: &Context<'a>, z: f64, last: f64) -> Option<[f32; 2]> {
    if !layer.filter.reads_zoom() {
        return layer.filter.holds(feature).then_some([0.0, 0.0]);
    }

    let (mut from, mut to) = (None, 0.0);
    let mut k = z - 1.0;

    while k <= last {
        if layer.filter.holds(&Context { zoom: k, ..*feature }) {
            from.get_or_insert(k);
            to = k + 1.0;
        } else if from.is_some() {
            break;
        }
        k += 1.0;
    }

    let from = from?;

    Some([
        if from <= z - 1.0 { 0.0 } else { from as f32 },
        if to > last { 99.0 } else { to as f32 },
    ])
}

/// The landmarks' points of a tile: its points of interest of `LANDMARKS` (tile units)
fn landmark_points(layers: &[TileLayer]) -> Vec<[f64; 2]> {
    layers
        .iter()
        .filter(|l| l.name == POINTS_OF_INTEREST)
        .flat_map(TileLayer::features)
        .filter(|f| f.geometry_type() == GeometryType::Point)
        .filter(|f| matches!(f.property("class"), Some(mvt::Value::String(c)) if LANDMARKS.contains(&c)))
        .flat_map(|f| f.geometry().flatten().map(|p| p.map(f64::from)))
        .collect()
}

/// Per feature of a layer, whether it is a landmark's building (`city::landmark_buildings` of its polygons)
fn landmarks_in(layer: &TileLayer, points: &[[f64; 2]]) -> Vec<bool> {
    let polygons: Vec<mvt::TileFeature> = layer
        .features()
        .filter(|f| f.geometry_type() == GeometryType::Polygon)
        .collect();
    let rings: Vec<Vec<&[[i32; 2]]>> = polygons.iter().map(|f| f.geometry().collect()).collect();
    let mut out = vec![false; layer.len()];

    for (f, landmark) in polygons.iter().zip(landmark_buildings(&rings, points)) {
        out[f.index()] = landmark;
    }

    out
}

/// Whether a raised building stands where 3D buildings take its place: its first point in a box of `covered`
fn replaced(feature: mvt::TileFeature, extent: f64, (vz, vx, vy): (u8, u32, u32), covered: &[[f64; 4]]) -> bool {
    if covered.is_empty() {
        return false;
    }

    let [px, py] = feature
        .geometry()
        .next()
        .and_then(|p| p.first())
        .copied()
        .unwrap_or_default();
    let n = f64::from(1u32 << vz);
    // The point in Web Mercator metres, from its place in the world's square [0, 1]
    let world = 2.0 * PI * WEB_MERCATOR_RADIUS;
    let (u, v) = (
        (f64::from(vx) + f64::from(px) / extent) / n,
        (f64::from(vy) + f64::from(py) / extent) / n,
    );
    let lon_lat = Crs::WebMercator.inverse(DVec2::new((u - 0.5) * world, (0.5 - v) * world));

    covered.iter().any(|&[w, s, e, north]| {
        // A box across the antimeridian goes on past ±180°
        let lon = longitude_near(lon_lat.x, f64::midpoint(w, e));

        lon >= w && lon_lat.y >= s && lon <= e && lon_lat.y <= north
    })
}

/// Whether a feature of this type is drawn by a layer drawing `drawn`: lines from lines and polygons' rings, circles
/// from points, fills and buildings from polygons
fn draws(drawn: Drawn, t: GeometryType) -> bool {
    match drawn {
        Drawn::Line => t != GeometryType::Point,
        Drawn::Circle => t == GeometryType::Point,
        Drawn::Fill | Drawn::Extrusion => t == GeometryType::Polygon,
        Drawn::Background => false,
    }
}

/// What a tile is styled under: where it is in its source tile, the zooms it is drawn over, and what its layers hold
struct Walk<'a> {
    layers: &'a [TileLayer],
    at: TileAt<'a>,
    /// The source tile, and where the tile is among those it holds (overzoom; its extent each layer's)
    source: (u8, u32, u32),
    deeper: Deeper,
    zoom: f64,
    zooms: [f64; 4],
    /// The last whole zoom the tile is drawn at
    last: f64,
    /// Per layer of the tile, the keys of the style's names
    keys: Vec<Vec<Option<u32>>>,
    /// The landmarks' points of interest
    points: Vec<[f64; 2]>,
}

impl Walk<'_> {
    /// The features of style layer `sublayer`, drawing `drawn`, styled after those of the layers before
    fn layer(
        &self,
        sublayer: u16,
        layer: &StyleLayer,
        drawn: Drawn,
        landmarks: &mut [Option<Vec<bool>>],
        out: &mut StyledTile,
    ) {
        let paint = &layer.paint;

        if drawn == Drawn::Background {
            let ctx = Context {
                zoom: self.zoom,
                geometry_type: GeometryType::Unknown,
                id: None,
                properties: &NoProperties,
            };
            let style = paint.feature_style(Part::Body, &ctx, self.zooms, [0.0, 0.0], &mut out.styles.patterns);

            out.styles.features.push(style);
            out.features.push(StyledFeature {
                sublayer,
                source: Source::Background,
                drawn,
                part: Part::Body,
            });

            return;
        }

        let Some(l) = self.layers.iter().position(|t| t.name == layer.source_layer) else {
            return;
        };
        let data = &self.layers[l];
        let extent = f64::from(data.extent);
        let deeper = Deeper { extent, ..self.deeper };
        // The style of every feature, when it reads none of them (its zoom range apart)
        let fixed = !paint.reads_feature();
        let mut same: [Option<FeatureStyle>; 2] = [None, None];

        for feature in data.features() {
            let geometry_type = feature.geometry_type();

            if !draws(drawn, geometry_type)
                || (drawn == Drawn::Extrusion && replaced(feature, extent, self.source, self.at.covered))
            {
                continue;
            }

            let properties = FeatureProperties {
                layer: data,
                tags: feature.tags(),
                keys: &self.keys[l],
            };
            let ctx = Context {
                zoom: self.zoom,
                geometry_type,
                id: feature.id().map(|id| id as f64),
                properties: &properties,
            };
            let Some(zoom_range) = filter_zooms(layer, &ctx, self.zoom, self.last) else {
                continue;
            };

            if deeper.levels > 0 && !deeper.holds(feature.geometry().flatten()) {
                continue;
            }

            let landmark = drawn == Drawn::Extrusion
                && !self.points.is_empty()
                && landmarks[l].get_or_insert_with(|| landmarks_in(data, &self.points))[feature.index()];

            for (k, part) in [Part::Body, Part::Outline].into_iter().enumerate() {
                if part == Part::Outline && !paint.outlined {
                    break;
                }

                let mut styled = if let Some(style) = &same[k] {
                    FeatureStyle { zoom_range, ..*style }
                } else {
                    let style = paint.feature_style(part, &ctx, self.zooms, zoom_range, &mut out.styles.patterns);

                    if fixed {
                        same[k] = Some(style);
                    }

                    style
                };

                if let Primitive::Extrusion(e) = &mut styled.primitive {
                    e.landmark = landmark;
                }
                out.styles.features.push(styled);
                out.features.push(StyledFeature {
                    sublayer,
                    source: Source::Feature {
                        layer: l as u32,
                        feature: feature.index() as u32,
                    },
                    drawn,
                    part,
                });
            }
        }
    }
}

/// Per layer of a tile, the index of each of the style's names among its keys
fn keys_of(layers: &[TileLayer], names: &[String]) -> Vec<Vec<Option<u32>>> {
    layers
        .iter()
        .map(|l| {
            let mut index: Vec<(&str, u32)> = l.keys().enumerate().map(|(i, k)| (k, i as u32)).collect();

            index.sort_unstable();
            names
                .iter()
                .map(|n| index.binary_search_by(|(k, _)| (*k).cmp(n)).ok().map(|at| index[at].1))
                .collect()
        })
        .collect()
}

/// The styles of a tile's features in `style`'s drawn layers (read from its tile of the source's deepest level past
/// it: `layers`, as `source_layers` reads them), in the order they are drawn
#[must_use]
pub fn style_tile(style: &Style, layers: &[TileLayer], at: TileAt) -> StyledTile {
    let d = u32::from(at.z.saturating_sub(at.source_max_zoom));
    let source = (at.z - d as u8, at.x >> d, at.y >> d);
    let deepest = at.deepest.max(at.source_max_zoom);
    let zoom = f64::from(at.z);
    let walk = Walk {
        layers,
        at,
        source,
        deeper: Deeper {
            levels: d,
            offset: (at.x - (source.1 << d), at.y - (source.2 << d)),
            extent: 0.0,
        },
        zoom,
        zooms: style_zooms(zoom, f64::from(deepest), style.last_stops),
        last: if at.z >= deepest { LAST_ZOOM } else { zoom },
        keys: keys_of(layers, &style.names),
        points: landmark_points(layers),
    };
    // Per layer of the tile, its landmarks once a building layer needs them
    let mut landmarks: Vec<Option<Vec<bool>>> = vec![None; layers.len()];
    let mut out = StyledTile {
        styles: TileStyles {
            zooms: walk.zooms.map(|z| z as f32),
            ..TileStyles::default()
        },
        features: Vec::new(),
    };

    for (s, layer) in style.layers.iter().enumerate() {
        if let Some(drawn) = layer.drawn {
            walk.layer(s as u16, layer, drawn, &mut landmarks, &mut out);
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_data::style::{Circle, Extrusion, Fill, Line};

    // ── A small MVT writer: a layer of features, each its type, its properties and its point lists ──

    fn varint(mut v: u64) -> Vec<u8> {
        let mut out = Vec::new();

        loop {
            let byte = (v & 0x7f) as u8;

            v >>= 7;
            if v == 0 {
                out.push(byte);

                return out;
            }
            out.push(byte | 0x80);
        }
    }

    fn field(number: u32, bytes: &[u8]) -> Vec<u8> {
        let mut out = varint(u64::from(number) << 3 | 2);

        out.extend(varint(bytes.len() as u64));
        out.extend(bytes);

        out
    }

    fn number_field(number: u32, value: u64) -> Vec<u8> {
        let mut out = varint(u64::from(number) << 3);

        out.extend(varint(value));

        out
    }

    fn zigzag(n: i32) -> u64 {
        u64::from(((n << 1) ^ (n >> 31)) as u32)
    }

    /// A property's value: a string, or a number
    enum Prop<'a> {
        Text(&'a str),
        Number(f64),
    }

    /// A feature: its type (1 point, 2 line, 3 polygon), its properties, its point lists (a polygon's rings closed by
    /// `ClosePath`)
    struct Feature<'a> {
        kind: u64,
        properties: Vec<(&'a str, Prop<'a>)>,
        lists: Vec<Vec<[i32; 2]>>,
    }

    fn polygon<'a>(properties: Vec<(&'a str, Prop<'a>)>, ring: [[i32; 2]; 4]) -> Feature<'a> {
        Feature {
            kind: 3,
            properties,
            lists: vec![ring.to_vec()],
        }
    }

    fn square(x0: i32, y0: i32, x1: i32, y1: i32) -> [[i32; 2]; 4] {
        [[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
    }

    /// A layer of `features`, 4096 tile units across
    fn layer(name: &str, features: &[Feature]) -> Vec<u8> {
        let mut keys: Vec<&str> = Vec::new();
        let mut values: Vec<Vec<u8>> = Vec::new();
        let mut body = field(1, name.as_bytes());

        for f in features {
            let mut tags = Vec::new();

            for (key, value) in &f.properties {
                let k = keys.iter().position(|k| k == key).unwrap_or_else(|| {
                    keys.push(key);
                    keys.len() - 1
                });
                let encoded = match value {
                    Prop::Text(s) => field(1, s.as_bytes()),
                    Prop::Number(n) => [varint(3 << 3 | 1), n.to_le_bytes().to_vec()].concat(),
                };

                values.push(encoded);
                tags.extend(varint(k as u64));
                tags.extend(varint((values.len() - 1) as u64));
            }

            let mut geometry = Vec::new();
            let mut cursor = [0, 0];

            for list in &f.lists {
                for (i, &[x, y]) in list.iter().enumerate() {
                    if i == 0 {
                        geometry.extend(varint(1 | 1 << 3));
                    } else if i == 1 {
                        geometry.extend(varint(2 | ((list.len() - 1) as u64) << 3));
                    }
                    geometry.extend(varint(zigzag(x - cursor[0])));
                    geometry.extend(varint(zigzag(y - cursor[1])));
                    cursor = [x, y];
                }
                if f.kind == 3 {
                    geometry.extend(varint(7 | 1 << 3));
                }
            }

            let feature = [field(2, &tags), number_field(3, f.kind), field(4, &geometry)].concat();

            body.extend(field(2, &feature));
        }
        for key in keys {
            body.extend(field(3, key.as_bytes()));
        }
        for value in values {
            body.extend(field(4, &value));
        }
        body.extend(number_field(5, 4096));

        field(3, &body)
    }

    /// The styles of tile `z`/`x`/`y` (read from `bytes`, its source's deepest level 14) under the style `layers`
    fn styled(layers: &str, bytes: &[u8], (z, x, y): (u8, u32, u32), deepest: u8, covered: &[[f64; 4]]) -> StyledTile {
        let style = Style::parse(layers).expect("a style");
        let tile = mvt::decode(bytes, source_layers(&style)).expect("a tile");
        let at = TileAt {
            z,
            x,
            y,
            source_max_zoom: 14,
            deepest,
            covered,
        };

        style_tile(&style, &tile, at)
    }

    fn primitives(tile: &StyledTile) -> Vec<Primitive> {
        tile.styles.features.iter().map(|f| f.primitive).collect()
    }

    #[test]
    fn a_tile_s_features_styled_layer_after_layer_a_background_once() {
        let road = Feature {
            kind: 2,
            properties: vec![("name", Prop::Text("A1"))],
            lists: vec![vec![[0, 1024], [8192, 1024]]],
        };
        let bytes = [
            layer(
                "bati_surf",
                &[polygon(
                    vec![("hauteur", Prop::Number(12.0))],
                    square(-1024, 0, 2048, 2048),
                )],
            ),
            layer("route", &[road]),
        ]
        .concat();
        let styled = styled(
            r##"[
                { "id": "bg", "type": "background", "paint": { "background-color": "#ff0000", "background-opacity": 0.5 } },
                { "id": "bati", "type": "fill", "source-layer": "bati_surf",
                  "paint": { "fill-color": "#00ff00", "fill-opacity": ["/", ["get", "hauteur"], 24] } },
                { "id": "labels", "type": "symbol", "source-layer": "route" },
                { "id": "roads", "type": "line", "source-layer": "route", "paint": {
                    "line-width": ["interpolate", ["linear"], ["zoom"], 0, 2, 10, 12], "line-gap-width": 1,
                    "line-offset": ["interpolate", ["linear"], ["zoom"], 0, 0, 10, -10], "line-blur": 3 } }
            ]"##,
            &bytes,
            (1, 1, 0),
            14,
            &[],
        );

        assert_eq!(
            styled
                .features
                .iter()
                .map(|f| (f.sublayer, f.source))
                .collect::<Vec<_>>(),
            [
                (0, Source::Background),
                (1, Source::Feature { layer: 0, feature: 0 }),
                (3, Source::Feature { layer: 1, feature: 0 })
            ]
        );
        // The picking's column: a background's layer past the layers
        assert_eq!(styled.sources(), [u32::MAX, 0, 0, 0, 1, 0]);
        // A tile of level 1 is styled from zoom 0 to 3
        assert_eq!(styled.styles.zooms, [0.0, 1.0, 2.0, 3.0]);

        let [Primitive::Fill(bg), Primitive::Fill(bati), Primitive::Line(road)] = primitives(&styled)[..] else {
            panic!("a background, a fill and a line");
        };

        // An opacity of the zoom only left to the sublayer (the page's), one of the features folded into their color
        assert_eq!(bg.color, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(bati.color, [0.0, 1.0, 0.0, 0.5]);
        // The road's width over the tile's zooms, its gap folded in as a casing (gap and two widths), its offset, its
        // blur
        assert!((road.width[3] - (1.0 + 2.0 * 5.0)).abs() < 1e-5);
        assert!((road.offset[3] + 3.0).abs() < 1e-5);
        assert_eq!(road.blur, 3.0);
    }

    #[test]
    fn arithmetic_on_a_property_a_feature_does_not_have_paints_it_with_the_default() {
        let bytes = layer("bati_surf", &[polygon(vec![], square(0, 0, 2048, 2048))]);
        let styled = styled(
            r##"[
                { "id": "bati", "type": "fill", "source-layer": "bati_surf",
                  "paint": { "fill-color": "#00ff00", "fill-opacity": ["/", ["get", "hauteur"], 24] } },
                { "id": "outline", "type": "line", "source-layer": "bati_surf",
                  "paint": { "line-width": ["+", ["get", "hauteur"], 7] } },
                { "id": "low", "type": "fill", "source-layer": "bati_surf",
                  "filter": ["any", ["<", ["*", ["get", "hauteur"], 2], 24], ["==", ["geometry-type"], "Polygon"]] }
            ]"##,
            &bytes,
            (1, 1, 0),
            14,
            &[],
        );

        // The third layer's filter is in error: it draws nothing
        let [Primitive::Fill(bati), Primitive::Line(outline)] = primitives(&styled)[..] else {
            panic!("a fill and a line");
        };

        assert_eq!(bati.color, [0.0, 1.0, 0.0, 1.0]);
        assert_eq!(outline.width, [1.0; 4]);
    }

    #[test]
    fn past_the_source_s_deepest_level_the_tiles_are_styled_at_their_own_zooms() {
        let bytes = layer("landuse", &[polygon(Vec::new(), square(0, 0, 2048, 2048))]);
        let near_layers =
            r#"[{ "id": "near", "type": "fill", "source-layer": "landuse", "filter": [">=", ["zoom"], 15] }]"#;
        let tile = |at, deepest| styled(near_layers, &bytes, at, deepest, &[]);
        let (source, child, away) = (
            tile((14, 8300, 5010), 14),
            tile((15, 16600, 10020), 18),
            tile((15, 16601, 10021), 18),
        );
        let range = |t: &StyledTile| t.styles.features.iter().map(|f| f.zoom_range).collect::<Vec<_>>();

        // The source's own tile, its deepest (stretched past it): shown from zoom 15, as MapLibre's whole zooms
        assert_eq!(range(&source), [[15.0, 99.0]]);
        assert_eq!(range(&child), [[15.0, 99.0]]);
        // The child it does not reach: none
        assert_eq!(away.features, []);
        // Styled over the zooms of its level, of the deepest one (18, stretched) too: nothing in the style changes past
        // 20
        assert_eq!(child.styles.zooms, [14.0, 15.0, 16.0, 17.0]);
        assert_eq!(tile((18, 132_800, 80_160), 18).styles.zooms, [17.0, 18.0, 19.0, 20.0]);

        // A style still changing at zoom 22: up to there on the deepest level, and only there
        let growing = r#"[{ "id": "near", "type": "line", "source-layer": "landuse",
            "paint": { "line-width": ["interpolate", ["linear"], ["zoom"], 15, 1, 22, 8] } }]"#;
        let zooms = |at| styled(growing, &bytes, at, 18, &[]).styles.zooms;

        assert_eq!(zooms((18, 132_800, 80_160)), [17.0, 18.0, 20.0, 22.0]);
        assert_eq!(zooms((17, 66_400, 40_080)), [16.0, 17.0, 18.0, 19.0]);

        // A color changing up to zoom 20, its second one then at 20; a width that far is at the last of four zooms
        let until_20 = |property: &str, from: &str, to: &str| {
            let layers = format!(
                r#"[{{ "id": "near", "type": "line", "source-layer": "landuse",
                "paint": {{ "{property}": ["interpolate", ["linear"], ["zoom"], 18, {from}, 20, {to}] }} }}]"#
            );

            styled(&layers, &bytes, (18, 132_800, 80_160), 18, &[]).styles.zooms
        };

        assert_eq!(
            until_20("line-color", r#""red""#, r#""blue""#),
            [17.0, 18.0, 20.0, 22.0]
        );
        assert_eq!(until_20("line-width", "1", "8"), [17.0, 18.0, 19.0, 20.0]);
    }

    #[test]
    fn a_filter_is_evaluated_at_each_whole_zoom_a_tile_is_drawn_over() {
        let bytes = layer(
            "l",
            &[polygon(vec![("rank", Prop::Number(2.0))], square(0, 0, 100, 100))],
        );
        let range = |filter: &str, (z, deepest): (u8, u8)| {
            let layers = format!(r#"[{{ "id": "l", "type": "fill", "source-layer": "l", "filter": {filter} }}]"#);
            let n = 1u32 << (z - 14).min(z);

            styled(&layers, &bytes, (z, 8192 * n.max(1), 5000 * n.max(1)), deepest, &[])
                .styles
                .features
                .first()
                .map(|f| f.zoom_range)
        };

        // Not reading the zoom: at every zoom or none
        assert_eq!(range(r#"["==", ["get", "rank"], 2]"#, (14, 14)), Some([0.0, 0.0]));
        assert_eq!(range(r#"["==", ["get", "rank"], 3]"#, (14, 14)), None);
        // A tile of level 14, its source's deepest stretched past it: the filter from zoom 13 to 24
        assert_eq!(range(r#"[">=", ["zoom"], 14]"#, (14, 14)), Some([14.0, 99.0]));
        assert_eq!(range(r#"["<", ["zoom"], 14]"#, (14, 14)), Some([0.0, 14.0]));
        assert_eq!(range(r#"["<=", ["zoom"], 17]"#, (16, 16)), Some([0.0, 18.0]));
        assert_eq!(
            range(r#"["all", [">=", ["zoom"], 13], ["==", ["get", "rank"], 2]]"#, (14, 14)),
            Some([0.0, 99.0])
        );
    }

    #[test]
    fn a_circle_s_colors_radius_stroke_and_blur() {
        let bytes = layer(
            "poi",
            &[Feature {
                kind: 1,
                properties: Vec::new(),
                lists: vec![vec![[1024, 2048]]],
            }],
        );
        let styled = styled(
            r##"[{ "id": "dots", "type": "circle", "source-layer": "poi", "paint": {
                "circle-color": "#ff0000", "circle-opacity": ["case", ["has", "missing"], 1, 0.5],
                "circle-radius": ["interpolate", ["linear"], ["zoom"], 14, 4, 15, 8],
                "circle-stroke-width": 2, "circle-stroke-color": "#0000ff",
                "circle-blur": ["case", ["has", "missing"], 1, ["interpolate", ["linear"], ["zoom"], 14, 0, 15, 0.4]] } }]"##,
            &bytes,
            (14, 8301, 5011),
            14,
            &[],
        );

        assert_eq!(
            primitives(&styled),
            [Primitive::Circle(Circle {
                color: [1.0, 0.0, 0.0, 0.5],
                stroke_color: [0.0, 0.0, 1.0, 1.0],
                radius: [4.0, 4.0, 8.0, 8.0],
                stroke_width: [2.0; 4],
                // Halfway between the two zooms its colors are taken at (14 and 15)
                blur: 0.0,
            })]
        );
        // The source's deepest level, stretched past it: nothing in the style changes past zoom 16
        assert_eq!(styled.styles.zooms, [13.0, 14.0, 15.0, 16.0]);
    }

    #[test]
    fn a_road_of_the_deepest_level_is_as_wide_as_its_style_says_at_zoom_20() {
        // The minor roads of OpenFreeMap's Positron: 20 px from zoom 20 on
        let style = r#"[{ "id": "minor", "type": "line", "source-layer": "roads", "paint": {
            "line-width": ["interpolate", ["exponential", 1.55], ["zoom"], 13, 1.8, 20, 20] } }]"#;
        let road = Feature {
            kind: 2,
            properties: Vec::new(),
            lists: vec![vec![[0, 0], [4096, 4096]]],
        };
        let styled = styled(style, &layer("roads", &[road]), (18, 132_800, 80_160), 18, &[]);
        let [Primitive::Line(line)] = primitives(&styled)[..] else {
            panic!("a line");
        };
        let at = |zoom: f32| {
            let (zooms, widths) = (styled.styles.zooms, line.width);
            let i = (0..2).find(|&i| zoom <= zooms[i + 1]).unwrap_or(2);
            let along = (zoom - zooms[i]) / (zooms[i + 1] - zooms[i]);

            widths[i] + (widths[i + 1] - widths[i]) * along.clamp(0.0, 1.0)
        };

        assert_eq!([at(20.0), at(21.0), at(22.0)], [20.0; 3]);
        // The style's own width at zoom 19 too: nothing in it changes past zoom 20
        assert!((at(19.0) - 13.2).abs() < 0.1, "{}", at(19.0));
    }

    #[test]
    fn patterns_are_listed_once_with_the_tile_and_pointed_at_by_index() {
        let bytes = layer("landuse", &[polygon(Vec::new(), square(0, 0, 2048, 2048))]);
        let styled = styled(
            r##"[
                { "id": "plain", "type": "fill", "source-layer": "landuse", "paint": { "fill-color": "#0f0" } },
                { "id": "dotted", "type": "fill", "source-layer": "landuse", "paint": { "fill-pattern": "dots" } },
                { "id": "walls", "type": "fill-extrusion", "source-layer": "landuse",
                  "paint": { "fill-extrusion-height": 10, "fill-extrusion-pattern": "bricks" } }
            ]"##,
            &bytes,
            (14, 8302, 5012),
            14,
            &[],
        );
        let patterns: Vec<Option<u32>> = primitives(&styled)
            .into_iter()
            .map(|p| match p {
                Primitive::Fill(Fill { pattern, .. }) | Primitive::Extrusion(Extrusion { pattern, .. }) => pattern,
                _ => None,
            })
            .collect();

        assert_eq!(styled.styles.patterns, ["dots", "bricks"]);
        assert_eq!(patterns, [None, Some(0), Some(1)]);
    }

    #[test]
    fn a_fill_s_outline_is_a_line_of_one_pixel_after_it() {
        let bytes = layer("landuse", &[polygon(Vec::new(), square(-200, 1024, 3072, 3072))]);
        let styled = styled(
            r##"[{ "id": "landuse", "type": "fill", "source-layer": "landuse", "paint": {
                "fill-color": ["interpolate", ["linear"], ["zoom"], 0, "#000000", 10, "#ffffff"],
                "fill-outline-color": "#ff0000" } }]"##,
            &bytes,
            (3, 4, 2),
            14,
            &[],
        );

        assert_eq!(
            styled
                .features
                .iter()
                .map(|f| (f.sublayer, f.part == Part::Outline))
                .collect::<Vec<_>>(),
            [(0, false), (0, true)]
        );

        let [Primitive::Fill(fill), Primitive::Line(outline)] = primitives(&styled)[..] else {
            panic!("a fill and its outline");
        };

        // The fill's color at the tile's level and the next (3 and 4): 30 % and 40 % white
        assert!((fill.color[0] - 0.3).abs() < 1e-5 && (fill.end_color[0] - 0.4).abs() < 1e-5);
        assert_eq!(outline.color, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(outline.width, [1.0; 4]);
    }

    #[test]
    fn a_building_s_height_and_base_its_landmarks_and_those_3d_buildings_replace() {
        let poi = Feature {
            kind: 1,
            properties: vec![("class", Prop::Text("museum"))],
            lists: vec![vec![[1500, 1500]]],
        };
        let bytes = [
            layer(
                "building",
                &[polygon(
                    vec![("hauteur", Prop::Number(12.0))],
                    square(1024, 1024, 3072, 3072),
                )],
            ),
            layer("poi", &[poi]),
        ]
        .concat();
        let layers = r##"[{ "id": "building-3d", "type": "fill-extrusion", "source-layer": "building", "paint": {
            "fill-extrusion-color": ["interpolate", ["linear"], ["zoom"], 13.5, "#000000", 16.5, "#ff0000"],
            "fill-extrusion-height": ["interpolate", ["linear"], ["zoom"], 14, 0, 15, ["get", "hauteur"]],
            "fill-extrusion-base": 2 } }]"##;
        let styled_at = |covered: &[[f64; 4]]| styled(layers, &bytes, (14, 8192, 5001), 14, covered);
        let [Primitive::Extrusion(building)] = primitives(&styled_at(&[]))[..] else {
            panic!("a building");
        };

        // Its color at its level, then two past it, the deepest's (14 and 16 of a ramp from 13.5 to 16.5)
        assert!((building.color[0] - 0.5 / 3.0).abs() < 1e-5);
        assert!((building.end_color[0] - 2.5 / 3.0).abs() < 1e-5);
        assert_eq!(building.height, [0.0, 0.0, 12.0, 12.0]);
        assert_eq!(building.base, [2.0; 4]);
        // A museum in it: a landmark
        assert!(building.landmark);
        // A box of 3D buildings over it: left out; one beside it: kept
        assert_eq!(styled_at(&[[0.0, -85.0, 0.02, 85.0]]).features, []);
        assert_eq!(styled_at(&[[1.0, -85.0, 2.0, 85.0]]).features.len(), 1);

        // Just east of the antimeridian, at 179.99° west: in the boxes across it, written past 180° or before -180°
        let beside = |covered: &[[f64; 4]]| styled(layers, &bytes, (14, 0, 5001), 14, covered).features.len();

        assert_eq!(beside(&[[179.0, -85.0, 181.0, 85.0]]), 0);
        assert_eq!(beside(&[[-181.0, -85.0, -179.0, 85.0]]), 0);
        assert_eq!(beside(&[[-180.0, -85.0, 180.0, 85.0]]), 0);
        assert_eq!(beside(&[[178.0, -85.0, 179.0, 85.0]]), 1);
    }

    #[test]
    fn a_line_s_values_are_those_of_its_primitive() {
        let bytes = layer(
            "route",
            &[Feature {
                kind: 2,
                properties: Vec::new(),
                lists: vec![vec![[0, 0], [10, 10]]],
            }],
        );
        let styled = styled(
            r#"[{ "id": "r", "type": "line", "source-layer": "route", "paint": { "line-color": "hsl(0, 100%, 50%)" } }]"#,
            &bytes,
            (14, 8192, 5000),
            18,
            &[],
        );

        assert_eq!(
            primitives(&styled),
            [Primitive::Line(Line {
                color: [1.0, 0.0, 0.0, 1.0],
                end_color: [1.0, 0.0, 0.0, 1.0],
                width: [1.0; 4],
                offset: [0.0; 4],
                blur: 0.0,
                pattern: None,
            })]
        );
    }
}
