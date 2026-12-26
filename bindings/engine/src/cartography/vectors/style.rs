//! A vector basemap's style loaded for the page (`isard_layers::maplibre_style::load`, as the native application loads
//! it): fetched through the browser's `Fetch`, its archived sources read by the page's archive readers; what its layers
//! draw of it (`isard_layers::vector_tiles::layer`), its sprites, their sheets decoded by the page; its raster
//! layers (`isard_layers::maplibre_style::rasters`), which the page shows as raster layers of the map, and the colors of
//! a raster of values

use crate::engine::Engine;
use isard_layers::feature_layers::style::ramp_of;
use isard_layers::maplibre_style::json::Json;
use isard_layers::maplibre_style::load::{Archives, LoadedStyle, SourceTiles, StyleInput, load_style};
use isard_layers::maplibre_style::rasters;
use isard_layers::maplibre_style::sprites::{Sheet, Sprite, load_sprites, sprite_sources};
use isard_layers::vector_tiles::layer::{VectorTileLayer, drawn_layers, has_pattern, shows_icons};
use isard_system::web::Browser;
use js_sys::{Array, Function, Promise, Reflect, Uint32Array};
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, future_to_promise};

#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r"
/** What a vector basemap's style says once loaded (`LoadedVectorStyle.read`) */
export interface VectorStyleContent {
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

/** The style layers a vector layer draws (`LoadedVectorStyle.drawnLayers`) */
export interface DrawnStyleLayers {
  /** The place of each among the style's layers followed by the application's own */
  places: Uint32Array;
  /** Whether one is drawn with a pattern, an image of the style's sprites */
  patterns: boolean;
}

/** A sprite's sheet (its PNG file) decoded by the page to RGBA pixels, straight alpha; undefined without pixels */
export type DecodeSheet = (
  png: Uint8Array<ArrayBuffer>,
) => Promise<{ width: number; height: number; data: Uint8Array } | undefined>;
";

/// The vector basemap style at `url`, or given as its JSON `text` (one of the two), loaded: its first vector
/// source resolved (an archive through `archives`, else its tiles, else its TileJSON fetched), its raster sources
/// of tiles, its layers of other sources and kinds left out; its buildings as flat fills when `flat_buildings`
/// (`LoadedStyle::with_flat_buildings`). Rejected with the reason when it cannot be
#[wasm_bindgen(js_name = loadVectorStyle, unchecked_return_type = "Promise<LoadedVectorStyle>")]
pub fn load_vector_style(
    url: Option<String>,
    text: Option<String>,
    #[wasm_bindgen(unchecked_param_type = "ArchiveTiles")] archives: Function,
    flat_buildings: bool,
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

        let loaded = if flat_buildings {
            loaded.with_flat_buildings()
        } else {
            loaded
        };

        Ok(LoadedVectorStyle {
            loaded,
            sprites: Rc::default(),
        }
        .into())
    })
}

/// A vector basemap's style loaded, and its sprites once asked for: what its layers and its labels draw of it. The page
/// frees it with its `VectorTiles`
#[wasm_bindgen]
pub struct LoadedVectorStyle {
    loaded: LoadedStyle,
    /// Empty until `loadSprites`, whose future outlives a style the page frees meanwhile
    sprites: Rc<RefCell<Vec<Sprite>>>,
}

#[wasm_bindgen]
impl LoadedVectorStyle {
    /// What the style says, for the page
    #[wasm_bindgen(unchecked_return_type = "VectorStyleContent")]
    #[must_use]
    pub fn read(&self) -> JsValue {
        object(&self.loaded)
    }

    /// The style layers a vector layer draws (`isard_layers::vector_tiles::layer::drawn_layers`): those the
    /// application keeps (`kept`, a number per layer of the style, 0 for one left out), then its own (`extra`, a JSON
    /// list)
    ///
    /// # Errors
    ///
    /// `extra` is not a JSON list
    #[wasm_bindgen(js_name = drawnLayers, unchecked_return_type = "DrawnStyleLayers")]
    pub fn drawn_layers(&self, kept: &[u8], extra: &str) -> Result<JsValue, JsError> {
        let extra = json_list(extra, "the extra layers")?;
        let drawn = drawn_layers(&self.loaded, |place, _| is_kept(kept, place), &extra);
        let places: Vec<u32> = drawn.iter().map(|&(place, _)| place as u32).collect();
        let patterns = drawn.iter().any(|(_, layer)| has_pattern(layer));

        Ok(crate::js::object(&[
            ("places", Uint32Array::from(places.as_slice()).into()),
            ("patterns", patterns.into()),
        ]))
    }

