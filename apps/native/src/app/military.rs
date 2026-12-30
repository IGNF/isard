//! The military symbols over the map, as a page writes `addMilitarySymbols(map, { provider, data, sidc, symbol, size,
//! height, overlap })` (`isard/military`): points drawn as the symbols of their codes (APP-6, MIL-STD-2525). The
//! options come as JSON, each value of a feature a MapLibre expression of its properties (`["get", "sidc"]`) where the
//! page gives a function; the provider is isard's own symbols (`defense::symbols::DrawnSymbols`). As on the page, the
//! images missing are asked of the provider once each and their offsets kept (`defense::symbol_images::SymbolImages`),
//! the images packed into the map's icons, and the points labelled by a symbol layer of their own with those icons.

use super::backend::NativeBackend;
use super::native_map::NativeMap;
use super::open::DiskOrNetwork;
use isard_layers::defense::symbol_images::{Request, Symbol, SymbolImage, SymbolImages};
use isard_layers::defense::symbols::DrawnSymbols;
use isard_layers::maplibre_style::expression::{Compiler, Context, Expression};
use isard_layers::maplibre_style::json::Json;
use isard_layers::maplibre_style::value::Value;
use isard_layers::mvt::GeometryType;
use serde_json::{Map as JsonObject, Value as JsonValue, json};

/// The symbols of a plan's units, drawn, before their layer is added
pub struct ReadSymbols {
    /// Each symbol's image and what it was asked as
    images: Vec<(Request, SymbolImage)>,
    /// Their labels' features, as JSON
    labels: String,
}

/// The military symbols of `options` (`addMilitarySymbols`' options as JSON: `data` a GeoJSON feature collection or a
/// file's path or URL, read from `files`; `sidc` and each field of `symbol` an expression, `size`, `height`,
/// `overlap`), their images drawn
///
/// # Errors
///
/// When the options are not JSON, or their data not read or not a feature collection
pub(super) fn read(options: &str, files: &DiskOrNetwork) -> Result<ReadSymbols, String> {
    let read = |text: &str| Json::parse(text).map_err(|e| format!("--military: JSON malformed at {}", e.at));
    let options = read(options)?;
    let data = match options.get("data") {
        Some(Json::String(at)) => read(&files.read_text(at).map_err(|e| format!("--military: {e}"))?)?,
        Some(data) => data.clone(),
        None => return Err("--military: its data, a feature collection".to_owned()),
    };
    let features = data
        .get("features")
        .and_then(Json::as_array)
        .ok_or("--military: data is not a feature collection")?;

    let mut compiler = Compiler::default();
    let sidc = compiler.value(options.get("sidc").ok_or("--military: its sidc")?);
    let fields: Vec<(String, Expression)> = match options.get("symbol") {
        Some(Json::Object(fields)) => fields
            .iter()
            .map(|(name, value)| (name.clone(), compiler.value(value)))
            .collect(),
        _ => Vec::new(),
    };
    let height = options.get("height").map(|h| compiler.value(h));
    let size = options.get("size").and_then(Json::as_f64);
    let overlap = options.get("overlap").map_or(JsonValue::Bool(false), json_of_style);

    // Each point feature's places, symbol and height, as the page evaluates its options feature by feature
    let mut points: Vec<(Vec<[f64; 2]>, f64)> = Vec::new();
    let mut symbols: Vec<Symbol> = Vec::new();

    for feature in features {
        let places = point_places(feature.get("geometry"));

        if places.is_empty() {
            continue;
        }

        let properties = feature.get("properties").cloned().unwrap_or(Json::Null);
        let context = Context {
            zoom: 0.0,
            geometry_type: GeometryType::Point,
            id: None,
            properties: &properties,
        };
        let symbol_fields: JsonObject<String, JsonValue> = fields
            .iter()
            .map(|(name, value)| (name.clone(), json_of(&value.evaluate(&context))))
            .collect();

        symbols.push(Symbol {
            sidc: sidc.evaluate(&context).text().into_owned(),
            fields: JsonValue::Object(symbol_fields).to_string(),
        });
        points.push((places, height.as_ref().map_or(0.0, |h| h.evaluate(&context).number())));
    }

    let mut images = Vec::new();
    let icons = SymbolImages::default().resolve(&symbols, size, Some(&mut DrawnSymbols), &mut |request, image| {
        images.push((request.clone(), image.clone()));
    });

    // Each symbol's label: its icon alone, its anchor on the point, as the layer's preset (`MilitarySymbolIcons`), the
    // icon's color and opacity the symbol layer's defaults (`#000`, 1: an image not a distance field keeps its own)
    let labels: Vec<JsonValue> = points
        .iter()
        .zip(&icons)
        .filter(|(_, icon)| !icon.image.is_empty())
        .map(|((places, height), icon)| {
            json!({
                "points": places,
                "parts": [],
                "height": height,
                "icon": {
                    "image": icon.image,
                    "offset": icon.offset,
                    "overlap": overlap,
                    "color": [0, 0, 0, 1],
                    "opacity": 1,
                },
            })
        })
        .collect();

    Ok(ReadSymbols {
        images,
        labels: JsonValue::Array(labels).to_string(),
    })
}

