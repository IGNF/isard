//! A plan's tactical graphics over the map, as a page writes `addTacticalGraphics(map, mergeTactical(graphics.map((g)
//! => tacticalGraphic(g.sidc, g.points, g.options))), { width, fillOpacity, textSize })` (`isard/military`): the
//! graphics from their codes and control points (`defense::tactical`, the page's module the same Rust), merged, then
//! the four layers of the page's group (`defense::api::TacticalGraphics`) with their presets' styles: the arrows
//! filled, the current lines solid, the planned lines dashed, the labels in their colors on a white halo.

use super::backend::NativeBackend;
use super::native_map::NativeMap;
use super::open::DiskOrNetwork;
use isard_data::features::{Features, Kind};
use isard_graphic_engine::renderer::glyph_atlas::GlyphAtlas;
use isard_graphic_engine::scene::polylines::Polylines;
use isard_layers::defense::tactical::{self, FeatureCollection, TacticalGraphic, TacticalOptions};
use isard_layers::feature_layers::read;
use isard_layers::labels::candidates::DEFAULT_FONT;
use isard_layers::labels::features::{Labelling, Rings, label_features};
use isard_layers::labels::glyphs::GLYPHS_URL;
use isard_layers::labels::placement::SymbolStyle;
use isard_layers::labels::tile::{Fonts, GlyphRange};
use isard_layers::maplibre_style::color::parse_css_color;
use isard_layers::maplibre_style::json::Json;
use isard_layers::xyz::download::{ATTEMPTS, RETRY_PAUSE};
use isard_system::native::{Network, Thread, block_on};
use isard_system::url::component;
use isard_system::{Fetch as _, Request, Retried};
use serde::Deserialize;
use serde_json::{Value as JsonValue, json};
use std::collections::HashMap;

/// Code points per glyph file
const RANGE: u32 = 256;

/// A graphic as the page gives it to `tacticalGraphic`: its code, its control points (longitude, latitude), its name,
/// echelon and width
#[derive(Deserialize)]
struct Graphic {
    sidc: String,
    points: Vec<[f64; 2]>,
    #[serde(default)]
    options: TacticalOptions,
}

/// `--tactical`'s options: the graphics (a list, or a file's path holding one), and `addTacticalGraphics`' options
/// with their defaults (`defense::api::TacticalGraphicsOptions`)
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Options {
    graphics: JsonValue,
    #[serde(default = "default_width")]
    width: f64,
    #[serde(default = "default_fill_opacity")]
    fill_opacity: f64,
    #[serde(default = "default_text_size")]
    text_size: f64,
}

const fn default_width() -> f64 {
    2.5
}

const fn default_fill_opacity() -> f64 {
    0.35
}

const fn default_text_size() -> f64 {
    13.0
}

/// A plan read, before its layers are added
pub struct ReadGraphics {
    graphic: TacticalGraphic,
    width: f64,
    fill_opacity: f64,
    /// Its labels' features, as JSON
    labels: String,
    /// The glyph ranges its labels are written with, by font and first code point: None for one not read
    glyphs: HashMap<GlyphRange, Option<Vec<u8>>>,
}

