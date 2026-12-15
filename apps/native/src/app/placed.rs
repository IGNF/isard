//! The things the application places in its basemap's tiles around the view, as a page writes
//! `map.vectorTiles({ style }).trees()`, `.lamps()`, `.furniture()`: built-in models (`placed::models::BuiltInModel`)
//! in model layers, filled by the engine's layer of placed things (`isard_layers::city::placed::layer`, one
//! implementation for the page and the application). Its tasks run on threads here where the page runs them on its
//! basemap workers: the source tile downloaded, read (`mvt::decode`) and placed on (`placed::layer::run`).

use super::network::{Shared, Wake};
use super::target::MapTarget;
use super::vectors::SharedStyle;
use isard_layers::city::models::Glow;
use isard_layers::city::placed::layer::{self, PlacingTask};
use isard_layers::city::placed::models::LAMP_HEAD;
use isard_layers::city::placed::trees;
use isard_layers::maplibre_style::Style;
use isard_layers::maplibre_style::color::parse_css_color;
use isard_layers::maplibre_style::json::Json;
use isard_layers::maplibre_style::load::LoadedStyle;
use isard_layers::vector_tiles::mvt;
use isard_layers::vector_tiles::rules::is_street;
use isard_layers::xyz::download::download_or_read;
use isard_system::Priority;
use isard_system::native::threads::Threads;
use isard_system::native::{Thread, block_on};
use std::sync::Arc;

/// Tiles placed on at the same time, per kind of things
const THREADS: usize = 2;

/// The street lamps' light at night, as the SDK's `lamps()` lights them (a warm white)
const LAMP_LIGHT: &str = "#ffd9a0";

/// A kind of things placed (`--trees`, `--lamps`, `--furniture`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Things {
    /// Trees in the woods, forests and parks
    Trees,
    /// Street lamps along the streets, lit at night
    Lamps,
    /// Bus shelters, bins, postboxes, fountains, bicycle racks and benches where the tiles say
    Furniture,
}

impl Things {
    /// Its built-in models, the full ones then the simplified ones far away, and the glow of their heads at night
    fn models(self) -> (&'static [&'static str], Option<Glow>) {
        match self {
            Self::Trees => (&["broadleaved", "conifer", "broadleaved-far", "conifer-far"], None),
            Self::Lamps => {
                let [r, g, b, _] = parse_css_color(LAMP_LIGHT).map_or([1.0; 4], |c| c.0);
                let glow = Glow {
                    from: LAMP_HEAD as f32,
                    color: [r as f32, g as f32, b as f32],
                };

                (&["lamp"], Some(glow))
            }
            Self::Furniture => (&["shelter", "bin", "postbox", "fountain", "rack", "bench"], None),
        }
    }

    /// Whether the things are placed on a style layer, as the SDK's defaults choose them
    fn placed_on(self, layer: &Json) -> bool {
        let text = |key| layer.get(key).and_then(Json::as_str).unwrap_or("");
        let (kind, id) = (text("type"), text("id"));

        match self {
            Self::Trees => kind == "fill" && trees::is_woodland(kind, text("source-layer"), id),
            Self::Lamps => kind == "line" && is_street(id),
            Self::Furniture => false,
        }
    }

    /// The options of the engine's layer (`PlacedOptions::parse`) over the style layers `placed_on`, the SDK's
    /// defaults (`cartography/vectortiles/models.ts`), its tiles of level `level`
    fn options(self, placed_on: &[&Json], level: u8) -> String {
        match self {
            Self::Trees => {
                let spacing: Vec<String> = placed_on
                    .iter()
                    .map(|l| {
                        let text = |key| l.get(key).and_then(Json::as_str).unwrap_or("");

                        trees::default_spacing(text("source-layer"), text("id")).to_string()
                    })
                    .collect();

                format!(
                    r#"{{"trees":{{"spacing":[{}],"max":30000}},"far":{{"density":4,"instances":3}},"near":[350,16],"minZoom":15,"maxTiles":9,"maxInstances":25000,"models":2,"level":{level}}}"#,
                    spacing.join(",")
                )
            }
            Self::Lamps => format!(
                r#"{{"lamps":{{"spacing":30,"max":20000}},"near":[250,17],"minZoom":16,"maxTiles":9,"maxInstances":15000,"models":1,"level":{level}}}"#
            ),
            Self::Furniture => format!(
                r#"{{"furniture":{{"max":20000}},"near":[160,17],"minZoom":16.5,"maxTiles":9,"maxInstances":12000,"models":6,"level":{level}}}"#
            ),
        }
    }
}