impl ReadSymbols {
    /// The symbols in a new symbol layer of `map`, their images packed into its icons, as the page's `addImage` adds
    /// them; the layer's id
    ///
    /// # Errors
    ///
    /// When the labels are not made
    pub fn add(self, map: &mut NativeMap<impl NativeBackend>) -> Result<u32, String> {
        let mut index = JsonObject::new();

        for (request, image) in self.images {
            if let Some((x, y)) = map.add_icon(image.width, image.height, &image.rgba) {
                index.insert(
                    request.key,
                    json!({ "x": x, "y": y, "width": image.width, "height": image.height, "pixelRatio": request.pixel_ratio }),
                );
            }
        }

        let id = map.add_symbols()?;
        // No text: no glyph range to read
        let made = map.label_features((&self.labels, &JsonValue::Object(index).to_string()), &mut |_, _| None)?;

        map.set_symbol_style(id, &isard_layers::labels::placement::SymbolStyle::default());
        map.set_symbols(id, &made)?;

        Ok(id)
    }
}

/// The points of a GeoJSON point or multipoint (longitude, latitude); none for another geometry
fn point_places(geometry: Option<&Json>) -> Vec<[f64; 2]> {
    let position = |p: &Json| match p.as_array()?.as_slice() {
        [lon, lat, ..] => Some([lon.as_f64()?, lat.as_f64()?]),
        _ => None,
    };
    let coordinates = geometry.and_then(|g| g.get("coordinates"));

    match geometry.and_then(|g| g.get("type")).and_then(Json::as_str) {
        Some("Point") => coordinates.and_then(position).into_iter().collect(),
        Some("MultiPoint") => coordinates
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
            .filter_map(position)
            .collect(),
        _ => Vec::new(),
    }
}

/// An evaluated value as the provider's fields hold it
fn json_of(value: &Value<'_>) -> JsonValue {
    match value {
        Value::Null | Value::Unsupported | Value::Color(_) | Value::Object(_) => JsonValue::Null,
        Value::Bool(b) => JsonValue::Bool(*b),
        Value::Number(n) => json!(n),
        Value::String(text) => JsonValue::String(text.clone().into_owned()),
        Value::Array(list) => JsonValue::Array(list.iter().map(json_of).collect()),
    }
}

