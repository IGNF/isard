//! The application's vector layer, as a page writes `map.vectorTiles({ style }).vectors({ layers, roofs })`: a basemap
//! known by name (`vector_tiles::known_styles`), its style loaded once as the page loads it (`maplibre_style::load`),
//! the style layers its options keep drawn by the layer the page draws them with (`vector_tiles::layer`, its first
//! level and deepest level as there). The engine streams its tiles and hands them to its tasks: threads
//! (`isard_system::native::threads`) running `vector_tiles::task::download_and_run`, the steps the page's workers run
//! (the source tile downloaded, read, styled, cut, made ready for the GPU and packed), under the style the engine
//! broadcast to them; the frame's thread only uploads what comes out, within its budget. Its labels, as a page writes
//! `labels()`: a layer drawing none of the style's layers whose tiles bring the labels of its symbol layers, joined and
//! shown by the engine in a symbol layer of their own (`VectorTileLayer::with_style_labels`), their icons from the
//! style's sprites: fetched as the page fetches them, their sheets decoded here (PNG to pixels), read and cut by the
//! engine (`isard_layers::maplibre_style::sprites`).

use super::network::{Shared, Wake};
use super::target::MapTarget;
use isard_engine::vector_tiles::VectorTileMap;
use isard_layers::city::RoofMode;
use isard_layers::maplibre_style::json::Json;
use isard_layers::maplibre_style::load::{LoadedStyle, NoArchives, StyleInput, load_style};
use isard_layers::maplibre_style::sprites::{Sheet, Sprite, load_sprites};
use isard_layers::vector_tiles::known_styles::basemap_style;
use isard_layers::vector_tiles::layer::VectorTileLayer;
use isard_layers::vector_tiles::source::VectorTileSource;
use isard_layers::vector_tiles::task::{TaskStyle, download_and_run};
use isard_system::Tasks;
use isard_system::native::threads::Threads;
use isard_system::native::{Thread, block_on};
use std::sync::{Arc, OnceLock};

/// The basemap the application draws: OpenFreeMap's Liberty
const BASEMAP: &str = "osm-liberty";
/// Tiles prepared at the same time
const THREADS: usize = 4;

/// What the application's layer draws of the basemap, as the SDK's `vectors()` options say it
pub struct VectorsOptions {
    /// The style layers drawn (the SDK's `layers`)
    pub layers: fn(&Json) -> bool,
    /// How the buildings' roofs are made (the SDK's `roofs`)
    pub roofs: RoofMode,
    /// The labels of the style's symbol layers with its tiles, shown in a symbol layer of their own (the SDK's
    /// `labels()`), hidden by the buildings raised and standing on their roofs
    pub labels: bool,
}

/// The application's layer: its buildings raised, as `vectors({ layers: (l) => l.type === 'fill-extrusion' })`
pub const BUILDINGS: VectorsOptions = VectorsOptions {
    layers: |layer| layer.get("type").and_then(Json::as_str) == Some("fill-extrusion"),
    roofs: RoofMode::Data,
    labels: false,
};

/// The basemap's labels, as `labels()`: no style layer drawn, the labels of all its symbol layers
pub const LABELS: VectorsOptions = VectorsOptions {
    layers: |_| false,
    roofs: RoofMode::Data,
    labels: true,
};

/// The style, loaded once by a thread as the page loads it (`maplibre_style::load`); None if it could not be
pub type SharedStyle = Arc<OnceLock<Option<LoadedStyle>>>;

/// The layer: its style given to the engine once loaded
pub struct VectorLayer {
    id: u32,
    options: VectorsOptions,
    /// The symbol layer its labels show in, if it has some
    symbols: Option<u32>,
    /// Its threads, given to the engine with its style (the engine keeps the tasks of a layer it streams)
    tasks: Option<Box<dyn Tasks>>,
    style: SharedStyle,
    /// The style's sprites for its labels' icons, once a thread loaded them (`load_style_sprites`)
    sprites: Arc<OnceLock<Vec<Sprite>>>,
    /// Its sprites asked of that thread
    sprites_asked: bool,
    /// What the sprites are fetched through, and how their thread wakes the window's
    network: (Arc<Shared>, Wake),
    /// The style given to the engine (its tasks wait for it)
    styled: bool,
    /// Tiles on their way at the last update, or the style still loading
    loading: bool,
}

