//! The rasters' JavaScript API, and the same natively: added (`addRaster`), given another source or look, shown within
//! polygons or where another layer's tiles keep them, draped on the 3D layers, their tiles counted (`stats`). The layer
//! itself, its pool of tiles and their requests, is `isard_layers::xyz::layer`; each tile is fetched and decoded by the
//! browser (`browser`)

#[cfg(target_arch = "wasm32")]
pub mod browser;

use crate::engine::Engine;
use isard_graphic_engine::renderer::ground_pages::{AltitudeRange, Cut};
use isard_layers::relief::encodings::Encoding;
use isard_layers::xyz::layer::RasterOptions;
use isard_layers::xyz::mask::{DataMask, Mask};
use wasm_bindgen::prelude::*;

/// A raster source on the engine's host, its polar caps with it
pub type RasterLayer = isard_layers::xyz::layer::RasterLayer<crate::host::Platform>;

/// The fewest pixels a side a raster source may give its tiles: a size of 0 or of a few pixels is a mistake that would
/// ask for thousands of tiles a view
const TILE_PIXELS_MIN: i32 = 16;
/// The most pixels a side a raster source may give its tiles (the usual ones are 256 and 512)
const TILE_PIXELS_MAX: i32 = 1024;

#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r#"
/** Tile counters of a raster layer */
export interface RasterLayerStats {
  id: number;
  /** Tiles drawn in the last frame (stand-ins included) */
  drawn: number;
  /** Tiles held on the GPU */
  loaded: number;
  /** Requests in flight */
  inFlight: number;
  /** Arrived tiles waiting for their upload */
  queued: number;
  /** Drawn with an ancestor's texture: the tile itself is not loaded yet */
  standIns: number;
  /** Waiting before a new attempt after errors */
  cooling: number;
  /** Not served (404), covered by an ancestor */
  missing: number;
}
"#;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r#"
/** What the engine asks of the page's decoding workers for the raster tiles (`Engine.setTileLoader`) */
export interface TileLoaderLike {
  abort(id: number): void;
  /**
   * A raster tile's image decoded at `size` × `size`, with its four edges' pixels (`size` RGBA8 pixels each: the top
   * and bottom rows from the left, the left and right columns from the top), which the engine reads for the
   * orthophotos padded with white (`isard_layers::xyz::blank`); null when the pool cannot (no worker left): the engine decodes it
   * then. Rejects when decoding fails or `signal` aborts
   */
  decodeImage?(
    blob: Blob,
    size: number,
    signal: AbortSignal,
  ): Promise<{ bitmap: ImageBitmap; edges: Uint8Array<ArrayBuffer> } | null>;
}
"#;

#[wasm_bindgen]
impl Engine {
    /// Opacity and saturation (0-1) of a raster layer; nothing for another id
    #[wasm_bindgen(js_name = setRasterStyle)]
    pub fn set_raster_style(&mut self, id: u32, opacity: f32, saturation: f32) {
        if let Some(layer) = self.raster_mut(id) {
            layer.look_mut().opacity = opacity;
            layer.look_mut().saturation = saturation;
        }
    }

    /// A raster layer shown within polygons only, or `outside` them: `coordinates` in pairs, `lengths` the points of
    /// each ring, `rings` the rings of each polygon; none: everywhere
    #[wasm_bindgen(js_name = setRasterMask)]
    pub fn set_raster_mask(&mut self, id: u32, coordinates: &[f64], lengths: &[u32], rings: &[u32], outside: bool) {
        if let Some(layer) = self.raster_mut(id) {
            layer.set_mask((!lengths.is_empty()).then(|| Mask::new(coordinates, lengths, rings, outside)));
        }
    }