/// The tactical graphics of `options` (`{"graphics": [{"sidc", "points", "options": {"name", "width"}}] or a file's
/// path or URL, "width", "fillOpacity", "textSize"}`), the file read from `files`, the labels' glyphs from `glyphs`
///
/// # Errors
///
/// When the options are not JSON of that shape, or their file not read
pub(super) fn read(
    options: &str,
    files: &DiskOrNetwork,
    mut glyphs: impl FnMut(&str, u32) -> Option<Vec<u8>>,
) -> Result<ReadGraphics, String> {
    let options: Options = serde_json::from_str(options).map_err(|e| format!("--tactical: {e}"))?;
    let graphics: Vec<Graphic> = match options.graphics {
        JsonValue::String(at) => serde_json::from_str(&files.read_text(&at).map_err(|e| format!("--tactical: {e}"))?),
        list => serde_json::from_value(list),
    }
    .map_err(|e| format!("--tactical: its graphics: {e}"))?;
    let graphic = tactical::merge(
        graphics
            .iter()
            .filter_map(|g| tactical::graphic(&g.sidc, &g.points, &g.options)),
    );
    let labels = labels(&graphic, options.text_size);
    let glyphs = ranges_of(&labels)
        .into_iter()
        .map(|(font, start)| {
            let range = glyphs(&font, start);

            ((font, start), range)
        })
        .collect();

    Ok(ReadGraphics {
        graphic,
        width: options.width,
        fill_opacity: options.fill_opacity,
        labels: labels.to_string(),
        glyphs,
    })
}

/// The glyph ranges `labels` are written with: those missing from a map without any
fn ranges_of(labels: &JsonValue) -> Vec<GlyphRange> {
    let labels = Json::parse(&labels.to_string()).expect("the labels' own JSON");

    match label_features(
        (&labels, &Rings::default()),
        &Json::Null,
        &Fonts::default(),
        &mut GlyphAtlas::default(),
        0.0,
    ) {
        Labelling::GlyphsMissing(ranges) => ranges,
        Labelling::Labelled(_) => Vec::new(),
    }
}

impl ReadGraphics {
    /// The graphics in four new layers of `map`
    ///
    /// # Errors
    ///
    /// When a layer is not made
    pub fn add(mut self, map: &mut NativeMap<impl NativeBackend>) -> Result<(), String> {
        add_areas(map, &self.graphic, self.fill_opacity)?;
        add_lines(map, &self.graphic, self.width)?;

        let id = map.add_symbols()?;
        let made = map.label_features((&self.labels, "{}"), &mut |font, start| {
            self.glyphs.remove(&(font.to_owned(), start)).flatten()
        })?;

        map.set_symbol_style(id, &SymbolStyle::default());
        map.set_symbols(id, &made)
    }
}

/// The glyph ranges read through `http` from `OpenFreeMap`'s fonts, as the page's `Glyphs` fetches them: none for a
/// range not found, its characters then blank. A request that fails is asked again (`Retried`, as often as a tile); one
/// that still fails is said, once for all the ranges
pub fn glyphs_from(http: &Network) -> impl FnMut(&str, u32) -> Option<Vec<u8>> {
    let mut told = false;

    move |font, start| {
        let url = GLYPHS_URL
            .replace("{fontstack}", &component(font))
            .replace("{range}", &format!("{start}-{}", start + RANGE - 1));

        let requests = Retried {
            fetch: http,
            clock: Thread,
            attempts: ATTEMPTS,
            pause: RETRY_PAUSE,
        };

        block_on(requests.fetch(&Request::new(&*url)))
            .inspect_err(|error| {
                if !std::mem::replace(&mut told, true) {
                    isard_system::platform::warn(&format!("--tactical: labels incomplete, {url}: {error}"));
                }
            })
            .ok()
            .flatten()
    }
}

/// The filled arrows (`TacticalAreas`): in their graphic's color, at the fills' opacity
fn add_areas(map: &mut NativeMap<impl NativeBackend>, graphic: &TacticalGraphic, opacity: f64) -> Result<(), String> {
    let features = features(&graphic.areas, Kind::Polygons)?;
    let count = features.geometry.features();
    let [outer, polygon_start, ring_start] = features.geometry.offsets.as_slice() else {
        return Ok(());
    };
    let id = map.add_fills(
        &features.geometry.positions,
        (ring_start, polygon_start),
        &feature_of_parts(outer),
        count,
    )?;
    let style = json!({ "color": { "values": colors(&graphic.areas) }, "opacity": opacity });

    map.style_features(id, "fills", &style.to_string())
}