impl VectorLayer {
    /// The layer on `engine` drawing what `options` keep, its style and tiles fetched through `http`, `wake` called once
    /// the style or a tile is ready
    pub fn new(
        engine: &mut impl MapTarget,
        options: VectorsOptions,
        (http, style): (&Arc<Shared>, &SharedStyle),
        wake: &Wake,
    ) -> Result<Self, String> {
        let id = engine.add_vector_tiles()?;
        let symbols = if options.labels {
            let symbols = engine.add_symbols()?;

            // A basemap's labels: under the application's own, over the layers added after them; the sizes are per
            // label (the layer's own scale and opacity 1 at every zoom), hidden by the buildings raised
            engine.keep_layer_on_top(symbols);
            engine.set_symbol_layer(
                symbols,
                &[0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
                &[0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
                0.0,
                24.0,
                true,
                true,
            );

            Some(symbols)
        } else {
            None
        };
        let fetch = http.clone();
        let threads = Threads::new(
            THREADS,
            "isard vector tiles",
            TaskStyle::read,
            move |input: &[u8], style: &TaskStyle| {
                Ok(block_on(download_and_run(&*fetch, &Thread, style, input))?.into())
            },
            wake,
        )
        .map_err(|e| e.to_string())?;

        let network = (http.clone(), wake.clone());
        // The style loaded away from the window's thread, given to the engine at the first update after
        let (http, loaded, wake) = (http.clone(), style.clone(), wake.clone());

        std::thread::Builder::new()
            .name("isard vector style".to_owned())
            .spawn(move || {
                loaded_style(&http, &loaded);
                wake();
            })
            .map_err(|e| e.to_string())?;

        Ok(Self {
            id,
            options,
            symbols,
            tasks: Some(Box::new(threads)),
            style: style.clone(),
            sprites: Arc::default(),
            sprites_asked: false,
            network,
            styled: false,
            loading: true,
        })
    }

    /// Once a frame, before it is drawn: the style given to the engine once loaded (with labels: once its sprites are
    /// loaded too, asked at the screen's density), its tiles streamed from then on. Whether tiles are still on their way
    pub fn update(&mut self, engine: &mut impl MapTarget) -> bool {
        let style = self.style.clone();
        let sprites = self.sprites.clone();

        if !self.styled
            && let Some(loaded) = style.get()
        {
            if self.symbols.is_some() && !self.sprites_asked {
                self.sprites_asked = true;
                self.load_style_sprites(loaded.as_ref(), engine.pixel_ratio() > 1.0);
            }

            let sprites = if self.symbols.is_some() {
                sprites.get()
            } else {
                Some(&Vec::new())
            };

            if let Some(sprites) = sprites {
                self.styled = true;
                if let Some(loaded) = loaded.as_ref()
                    && let Err(error) = self.set_style(engine, loaded, sprites)
                {
                    eprintln!("isard: the vector layer's style: {error}");
                }
            }
        }
        self.loading = self.style.get().is_none() || engine.vector_tiles().vector_tiles_loading();

        self.loading
    }

    /// Loads the sprites of `style` on a thread (none for a style that could not be loaded), the `@2x` ones on a
    /// `high_density` screen, then wakes the window's thread
    fn load_style_sprites(&self, style: Option<&LoadedStyle>, high_density: bool) {
        let sprite = style.and_then(|loaded| loaded.style.get("sprite")).cloned();
        let (http, wake) = self.network.clone();
        let sprites = self.sprites.clone();
        let load = move || {
            let found = match sprite {
                Some(sprite) => block_on(load_sprites((&*http, &Thread), &sprite, high_density, decode_sheet)),
                None => Vec::new(),
            };

            // Set once: this thread is the only one that loads them
            sprites.get_or_init(|| found);
            wake();
        };

        if let Err(error) = std::thread::Builder::new().name("isard sprites".to_owned()).spawn(load) {
            eprintln!("isard: the basemap's sprites: {error}");
            self.sprites.get_or_init(Vec::new);
        }
    }

    /// The style layers its options keep given to the engine with its threads, its tiles streamed from their first
    /// level (as the page's layer: its tasks, its style, then its loading); with labels, the style's `sprites` given
    /// to the engine first, their images named after this layer
    fn set_style(
        &mut self,
        engine: &mut impl MapTarget,
        loaded: &LoadedStyle,
        sprites: &[Sprite],
    ) -> Result<(), String> {
        let mut layer = VectorTileLayer::of_style(loaded, self.options.layers, self.options.roofs)?;
        let first_level = layer.first_level();
        let sprite_prefix = format!("{}/", self.id);

        if self.symbols.is_some() {
            layer = layer.with_style_labels(loaded, |_| true, sprites, true);

            for sprite in sprites {
                engine.vector_tiles().add_sprite(&sprite_prefix, sprite.clone());
            }
        }

        if let Some(tasks) = self.tasks.take() {
            engine.vector_tiles().set_vector_tile_tasks(self.id, tasks);
        }

        let source = VectorTileSource::new(first_level, loaded.max_zoom);
        let map = engine.vector_tiles();

        map.set_vector_tile_layer(self.id, layer)?;
        map.set_vector_tile_loading(self.id, source, f64::INFINITY);
        if let Some(symbols) = self.symbols {
            map.set_vector_tile_labels(self.id, symbols, &sprite_prefix);
        }

        Ok(())
    }

    /// Whether tiles were on their way at the last update
    pub fn waiting(&self) -> bool {
        self.loading
    }
}

/// A sprite's sheet decoded: PNG bytes to RGBA pixels; None for bytes that are not an image
fn decode_sheet(png: &[u8]) -> Option<Sheet> {
    let image = image::load_from_memory(png).ok()?.into_rgba8();

    Some(Sheet {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
    })
}

/// The basemap's style loaded (once), its failure said once
pub fn loaded_style<'a>(http: &Shared, style: &'a OnceLock<Option<LoadedStyle>>) -> Option<&'a LoadedStyle> {
    style
        .get_or_init(|| {
            let url = basemap_style(BASEMAP)?;

            block_on(load_style(http, &NoArchives, StyleInput::Url(&url)))
                .inspect_err(|error| isard_wgpu::host::warn(&format!("the basemap: {url}: {error}")))
                .ok()
        })
        .as_ref()
}