/// The kinds of things asked for, given to the engine once the basemap's style is loaded
pub struct PlacedThings {
    kinds: Vec<Things>,
    http: Arc<Shared>,
    style: SharedStyle,
    wake: Wake,
}

impl PlacedThings {
    /// The things of `kinds`, placed in the tiles of the style `style` loads, fetched through `http`
    pub fn new(kinds: &[Things], http: &Arc<Shared>, style: &SharedStyle, wake: &Wake) -> Self {
        Self {
            kinds: kinds.to_vec(),
            http: http.clone(),
            style: style.clone(),
            wake: wake.clone(),
        }
    }

    /// Once a frame, before it is drawn: once the style is loaded, the model layers and the engine's layers of placed
    /// things made, then nothing more
    pub fn update(&mut self, engine: &mut impl MapTarget) {
        if self.kinds.is_empty() {
            return;
        }
        let Some(loaded) = self.style.get() else {
            return;
        };

        for kind in std::mem::take(&mut self.kinds) {
            if let Some(loaded) = loaded.as_ref()
                && let Err(error) = self.add(engine, kind, loaded)
            {
                eprintln!("isard-native: the {kind:?}: {error}");
            }
        }
    }

    /// The model layers of `kind` and the engine's layer filling them, its tasks on threads
    fn add(&self, engine: &mut impl MapTarget, kind: Things, loaded: &LoadedStyle) -> Result<(), String> {
        let layers = loaded
            .style
            .get("layers")
            .and_then(Json::as_array)
            .map_or(&[][..], Vec::as_slice);
        let placed_on: Vec<&Json> = layers.iter().filter(|l| kind.placed_on(l)).collect();
        let listed: Vec<String> = placed_on.iter().map(ToString::to_string).collect();
        let style = Style::parse(&format!("[{}]", listed.join(","))).map_err(|e| e.to_string())?;
        let source_layers: Vec<String> = placed_on
            .iter()
            .filter_map(|l| l.get("source-layer").and_then(Json::as_str).map(str::to_owned))
            .collect();
        let task = PlaceTask {
            http: self.http.clone(),
            tiles: loaded.tiles.clone(),
            style,
            source_layers,
        };
        let threads = Threads::new(
            THREADS,
            "isard placed things",
            |_| Ok(()),
            move |input: &[u8], ()| block_on(task.run(input)),
            &self.wake,
        )
        .map_err(|e| e.to_string())?;
        let (names, glow) = kind.models();
        let models = names
            .iter()
            .map(|name| engine.add_built_in_models(name, glow))
            .collect();

        engine.add_placed(models, &kind.options(&placed_on, loaded.max_zoom), Box::new(threads))
    }
}

/// What a thread needs to run a task: where the source tiles are, the style layers things are placed on and their
/// source layers
struct PlaceTask {
    http: Arc<Shared>,
    /// The URL template of the source's tiles
    tiles: String,
    style: Style,
    source_layers: Vec<String>,
}

impl PlaceTask {
    /// The things placed in the tile of the task `input` (`PlacingTask::to_bytes`), as the engine takes them
    /// (`placed::layer::to_words`); nothing in a tile the source does not have
    async fn run(&self, input: &[u8]) -> isard_system::Output {
        let task = PlacingTask::from_bytes(input)?;
        let tile = task.tile;
        let url = self
            .tiles
            .replace("{z}", &tile.z.to_string())
            .replace("{x}", &tile.x.to_string())
            .replace("{y}", &tile.y.to_string());
        let body = download_or_read(&*self.http, &Thread, &url, Priority::Auto)
            .await
            .map_err(|e| format!("{url}: {e}"))?;
        let Some(body) = body else {
            return Ok(Box::default());
        };
        let wanted = |name: &str| match task.source_layers() {
            Some(own) => own.contains(&name),
            None => self.source_layers.iter().any(|l| l == name),
        };
        let layers = mvt::decode(body.as_ref(), wanted).map_err(|e| format!("{url}: {e}"))?;
        let placed = layer::run(&task, &layers, Some(&self.style))?;

        Ok(layer::to_words(&placed))
    }
}