/// The lines (`TacticalLines`, `TacticalPlannedLines`): two layers of the same lines in their graphic's color, the
/// current ones solid, the planned ones dashed
fn add_lines(map: &mut NativeMap<impl NativeBackend>, graphic: &TacticalGraphic, width: f64) -> Result<(), String> {
    let features = features(&graphic.lines, Kind::Lines)?;
    let count = features.geometry.features();
    let [outer, start] = features.geometry.offsets.as_slice() else {
        return Ok(());
    };
    let feature = feature_of_parts(outer);
    let lines = Polylines {
        points: &features.geometry.positions,
        start,
        feature: &feature,
    };
    let planned: Vec<bool> = graphic.lines.features.iter().map(|f| f.properties.planned).collect();

    for dashed in [false, true] {
        let id = map.add_lines(&lines, count)?;
        let style = json!({
            "color": { "values": colors(&graphic.lines) },
            "width": width,
            "filter": { "values": planned.iter().map(|&p| p == dashed).collect::<Vec<_>>() },
        });

        if dashed {
            map.set_line_dash(id, 3.0, 2.0);
        }
        map.style_features(id, "lines", &style.to_string())?;
    }

    Ok(())
}

/// The labels (`TacticalLabels`): their text in their graphic's color on a white halo two pixels wide, never hidden
/// by another label, as the page's symbol layer evaluates them for each feature
fn labels(graphic: &TacticalGraphic, size: f64) -> JsonValue {
    graphic
        .labels
        .features
        .iter()
        .filter(|f| !f.properties.text.is_empty())
        .filter_map(|f| match &f.geometry {
            tactical::Geometry::Point { coordinates } => Some(json!({
                "points": [coordinates],
                "lines": [],
                "parts": [{ "text": f.properties.text, "font": DEFAULT_FONT }],
                "font": DEFAULT_FONT,
                "size": size,
                "color": parse_css_color(&f.properties.color).map_or([0.0, 0.0, 0.0, 1.0], |c| c.0),
                "haloColor": [1.0, 1.0, 1.0, 1.0],
                "haloWidth": 2,
                "overlap": "allow",
            })),
            _ => None,
        })
        .collect()
}

/// A collection's features in columns, in Mercator, as a feature layer reads its GeoJSON
fn features(collection: &FeatureCollection, kind: Kind) -> Result<Features, String> {
    let bytes = serde_json::to_vec(collection).map_err(|e| e.to_string())?;

    read::geojson(&bytes, kind).map_err(|e| e.to_string())
}

/// Each feature's color, as the presets' `(p) => p.color` gives it
fn colors(collection: &FeatureCollection) -> Vec<&str> {
    collection
        .features
        .iter()
        .map(|f| f.properties.color.as_str())
        .collect()
}

