//! The buildings of OpenFreeMap's vector tiles raised in 3D, as the SDK's `vectorTiles(…).vectors()` raises a style's
//! `fill-extrusion` layers (here Liberty's, its style loaded once as the page loads it, `maplibre_style::load`). The
//! engine streams the layer's tiles (`set_vector_tile_loading`, as the SDK's layer: past the source's deepest level cut
//! again down to level 18) and hands them to the layer's tasks (`set_vector_tile_tasks`): threads
//! (`isard_system::native::threads`) download each tile's source tile (`vector_tiles::download`) and run the task the
//! browser's basemap workers run (`isard_layers::vector_tiles::task::run`: read, styled, cut to the tile, made ready for
//! the GPU and packed), under the style the engine broadcast to them (`set_vector_tile_style`); the frame's thread only
//! uploads what comes out, within its budget.

use super::network::{Shared, Wake};
use super::target::MapTarget;
use isard_layers::city::RoofMode;
use isard_layers::maplibre_style::json::Json;
use isard_layers::maplibre_style::load::{LoadedStyle, NoArchives, StyleInput, load_style};
use isard_layers::vector_tiles::download::download;
use isard_layers::vector_tiles::task::{TaskStyle, VectorTileTask, run};
use isard_system::Priority;
use isard_system::native::threads::Threads;
use isard_system::native::{Thread, block_on};
use std::sync::{Arc, OnceLock};

/// OpenFreeMap's Liberty style, whose `fill-extrusion` layers are drawn
const STYLE: &str = "https://tiles.openfreemap.org/styles/liberty";
/// The deepest level the tiles are cut at past the source's (the SDK's `OVERZOOM_LEVEL`)
const OVERZOOM_LEVEL: u8 = 18;
/// Liberty's `building-3d`'s first zoom
const MIN_ZOOM: f64 = 14.0;
/// The source's first level with buildings (OpenMapTiles' schema): the tiles above it are not fetched
const SOURCE_MIN_ZOOM: u8 = 13;
/// The last zoom a tile of the deepest level is drawn at
const LAST_ZOOM: f64 = 24.0;
/// Tiles read and cut at the same time
const THREADS: usize = 4;

/// The style, loaded once by a thread as the page loads it (`maplibre_style::load`: its source's tiles and deepest
/// level from its TileJSON); None if it could not be
pub type SharedStyle = Arc<OnceLock<Option<LoadedStyle>>>;

/// The layer: its style given to the engine once loaded
pub struct Buildings {
    id: u32,
    style: SharedStyle,
    /// The style given to the engine (its tasks wait for it)
    styled: bool,
    /// Tiles on their way at the last update, or the style still loading
    loading: bool,
}

impl Buildings {
    /// The layer on `engine`, its style and tiles fetched through `http`, `wake` called once the style or a tile is
    /// ready
    pub fn new(
        engine: &mut impl MapTarget,
        http: &Arc<Shared>,
        style: &SharedStyle,
        wake: &Wake,
    ) -> Result<Self, String> {
        let id = engine.add_vector_tiles()?;
        let fetch = http.clone();
        let threads = Threads::new(
            THREADS,
            "isard buildings",
            TaskStyle::read,
            move |input: &[u8], style: &TaskStyle| prepare_tile(&fetch, style, input),
            wake,
        )
        .map_err(|e| e.to_string())?;

        // One extrusion layer from its first zoom
        engine.set_vector_style_layers(
            id,
            &format!(r#"[{{"id":"buildings","type":"fill-extrusion","minzoom":{MIN_ZOOM},"maxzoom":{LAST_ZOOM}}}]"#),
            &[],
        )?;
        engine.set_vector_tile_tasks(id, Box::new(threads));
        engine.set_vector_tile_loading(id, SOURCE_MIN_ZOOM, OVERZOOM_LEVEL, f64::INFINITY);

        // The style loaded away from the window's thread, given to the engine at the first update after
        let (http, loaded, wake) = (http.clone(), style.clone(), wake.clone());

        std::thread::Builder::new()
            .name("isard buildings' style".to_owned())
            .spawn(move || {
                loaded_style(&http, &loaded);
                wake();
            })
            .map_err(|e| e.to_string())?;

        Ok(Self {
            id,
            style: style.clone(),
            styled: false,
            loading: true,
        })
    }

    /// Once a frame, before it is drawn: the style given to the engine once loaded (its `fill-extrusion` layers, its
    /// source). Whether tiles are still on their way
    pub fn update(&mut self, engine: &mut impl MapTarget) -> bool {
        if !self.styled
            && let Some(loaded) = self.style.get()
        {
            self.styled = true;
            if let Some(loaded) = loaded {
                engine.set_vector_tile_style(
                    self.id,
                    &extrusion_layers(&loaded.style),
                    (&loaded.tiles, loaded.max_zoom),
                    RoofMode::Data,
                );
            }
        }
        self.loading = self.style.get().is_none() || engine.vector_tiles_loading();

        self.loading
    }

    /// Whether tiles were on their way at the last update
    pub fn waiting(&self) -> bool {
        self.loading
    }
}

/// The style loaded (once), its failure said once
pub fn loaded_style<'a>(http: &Shared, style: &'a OnceLock<Option<LoadedStyle>>) -> Option<&'a LoadedStyle> {
    style
        .get_or_init(|| {
            block_on(load_style(http, &NoArchives, StyleInput::Url(STYLE)))
                .inspect_err(|error| isard_wgpu::host::warn(&format!("buildings: {STYLE}: {error}")))
                .ok()
        })
        .as_ref()
}

/// The JSON of the style's `fill-extrusion` layers: the buildings' sublayer
fn extrusion_layers(style: &Json) -> String {
    let layers: Vec<String> = style
        .get("layers")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter(|layer| layer.get("type").and_then(Json::as_str) == Some("fill-extrusion"))
        .map(Json::to_string)
        .collect();

    format!("[{}]", layers.join(","))
}

/// The task of a tile (`input`, `task::VectorTileTask`): its source tile downloaded (`vector_tiles::download`, as the
/// workers do; none there: its backgrounds alone), then prepared and packed (`task::run`); an error if it could not be
/// downloaded or read: the engine asks for it again later
fn prepare_tile(http: &Shared, style: &TaskStyle, input: &[u8]) -> isard_system::Output {
    let task = VectorTileTask::from_bytes(input)?;
    let url = style.source_url(&task);
    let body = block_on(download(http, &Thread, &url, Priority::Auto))
        .map_err(|e| format!("{url}: {e}"))?
        .unwrap_or_default();
    let (packed, _) = run((style, task.version), &task, &body, &[])?;

    Ok(packed.into())
}