    /// Shows a raster layer only where another layer keeps it, or everywhere but there (`outside`).
    ///
    /// `raster` is the id of that layer: a raster layer, or a vector tile layer, then drawn only as this mask; none,
    /// the raster layer is shown everywhere again. A raster layer keeps it where its pixels are opaque or, with
    /// `range`, where the altitude its colors encode is between the two numbers (metres, both included; `mapbox`:
    /// Terrain-RGB, else Terrarium)
    #[wasm_bindgen(js_name = setRasterDataMask)]
    pub fn set_raster_data_mask(
        &mut self,
        id: u32,
        raster: Option<u32>,
        outside: bool,
        range: Option<Vec<f64>>,
        mapbox: bool,
    ) {
        let encoding = if mapbox { Encoding::Mapbox } else { Encoding::Terrarium };
        let altitudes = range.and_then(|range| match range[..] {
            [min, max] => Some(AltitudeRange {
                weights: encoding.weights().map(|weight| weight as f32),
                range: [min as f32, max as f32],
            }),
            _ => None,
        });
        let mask = raster.filter(|&by| by != id).map(|by| DataMask {
            by,
            cut: Cut { outside, altitudes },
        });

        if let Some(layer) = self.raster_mut(id) {
            layer.set_data_mask(mask);
        }
    }

    /// A raster layer draped on the roofs, or all the faces, of a 3D Tiles layer, an extrusion layer, a vector tiles
    /// layer's buildings or a model layer (`raster` undefined: none), as Cesium's imagery on 3D Tiles: each point of a
    /// face takes the raster's color where it stands, its longitude and latitude whatever its height. The layer says
    /// itself whether a raster drapes on it (`Layer::set_drape`)
    #[wasm_bindgen(js_name = setDrape)]
    pub fn set_drape(&mut self, id: u32, raster: Option<u32>, all_faces: bool, opacity: f32) {
        let drape = raster.map(|raster| isard_graphic_engine::renderer::overlay::DrapeStyle {
            raster,
            all_faces,
            opacity: opacity.clamp(0.0, 1.0),
        });

        if let Some(layer) = self.map_view.layered.map.layers.by_id_mut(id) {
            layer.set_drape(drape);
        }
    }
}

impl Engine {
    /// The raster layer of this id
    fn raster_mut(&mut self, id: u32) -> Option<&mut RasterLayer> {
        isard_layers::xyz::layer::raster_mut(&mut self.map_view.layered.map.layers, id)
    }
}

/// The raster layer `layer` is, when it is one (`isard_layers::xyz::layer::as_raster`)
pub(crate) fn as_raster(layer: &dyn isard_map::map::layer::Layer) -> Option<&RasterLayer> {
    isard_layers::xyz::layer::as_raster(layer)
}

/// The web adapter's exports returning JavaScript objects
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
    /// Tile counters of the raster layers, for diagnostics
    #[must_use]
    #[wasm_bindgen(unchecked_return_type = "RasterLayerStats[]")]
    pub fn stats(&self) -> js_sys::Array {
        // The relief comes last, with id 0
        let terrain = self
            .map_view
            .layered
            .map
            .terrain
            .as_ref()
            .map(|(source, _)| (0, source.stats()));

        self.map_view
            .layered
            .map
            .layers
            .all()
            .filter_map(|(id, layer)| Some((id, as_raster(&**layer)?.stats())))
            .chain(terrain)
            .map(|(id, stats)| {
                crate::js::object(&[
                    ("id", id.into()),
                    ("drawn", stats.drawn.into()),
                    ("loaded", stats.loaded.into()),
                    ("inFlight", stats.in_flight.into()),
                    ("queued", stats.queued.into()),
                    ("standIns", stats.stand_ins.into()),
                    ("cooling", stats.cooling.into()),
                    ("missing", stats.missing.into()),
                ])
            })
            .collect()
    }
}

