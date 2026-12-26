//! A vector basemap's style loaded for the page (`isard_layers::maplibre_style::load`, as the native application loads
//! it): fetched through the browser's `Fetch`, its archived sources read by the page's archive readers; and its raster
//! layers (`isard_layers::maplibre_style::rasters`), which the page shows as raster layers of the map, and the colors of
//! a raster of values

use isard_layers::feature_layers::style::ramp_of;
use isard_layers::maplibre_style::json::Json;
use isard_layers::maplibre_style::load::{Archives, LoadedStyle, SourceTiles, StyleInput, load_style};
use isard_layers::maplibre_style::rasters;
use isard_system::web::Browser;
use js_sys::{Array, Function, Promise, Reflect};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, future_to_promise};

#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r"
/** A vector basemap's style loaded (`loadVectorStyle`) */
export interface LoadedVectorStyle {
  /** The style's JSON, only the layers of its vector source, of its raster sources and its background kept */
  style: string;
  /** Its vector source's tiles (a URL template) and deepest level */
  tiles: string;
  maxzoom: number;
  /** Its raster sources of tiles, in the style's order */
  rasters: { name: string; tiles: string; maxzoom: number; tileSize: number }[];
}

/** An archived source's tiles (`pmtiles://`, `mbtiles://`), read by the page; undefined for a source not archived */
export type ArchiveTiles = (url: string) => Promise<{ tiles: string; maxzoom?: number } | undefined>;
";

/// The vector basemap style at `url`, or given as its JSON `text` (one of the two), loaded: its first vector
/// source resolved (an archive through `archives`, else its tiles, else its TileJSON fetched), its raster sources
/// of tiles, its layers of other sources and kinds left out. Rejected with the reason when it cannot be
#[wasm_bindgen(js_name = loadVectorStyle, unchecked_return_type = "Promise<LoadedVectorStyle>")]
pub fn load_vector_style(
    url: Option<String>,
    text: Option<String>,
    #[wasm_bindgen(unchecked_param_type = "ArchiveTiles")] archives: Function,
) -> Promise {
    future_to_promise(async move {
        let input = match (&url, &text) {
            (Some(url), None) => StyleInput::Url(url),
            (None, Some(text)) => StyleInput::Text(text),
            _ => return Err(error("loadVectorStyle: give a style's URL or its text, not both").into()),
        };
        let loaded = load_style(&Browser::new(None), &PageArchives(archives), input)
            .await
            .map_err(|e| error(&e.to_string()))?;

        Ok(object(&loaded))
    })
}

/// The page's archive readers, called with a source's URL
struct PageArchives(Function);

impl Archives for PageArchives {
    async fn tiles(&self, url: &str) -> Result<Option<SourceTiles>, String> {
        let called = self.0.call1(&JsValue::NULL, &url.into()).map_err(|e| message(&e))?;
        let found = JsFuture::from(Promise::resolve(&called))
            .await
            .map_err(|e| message(&e))?;

        if found.is_undefined() {
            return Ok(None);
        }

        let tiles = Reflect::get(&found, &"tiles".into())
            .ok()
            .and_then(|t| t.as_string())
            .ok_or("an archive's tiles are not a text")?;
        let max_zoom = Reflect::get(&found, &"maxzoom".into())
            .ok()
            .and_then(|z| z.as_f64())
            .filter(|z| (0.0..=30.0).contains(z))
            .map(|z| z as u8);

        Ok(Some(SourceTiles { tiles, max_zoom }))
    }
}

/// The style loaded, as `LoadedVectorStyle`
fn object(loaded: &LoadedStyle) -> JsValue {
    let rasters: Array = loaded
        .rasters
        .iter()
        .map(|r| {
            crate::js::object(&[
                ("name", r.name.as_str().into()),
                ("tiles", r.tiles.as_str().into()),
                ("maxzoom", r.max_zoom.into()),
                ("tileSize", r.tile_size.into()),
            ])
        })
        .collect();

    crate::js::object(&[
        ("style", loaded.style.to_string().into()),
        ("tiles", loaded.tiles.as_str().into()),
        ("maxzoom", loaded.max_zoom.into()),
        ("rasters", rasters.into()),
    ])
}

/// An error the page's promise is rejected with: `isard: <why>`
fn error(why: &str) -> js_sys::Error {
    js_sys::Error::new(&format!("isard: {why}"))
}

/// What a JavaScript failure says
fn message(thrown: &JsValue) -> String {
    thrown
        .dyn_ref::<js_sys::Error>()
        .map(|e| String::from(e.message()))
        .or_else(|| thrown.as_string())
        .unwrap_or_else(|| "the page's archive reader failed".to_owned())
}

/// The raster layers of a vector style (`isard_layers::maplibre_style::rasters`), read by the SDK's
/// `cartography/vectortiles/companions.ts`: here, the engine being loaded where a style is
#[wasm_bindgen]
pub struct StyleRasters(rasters::StyleRasters);

#[wasm_bindgen]
impl StyleRasters {
    /// Those of a style's `layers` (a JSON list) whose source is among `sources`
    ///
    /// # Errors
    /// Layers that are not a JSON list
    #[wasm_bindgen(constructor)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "wasm-bindgen takes a list of texts by value"
    )]
    pub fn new(layers: &str, sources: Vec<String>) -> Result<StyleRasters, JsError> {
        let layers = Json::parse(layers)
            .map_err(|e| JsError::new(&format!("isard: a style's layers are not JSON (at byte {})", e.at)))?;
        let layers = layers
            .as_array()
            .ok_or_else(|| JsError::new("isard: a style's layers are not a list"))?;

        Ok(Self(rasters::StyleRasters::of(layers, &sources)))
    }

    /// The source of each
    #[must_use]
    pub fn sources(&self) -> Vec<String> {
        self.0.sources()
    }

    /// The operators of their opacities isard does not know, which give no value
    #[must_use]
    pub fn unsupported(&self) -> Vec<String> {
        self.0.unsupported().to_vec()
    }

    /// How many backgrounds of the vector layer are drawn under them
    #[must_use]
    pub fn under(&self) -> usize {
        self.0.under()
    }

    /// The opacity of each at a zoom, 0 out of its zooms
    #[must_use]
    pub fn opacities(&self, zoom: f64) -> Vec<f64> {
        self.0.opacities(zoom)
    }
}

/// The 256 RGBA texels of a ramp: its `values`, in any order, and the CSS color at each (black for what is not one).
/// Asked by the SDK's `cartography/cog-grid.ts` for a COG's grid, which the engine opens
#[wasm_bindgen(js_name = rampColors)]
#[must_use]
#[expect(
    clippy::needless_pass_by_value,
    reason = "wasm-bindgen takes a list of texts by value"
)]
pub fn ramp_colors(values: &[f64], colors: Vec<String>) -> Vec<u8> {
    ramp_of(values.iter().copied().zip(colors.iter().map(String::as_str)))
}