/// The feature of each part from the outermost offsets: the engine's `feature` arrays
fn feature_of_parts(offsets: &[u32]) -> Vec<u32> {
    (0..)
        .zip(offsets.windows(2))
        .flat_map(|(feature, w)| std::iter::repeat_n(feature, (w[1] - w[0]) as usize))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::military::tests::check_picture;

    /// The share of pixels apart past which the tactical picture differs: its labels' glyph edges and its dashes are
    /// drawn a little differently by the Linux runners' Vulkan than by the Mac that recorded it (0.51 % apart there,
    /// #785), above the scenes' 0.5 %; a missing graphic or label leaves several percent
    const TACTICAL_MAX_DIFF: f64 = 0.01;
    use crate::app::comparison::CENTER;
    use isard_map::camera::Pose;
    use isard_rhi::wgpu::frame::Wgpu;
    use std::path::PathBuf;

    /// The web example's plan (`examples/shared/military.ts`, round 4.35° E, 49.11° N) moved to the scenes' center: a
    /// brigade boundary, phase line BLUE, the main and supporting attacks, objective EAGLE, the planned assembly area OAK
    fn options() -> String {
        let (lon, lat) = CENTER;
        let at = |points: &[[f64; 2]]| -> Vec<[f64; 2]> {
            points.iter().map(|[x, y]| [x - 4.35 + lon, y - 49.11 + lat]).collect()
        };

        json!({
            "graphics": [
                { "sidc": "10032500181101000000", "points": at(&[[4.36, 49.0], [4.355, 49.12], [4.37, 49.25]]) },
                {
                    "sidc": "GFGPGLP----KUSX",
                    "points": at(&[[4.18, 49.14], [4.35, 49.15], [4.52, 49.14]]),
                    "options": { "name": "BLUE" },
                },
                {
                    "sidc": "10032500001514030000",
                    "points": at(&[[4.26, 49.075], [4.275, 49.13], [4.295, 49.18]]),
                    "options": { "name": "GOLD", "width": 2500 },
                },
                {
                    "sidc": "GFGPOLAGS------",
                    "points": at(&[[4.45, 49.08], [4.44, 49.175]]),
                    "options": { "width": 1800 },
                },
                {
                    "sidc": "10032500001517000000",
                    "points": at(&[[4.27, 49.19], [4.33, 49.19], [4.34, 49.215], [4.28, 49.22]]),
                    "options": { "name": "EAGLE" },
                },
                {
                    "sidc": "GFGAGAA--------",
                    "points": at(&[[4.4, 49.015], [4.47, 49.015], [4.47, 49.045], [4.4, 49.045]]),
                    "options": { "name": "OAK" },
                },
            ],
        })
        .to_string()
    }

    /// The glyphs of the labels' font recorded in `data/` (`OpenFreeMap`'s Noto Sans Regular, 0-255): no network
    fn recorded_glyphs(font: &str, start: u32) -> Option<Vec<u8>> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data/noto-sans-regular-0-255.pbf");

        (font == DEFAULT_FONT && start == 0).then(|| std::fs::read(path).expect("data/noto-sans-regular-0-255.pbf"))
    }

    /// Where the tests look: straight down on the plan, as wide as the example's view
    const VIEW: Pose = Pose {
        lon: CENTER.0,
        lat: CENTER.1,
        zoom: 9.8,
        pitch: 0.0,
        bearing: 0.0,
    };

    #[test]
    fn the_example_graphics_make_every_layer() {
        let options: Options = serde_json::from_str(&options()).expect("the options");
        let graphics: Vec<Graphic> = serde_json::from_value(options.graphics).expect("the graphics");
        let graphic = tactical::merge(
            graphics
                .iter()
                .filter_map(|g| tactical::graphic(&g.sidc, &g.points, &g.options)),
        );

        assert_eq!(
            (options.width, options.fill_opacity, options.text_size),
            (2.5, 0.35, 13.0)
        );
        assert!(!graphic.areas.features.is_empty() && !graphic.labels.features.is_empty());
        assert!(graphic.lines.features.iter().any(|f| f.properties.planned));
        assert_eq!(feature_of_parts(&[0, 2, 2, 3]), [0, 0, 2]);
    }

    #[test]
    fn tactical_graphics_on_wgpu() {
        tactical_graphics::<Wgpu>();
    }

    #[cfg(target_vendor = "apple")]
    #[test]
    fn tactical_graphics_on_metal() {
        tactical_graphics::<isard_rhi::metal::frame::Metal>();
    }

    /// The plan drawn as the application draws it (`--tactical`), compared with `data/tactical.png`
    fn tactical_graphics<B: NativeBackend>() {
        check_picture::<B>(
            |map| {
                let files = DiskOrNetwork(Network::with_cache("isard", None));

                read(&options(), &files, recorded_glyphs)
                    .and_then(|graphics| graphics.add(map))
                    .expect("the graphics");
            },
            VIEW,
            ("tactical.png", TACTICAL_MAX_DIFF),
        );
    }
}