/// The exports taking the host's loaders and grids (`host::TileLoader`, `host::SourceGrid`): the page's functions in a browser,
/// the application's natively, where the methods are plain Rust
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
impl Engine {
    /// Raster tiles in Web Mercator, or in another `grid`; `url` holds {z}, {x} and {y} (or `{bbox}`, `{width}`,
    /// `{height}` for a WMS: `isard_layers::tile_template`), and `{time}` for a series, replaced by `time` (the time
    /// shown, as the server takes it: `isard_layers::tile_template::at_time`). `min_z`, `max_z`: its zooms (default
    /// 0 and 19, or those its grid spans: `Grid::zooms`). `size`: side of the tiles' textures (256 by default);
    /// `loader`: draws each tile instead of fetching `url`, `(z, x, y, signal) => Promise<ImageBitmap |
    /// null>`, an image of `size` × `size` (null: nothing there); `ground: false`: draped on 3D layers only; `grid`: the grid its tiles are in where it is
    /// not Web Mercator's (`host::SourceGrid`), each Web Mercator tile and its polar caps planned from it, their source
    /// tiles fetched and drawn by the GPU; `blank`: the server's blank tiles, counted as no tile (three numbers each:
    /// byte length, high and low words of the FNV-1a 64 of the bytes)
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen(js_name = addRaster))]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn add_raster(
        &mut self,
        url: String,
        time: Option<String>,
        min_z: Option<u8>,
        max_z: Option<u8>,
        opacity: f32,
        saturation: f32,
        size: Option<i32>,
        loader: Option<crate::host::TileLoader>,
        ground: Option<bool>,
        grid: Option<crate::host::SourceGrid>,
        blank: Option<Box<[u32]>>,
    ) -> u32 {
        use isard_layers::xyz::host::GivesGrid;

        let (grid, cog) = match grid.and_then(GivesGrid::grid) {
            Some(isard_layers::xyz::grid::GridSource::Known(grid)) => (Some(grid), None),
            Some(isard_layers::xyz::grid::GridSource::File(file)) => (None, Some(file)),
            None => (None, None),
        };
        let (grid_min, grid_max) = grid.as_ref().map_or((0, 19), |grid| grid.zooms());
        let mut layer = RasterLayer::new(
            &*self.shared.memory,
            RasterOptions {
                url: url_at_time(url, time),
                min_z: min_z.unwrap_or(grid_min),
                max_z: max_z.unwrap_or(grid_max),
                ground: ground.unwrap_or(true),
                relief: None,
                body: self.map_view.layered.map.nav.camera.body,
                size: size.unwrap_or(256).clamp(TILE_PIXELS_MIN, TILE_PIXELS_MAX),
                loader,
                grid,
                cog,
                // Three numbers each: byte length, FNV-1a 64's high and low words
                blank: blank
                    .unwrap_or_default()
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|&[bytes, high, low]| (bytes, u64::from(high) << 32 | u64::from(low)))
                    .collect(),
            },
            isard_graphic_engine::renderer::ground::Look {
                opacity,
                saturation,
                clip: isard_layers::xyz::layer::UNCLIPPED,
            },
            self.map_view.redraw.clone(),
        );

        layer.set_caps(&*self.shared.memory, self.grid.clone());
        // The orthophotos' edges (`isard_layers::xyz::blank`) and the tiles of files read by the map's page
        #[cfg(target_arch = "wasm32")]
        layer.set_decoders(self.decoders.clone());
        layer.tell_failures(
            self.map_view.layered.map.layers.next_id(),
            self.map_view.failures.clone(),
        );
        self.add_layer(Box::new(layer))
    }

    /// Another URL (its `{time}` replaced by `time`, as `addRaster`'s) for a raster layer, and of its polar
    /// caps, its tiles and caps kept until replaced
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen(js_name = setRasterSource))]
    pub fn set_raster_source(&mut self, id: u32, url: String, time: Option<String>) {
        let (shared, tiles) = (self.shared.clone(), self.grid.clone());

        if let Some(layer) = self.raster_mut(id) {
            layer.set_source(url_at_time(url, time));
            layer.set_caps(&*shared.memory, tiles);
        }
    }
}

/// A raster's URL at the time it shows: its template as it is when it does not follow the map's time
fn url_at_time(template: String, time: Option<String>) -> String {
    match time {
        Some(time) => isard_layers::tile_template::at_time(&template, &time),
        None => template,
    }
}