    /// Whether its labels show icons, whose images are in its sprites (`loadSprites`)
    #[wasm_bindgen(js_name = showsIcons)]
    #[must_use]
    pub fn shows_icons(&self) -> bool {
        shows_icons(&self.loaded)
    }

    /// The labels of its symbol layers that the application keeps (`kept`, a number per layer of the style, 0 for one
    /// left out), with the sprites loaded so far, as `setVectorTileLayer` takes them; a label in a building stands on
    /// its roof when `roofs`
    #[must_use]
    pub fn labels(&self, kept: &[u8], roofs: bool) -> String {
        VectorTileLayer::labels_of_style(
            &self.loaded,
            |place, _| is_kept(kept, place),
            &self.sprites.borrow(),
            roofs,
        )
    }

    /// Loads its sprites (`isard_layers::maplibre_style::sprites::load_sprites`), the `@2x` ones on a `high_density`
    /// screen, their sheets decoded by the page (`decode`), in place of those loaded before; one that fails now but was
    /// loaded before stays. Resolves with how many are missing
    #[wasm_bindgen(js_name = loadSprites, unchecked_return_type = "Promise<number>")]
    pub fn load_sprites(
        &self,
        high_density: bool,
        #[wasm_bindgen(unchecked_param_type = "DecodeSheet")] decode: Function,
    ) -> Promise {
        let sprite = self.loaded.style.get("sprite").cloned().unwrap_or(Json::Null);
        let sprites = self.sprites.clone();

        future_to_promise(async move {
            let decode = async |png: js_sys::Uint8Array| decoded_sheet(&decode, &png).await;
            let found = load_sprites(&Browser::new(None), &sprite, high_density, decode).await;
            let mut sprites = sprites.borrow_mut();

            sprites.retain(|before| found.iter().all(|sprite| sprite.id != before.id));
            sprites.extend(found);

            let missing = sprite_sources(&sprite).len() - sprites.len();

            Ok((missing as u32).into())
        })
    }
}

#[wasm_bindgen]
impl Engine {
    /// The sprites of a vector basemap's `style`, once loaded (`LoadedVectorStyle.loadSprites`): their images join the
    /// map's under `prefix` then their names in the style, each cut into the icon atlas the first time a label or a
    /// pattern shows it (`Sprites::add`). Their pixels are shared with `style`, not copied
    #[wasm_bindgen(js_name = addSprites)]
    pub fn add_sprites(&mut self, prefix: &str, style: &LoadedVectorStyle) {
        for sprite in style.sprites.borrow().iter() {
            self.map_view.layered.sprites.add(prefix, sprite);
        }
    }
}

/// Whether the application keeps the style layer at `place` (`kept`: a number per layer, 0 for one left out)
fn is_kept(kept: &[u8], place: usize) -> bool {
    kept.get(place).is_some_and(|&kept| kept != 0)
}

/// A JSON list read; `what` names it in the error
fn json_list(text: &str, what: &str) -> Result<Vec<Json>, JsError> {
    match Json::parse(text) {
        Ok(Json::Array(list)) => Ok(list),
        Ok(_) => Err(JsError::new(&format!("isard: {what} are not a list"))),
        Err(e) => Err(JsError::new(&format!("isard: {what} are not JSON (at byte {})", e.at))),
    }
}

/// A sprite's sheet decoded by the page (`DecodeSheet`); None if the page could not
async fn decoded_sheet(decode: &Function, png: &js_sys::Uint8Array) -> Option<Sheet> {
    let decoding = decode.call1(&JsValue::NULL, png).ok()?;
    let pixels = JsFuture::from(Promise::resolve(&decoding)).await.ok()?;
    let rgba: js_sys::Uint8Array = crate::js::get(&pixels, "data").dyn_into().ok()?;

    Some(Sheet {
        width: crate::js::number(&pixels, "width")? as u32,
        height: crate::js::number(&pixels, "height")? as u32,
        rgba: rgba.to_vec(),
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

/// What the style says, as `VectorStyleContent`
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
        let layers = json_list(layers, "a style's layers")?;

        Ok(Self(rasters::StyleRasters::of(&layers, &sources)))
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
