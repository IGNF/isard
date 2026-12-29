//! The application's vector layer, as a page writes `map.vectorTiles({ style }).vectors({ layers, roofs })`: a basemap
//! known by name (`vector_tiles::known_styles`), its style loaded once as the page loads it (`maplibre_style::load`),
//! the style layers its options keep drawn by the layer the page draws them with (`vector_tiles::layer`, its
//! levels as there). The map streams its tiles and hands them to its tasks: threads
//! (`isard_system::native::threads`) running `vector_tiles::task::download_and_run`, the steps the page's workers run
//! (the source tile downloaded, read, styled, cut, made ready for the GPU and packed), under the style the map
//! broadcast to them; the frame's thread only uploads what comes out, within its budget. Its labels, as a page writes
//! `labels()`: a layer drawing none of the style's layers whose tiles bring the labels of its symbol layers, joined and
//! shown by the map in a symbol layer of their own (`VectorTileLayer::with_labels`), their icons from the
//! style's sprites: fetched as the page fetches them, their sheets decoded here (PNG to pixels), read and cut by the
//! map (`isard_layers::maplibre_style::sprites`).

use super::backend::NativeBackend;
use super::native_map::NativeMap;
use super::network::{Shared, Wake};
use isard_layers::city::RoofMode;
use isard_layers::labels::placement::SymbolStyle;
use isard_layers::maplibre_style::json::Json;
use isard_layers::maplibre_style::load::{LoadedStyle, NoArchives, StyleInput, load_style};
use isard_layers::maplibre_style::sprites::{Sheet, Sprite, load_sprites, missing_sprites};
use isard_layers::vector_tiles::known_styles::basemap_style;
use isard_layers::vector_tiles::layer::{VectorTileLayer, shows_icons};
use isard_layers::vector_tiles::source::VectorTileSource;
use isard_layers::vector_tiles::task::{TaskStyle, download_and_run};
use isard_layers::xyz::download::{ATTEMPTS, RETRY_PAUSE};
use isard_system::native::threads::Threads;
use isard_system::native::{Thread, block_on};
use isard_system::{Retried, Tasks};
use std::sync::{Arc, OnceLock};

/// The basemap the application draws: OpenFreeMap's Liberty
pub(super) const BASEMAP: &str = "osm-liberty";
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

/// The layer: its style given to the map once loaded
pub struct VectorLayer {
    id: u32,
    options: VectorsOptions,
    /// The symbol layer its labels show in, if it has some
    symbols: Option<u32>,
    /// Its threads, given to the map with its style (the map keeps the tasks of a layer it streams)
    tasks: Option<Box<dyn Tasks>>,
    style: SharedStyle,
    /// The style's sprites for its labels' icons, once a thread loaded them (`load_style_sprites`)
    sprites: Arc<OnceLock<Vec<Sprite>>>,
    /// What the sprites are fetched through, and how their thread wakes the window's
    network: (Arc<Shared>, Wake),
    /// The style given to the map (its tasks wait for it)
    styled: bool,
    /// Its labels given to the map, after its style, once their sprites are loaded
    labelled: bool,
}

impl VectorLayer {
    /// The layer on `map` drawing what `options` keep, its style and tiles fetched through `http`, `wake` called once
    /// the style or a tile is ready
    pub fn new(
        map: &mut NativeMap<impl NativeBackend>,
        options: VectorsOptions,
        (http, style): (&Arc<Shared>, &SharedStyle),
        wake: &Wake,
    ) -> Result<Self, String> {
        let id = map.add_vector_tiles();
        let symbols = if options.labels {
            let symbols = map.add_symbols()?;

            // A basemap's labels: under the application's own, over the layers added after them; the sizes are per
            // label (the layer's own scale and opacity 1 at every zoom), hidden by the buildings raised
            map.keep_layer_on_top(symbols);
            map.set_symbol_style(
                symbols,
                &SymbolStyle {
                    occluded: true,
                    ..SymbolStyle::default()
                },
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
        // The style loaded away from the window's thread, given to the map at the first update after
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
            network,
            styled: false,
            labelled: false,
        })
    }