/// A value of the options written as it is (the symbols' `overlap`: `true`, `"allow"`, `"ignore"`)
fn json_of_style(value: &Json) -> JsonValue {
    serde_json::from_str(&value.to_string()).unwrap_or(JsonValue::Null)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::app::comparison::{CENTER, HEIGHT, MAX_DIFF, WIDTH, differ};
    use isard_map::camera::Pose;
    use isard_map::navigation::Movement;
    use isard_rhi::wgpu::frame::Wgpu;
    use isard_system::native::Network;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    /// The web example's units (`examples/shared/military.ts`) moved round the scenes' center: friendly in both
    /// forms of code, a hostile one, a code not drawn
    pub(crate) fn options() -> String {
        let (lon, lat) = CENTER;
        let unit = |sidc: &str, name: &str, (x, y): (f64, f64)| {
            json!({
                "type": "Feature",
                "properties": { "sidc": sidc, "name": name },
                "geometry": { "type": "Point", "coordinates": [lon + x, lat + y] },
            })
        };

        json!({
            "data": {
                "type": "FeatureCollection",
                "features": [
                    unit("10031000151211000000", "A/1", (-0.012, 0.004)),
                    unit("SFGPUCA----F---", "2", (0.0, 0.004)),
                    unit("10031000151303000000", "B/3", (0.012, 0.004)),
                    unit("SFGPUCIM---E---", "C/4", (-0.006, -0.004)),
                    unit("SHGPUCA----E---", "", (0.006, -0.004)),
                    unit("unknown", "", (0.0, 0.0)),
                ],
            },
            "sidc": ["get", "sidc"],
            "symbol": { "uniqueDesignation": ["get", "name"] },
            "size": 28,
        })
        .to_string()
    }

    /// Where the tests look: straight down on the scenes' center
    pub(crate) const VIEW: Pose = Pose {
        lon: CENTER.0,
        lat: CENTER.1,
        zoom: 14.0,
        pitch: 0.0,
        bearing: 0.0,
    };

    /// How long the frames are drawn: until loaded, then through the symbols' fade in, on the clock
    const DRAWN: Duration = Duration::from_millis(800);
    /// The least frames drawn in that time: a machine with no GPU draws two or three, the symbols not all there
    const FRAMES: u32 = 20;
    /// The longest they are drawn
    const SLOWEST: Duration = Duration::from_secs(60);

    /// The picture of what `add` puts on a map of the backend `B`, seen from `view`: frames drawn until all is loaded,
    /// then for `DRAWN` and `FRAMES`, compared with `name` of `data/` past `max_diff` of its pixels apart. Without a GPU
    /// the test says so and passes
    pub(crate) fn check_picture<B: NativeBackend>(
        add: impl FnOnce(&mut NativeMap<B>),
        view: Pose,
        (name, max_diff): (&str, f64),
    ) {
        let mut map = match NativeMap::<B>::headless((WIDTH, HEIGHT), 1.0) {
            Ok(map) => map,
            Err(error) => return crate::app::adapter::no_adapter(&error),
        };

        add(&mut map);
        map.move_to(view, Movement::Jump);

        let start = Instant::now();
        let mut loaded = start;
        let mut frames = 0;

        while loaded.elapsed() < DRAWN || frames < FRAMES {
            assert!(start.elapsed() < SLOWEST, "still drawing after {SLOWEST:?}");
            if map.draw_frame(None).expect("a frame") {
                loaded = Instant::now();
                frames = 0;
            } else {
                frames += 1;
            }
        }

        let frame = map.read_frame().expect("the frame read back");

        compare(frame.pixels(), name, (&map.backend.name(), max_diff));
    }

    /// Compares a frame (`WIDTH` × `HEIGHT` RGBA pixels) with the picture `name` of `data/`, by
    /// pixelmatch's color distance, past `max_diff` of its pixels apart; `ISARD_NATIVE_UPDATE=1` writes it, from wgpu's
    /// frame only: Metal's is always held to the same picture
    fn compare(pixels: &[u8], name: &str, (backend, max_diff): (&str, f64)) {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data").join(name);

        if std::env::var_os("ISARD_NATIVE_UPDATE").is_some() && !backend.starts_with("Metal") {
            return image::save_buffer(&path, pixels, WIDTH, HEIGHT, image::ColorType::Rgba8).expect("written");
        }

        let baseline = image::open(&path)
            .unwrap_or_else(|_| panic!("data/{name} (ISARD_NATIVE_UPDATE=1)"))
            .into_rgba8();
        let differing = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(baseline.as_raw().as_chunks::<4>().0)
            .filter(|(a, b)| differ(**a, **b))
            .count();

        assert_eq!(baseline.dimensions(), (WIDTH, HEIGHT));
        assert_eq!(pixels.len(), baseline.as_raw().len(), "{backend}: the frame's size");
        assert!(
            differing as f64 / f64::from(WIDTH * HEIGHT) <= max_diff,
            "{backend}: {differing} pixels differ from data/{name}"
        );
    }

    #[test]
    fn military_symbols_on_wgpu() {
        military_symbols::<Wgpu>();
    }

    #[cfg(target_vendor = "apple")]
    #[test]
    fn military_symbols_on_metal() {
        military_symbols::<isard_rhi::metal::frame::Metal>();
    }

    /// The units drawn as the application draws them (`--military`), compared with `data/military.png`
    fn military_symbols<B: NativeBackend>() {
        check_picture::<B>(
            |map| {
                let files = DiskOrNetwork(Network::with_cache("isard", None));

                read(&options(), &files)
                    .and_then(|symbols| symbols.add(map))
                    .expect("the symbols");
            },
            VIEW,
            ("military.png", MAX_DIFF),
        );
    }
}