    /// Once a frame, before it is drawn: the style given to the map once loaded, its tiles streamed from then on, then
    /// its labels once its sprites are loaded too (asked at the screen's density): its fills and lines do not wait for
    /// them. Whether tiles or labels are still on their way
    pub fn update(&mut self, map: &mut NativeMap<impl NativeBackend>) -> bool {
        let style = self.style.clone();

        if !self.styled
            && let Some(loaded) = style.get()
        {
            self.styled = true;
            if self.symbols.is_some() {
                self.load_style_sprites(loaded.as_ref(), map.pixel_ratio() > 1.0);
            }
            if let Some(loaded) = loaded
                && let Err(error) = self.set_style(map, loaded)
            {
                eprintln!("isard: the vector layer's style: {error}");
            }
        }

        let sprites = self.sprites.clone();

        if !self.labelled
            && let (Some(symbols), Some(loaded), Some(sprites)) = (self.symbols, style.get(), sprites.get())
        {
            self.labelled = true;
            if let Some(loaded) = loaded {
                self.set_labels(map, symbols, (loaded, sprites));
            }
        }
        style.get().is_none() || (self.symbols.is_some() && !self.labelled) || {
            let (vector_tiles, layers) = map.vector_tiles();

            vector_tiles.loading(layers)
        }
    }

    /// Loads the sprites of `style` on a thread (none for a style that could not be loaded, or whose labels show no
    /// icon), the `@2x` ones on a `high_density` screen, then wakes the window's thread. They are loaded once for the
    /// session: a request that fails is asked again (`Retried`, as often as a tile), the sprites still missing are said
    fn load_style_sprites(&self, style: Option<&LoadedStyle>, high_density: bool) {
        let sprite = style
            .filter(|loaded| shows_icons(loaded))
            .and_then(|loaded| loaded.style.get("sprite"))
            .cloned();
        let (http, wake) = self.network.clone();
        let sprites = self.sprites.clone();
        let load = move || {
            let requests = Retried {
                fetch: &*http,
                clock: Thread,
                attempts: ATTEMPTS,
                pause: RETRY_PAUSE,
            };
            let sprite = sprite.unwrap_or(Json::Null);
            let decode = async |png: Vec<u8>| decode_sheet(&png);
            let found = block_on(load_sprites(&requests, &sprite, high_density, decode));
            let missing = missing_sprites(&sprite, &found);

            if missing > 0 {
                isard_system::platform::warn(&format!(
                    "{missing} of the basemap's sprites not loaded, its icons missing"
                ));
            }

            // Set once: this thread is the only one that loads them
            sprites.get_or_init(|| found);
            wake();
        };

        if let Err(error) = std::thread::Builder::new().name("isard sprites".to_owned()).spawn(load) {
            eprintln!("isard: the basemap's sprites: {error}");
            self.sprites.get_or_init(Vec::new);
        }
    }

    /// The style layers its options keep given to the map with its threads, its tiles streamed (as
    /// the page's layer: its tasks, its style, then its loading)
    fn set_style(&mut self, map: &mut NativeMap<impl NativeBackend>, loaded: &LoadedStyle) -> Result<(), String> {
        let layer = VectorTileLayer::of_style(loaded, |_, layer| (self.options.layers)(layer), self.options.roofs);
        let source = VectorTileSource::new(loaded.max_zoom);
        let (vector_tiles, layers) = map.vector_tiles();

        if let Some(tasks) = self.tasks.take() {
            vector_tiles.set_tasks(self.id, tasks);
        }
        vector_tiles.set_layer(layers, self.id, layer)?;
        vector_tiles.set_source(layers, self.id, source, f64::INFINITY);

        Ok(())
    }

    /// The labels of the style `loaded` given to the map, shown in the symbol layer `symbols`: its `sprites` first,
    /// their images named after this layer
    fn set_labels(
        &self,
        map: &mut NativeMap<impl NativeBackend>,
        symbols: u32,
        (loaded, sprites): (&LoadedStyle, &[Sprite]),
    ) {
        let sprite_prefix = format!("{}/", self.id);

        for sprite in sprites {
            map.sprites().add(&sprite_prefix, sprite);
        }

        let (vector_tiles, layers) = map.vector_tiles();
        let labels = VectorTileLayer::labels_of_style(loaded, |_, _| true, sprites, true);

        vector_tiles.set_label_style(layers, self.id, &labels);
        vector_tiles.set_labels(self.id, symbols, &sprite_prefix);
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

/// The basemap's style loaded (once; a request that fails is asked again, `Retried`, as often as a tile), its failure
/// said once
pub fn loaded_style<'a>(http: &Shared, style: &'a OnceLock<Option<LoadedStyle>>) -> Option<&'a LoadedStyle> {
    style
        .get_or_init(|| {
            let url = basemap_style(BASEMAP)?;
            let requests = Retried {
                fetch: http,
                clock: Thread,
                attempts: ATTEMPTS,
                pause: RETRY_PAUSE,
            };

            block_on(load_style(&requests, &NoArchives, StyleInput::Url(&url)))
                .inspect(|loaded| {
                    for error in &loaded.unread {
                        isard_system::platform::warn(&format!("the basemap: a raster source left out: {error}"));
                    }
                })
                .inspect_err(|error| isard_system::platform::warn(&format!("the basemap: {url}: {error}")))
                .ok()
        })
        .as_ref()
}
