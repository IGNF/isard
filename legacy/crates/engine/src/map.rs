//! A map's layers as the engine holds them, without a GPU: each with its id in its drawing order, the raster sources
//! (the ground, composited over the relief) and the layers drawn over it (`Slot`), and what they hold kept within the
//! map's budgets (the tiles on the GPU, those kept decoded on the CPU). The backend's layer type is `L` (wgpu's `Layer`
//! trait objects, a native host's `dyn Layer`s), what it draws with a raster source besides its tiles `C`.

use crate::vector_masks::is_vector_mask;
use isard_graphic_engine::renderer::draping::{MaskPages, Overlaid};
use isard_graphic_engine::renderer::frame::LayerFrame;
use isard_graphic_engine::renderer::ground::{GroundSource, Look, tiles_drawn};
use isard_graphic_engine::renderer::pages::{SourcePages, Tile};
use isard_graphic_engine::streaming::budgets::Unloadable;
use isard_graphic_engine::streaming::budgets::{LoadingProfile, MEMORY_BUDGET, tiles_budget};
use isard_layers::relief::presets::TerrainOptions;
use isard_layers::xyz::host::RasterHost;
use isard_layers::xyz::layer::RasterLayer;
use isard_map::camera::View;
use isard_map::camera::tiles::{ReliefTops, TileId};
use isard_map::ground::kept::KeptAltitudes;
use isard_map::ground::tiles::ground_view;
use isard_map::map::layer::Layer;
use isard_map::map::update::FrameLoading;
use isard_map::navigation::Navigation;
use isard_rhi::memory::Gpu;
use std::collections::HashMap;
use std::rc::Rc;

/// A map without a GPU: its camera, its layers and its relief, its frames counted, how its tiles load and what they
/// may hold. A backend's engine holds one and draws it
pub struct Map<L: ?Sized, H: RasterHost, C> {
    /// The camera's state
    pub nav: Navigation,
    /// Its layers in their drawing order
    pub layers: Layers<L, H, C>,
    /// The relief: its elevation source and vertical exaggeration; None on flat ground
    pub terrain: Option<(RasterLayer<H, C>, f32)>,
    /// The ground of the frame: the raster sources' groups drawn over the relief, the relief alone
    /// (`isard_graphic_engine::renderer::ground`), drawn by the backend from its lists
    pub ground: isard_graphic_engine::renderer::ground::Ground,
    /// The tiles of the ground drawn alone (no raster layer under the others), streamed by the view
    pub ground_tiles: isard_map::ground::tiles::GroundTiles,
    /// The frames drawn
    pub frame: u64,
    /// How its tiles load and show
    pub loading: LoadingProfile,
    /// When the frame's uploads to the GPU stop (ms, `host::now`'s clock): one budget for every layer of the frame
    /// (`start_uploads`), each still uploading one tile past it so that none stops loading
    pub uploads_until: f64,
    /// The map's time (ms since 1970, the page's clock) the model layers stand at (`set_map_time`)
    pub time: f64,
    /// The GPU memory its tiles and pools may hold (bytes, `setMemoryBudget`)
    pub memory_budget: usize,
    /// What its layers' tiles held on the GPU after the last frame (bytes)
    pub tiles_held: usize,
    /// Tiles were still loading at the last frame
    pub tiles_loading: bool,
    /// The glyph and icon atlases its symbol layers and patterns read (`Atlases::add_glyphs`, `IconAtlas::add`)
    pub atlases: isard_graphic_engine::renderer::glyph_atlas::Atlases,
    /// The images of its vector basemaps' sprites, cut into the icon atlas on first use (`add_sprite`)
    pub sprites: isard_layers::maplibre_style::sprites::Sprites,
    /// The glyph ranges its GeoJSON symbol layers' texts are shaped with, as its host fetched them
    /// (`isard_layers::labels::features`)
    pub fonts: isard_layers::labels::tile::Fonts,
    /// The streaming of its vector tile layers' tiles, by layer id (`set_vector_tile_loading`)
    pub vector_tiles: std::collections::BTreeMap<u32, crate::vector_tiles::VectorTileStream>,
    /// The vector tiles come from their tasks (layer, node), waiting for their upload, the first come first
    /// (`upload_next_vector_tile`, the frame's upload step)
    pub arrived_vector_tiles: std::collections::VecDeque<(u32, u32, crate::api::ArrivedTile)>,
    /// Where each vector tile layer's tiles are prepared (the page's workers, native threads) and their style
    pub vector_tasks: std::collections::BTreeMap<u32, isard_layers::vector_tiles::layer::VectorTileTasks>,
    /// The labels of the vector tile layers that have some, by layer id: the symbol layer they show in, each tile's
    /// labels placed in the atlases (`set_vector_tile_labels`, `show_vector_tile_labels`)
    pub vector_labels: std::collections::BTreeMap<u32, crate::vector_tiles::VectorTileLabels>,
    /// The tiles' labels of the engine this one replaces, by the labels' style (`take_tile_labels`): a layer of the same
    /// labels takes them (`set_vector_tile_layer`)
    pub moved_labels: Vec<(String, isard_layers::labels::layer::TiledLabels)>,
    /// Where its model layers' files are loaded (the page's decoding workers, native threads), by layer id
    pub model_files: isard_layers::city::models::file::ModelFiles,
    /// The things placed in vector tiles around the view (trees, lamps, furniture), by the first of the model layers
    /// they fill (all of them, in the order of `PlacedOptions::model_layers`)
    pub placed: std::collections::BTreeMap<u32, (Vec<u32>, isard_layers::city::placed::layer::PlacedLayer)>,
    /// The WFS followed as the camera moves (`followWfs`), by id (`add_follow`)
    pub follows: std::collections::BTreeMap<u32, isard_layers::feature_layers::follow::Follow>,
    /// Where its 3D Tiles layers' contents are downloaded and decoded (`set_tiles3d_tasks`), shared by those layers
    pub tiles3d_tasks: std::rc::Rc<std::cell::RefCell<isard_system::HostedTasks>>,
    /// Where its point clouds' contents are downloaded and decoded (`set_point_cloud_tasks`), shared by those layers
    pub point_cloud_tasks: std::rc::Rc<std::cell::RefCell<isard_system::HostedTasks>>,
    /// Where its street wind layers' squares are solved (`isard_layers::fields::step`), shared by those layers
    pub street_wind_tasks: isard_system::HostedTasks,
    /// The volume cutting the 3D layers (`set_clip_volume`), None: nothing cut
    pub clip_volume: Option<isard_analysis::visibility::clip::PlacedVolume>,
    /// The lines of sight drawn (`map.addLineOfSight`)
    pub sights: isard_analysis::visibility::sight::drawn::SightLines,
    /// What can be seen from points (`setViewshed`), the same for every backend
    pub viewshed: isard_analysis::visibility::viewshed::drawn::Viewshed,
}

/// A CSS color's red, green and blue (0 to 1) as the analyses take them (`isard-analysis` does not know the layers'
/// styles: the engine gives it their reader); None when `css` is not a color
fn css_rgb(css: &str) -> Option<[f32; 3]> {
    let isard_layers::maplibre_style::color::Color([red, green, blue, _]) =
        isard_layers::maplibre_style::color::parse_css_color(css)?;

    Some([red as f32, green as f32, blue as f32])
}

/// The relief's altitude under a point as the camera reads it (`isard_map::ground::Ground`), from a map's `terrain`:
/// a function of the field alone, so that the camera's state (`nav`) stays free to move by it
#[must_use]
pub fn relief_ground<H: RasterHost, C>(
    terrain: &Option<(RasterLayer<H, C>, f32)>,
) -> isard_layers::relief::Exaggerated<'_> {
    isard_layers::relief::Exaggerated {
        altitudes: terrain.as_ref().and_then(|(source, _)| source.kept_altitudes()),
        exaggeration: terrain.as_ref().map_or(1.0, |(_, exaggeration)| *exaggeration),
    }
}

/// The camera before a frame (`Navigation::follow`), for the page and the native app alike: the application's pitch
/// and zoom given back, the relief's tops made again as finer relief comes in (`KeptAltitudes::tops`, times its
/// exaggeration), the center down to the relief, the eye kept clear of it and of what the `probes` measure
pub fn follow_camera<H: RasterHost, C>(
    nav: &mut Navigation,
    terrain: &Option<(RasterLayer<H, C>, f32)>,
    probes: &mut dyn isard_map::navigation::Probes,
) {
    let tops = || {
        terrain
            .as_ref()
            .and_then(|(source, exaggeration)| Some(source.kept_altitudes()?.tops(*exaggeration)))
            .unwrap_or_default()
    };
    let relief = terrain
        .as_ref()
        .map(|(source, _)| (source.generation(), &tops as &dyn Fn() -> _));

    nav.follow(&relief_ground(terrain), probes, relief);
}

/// The relief as the layers read it for a frame (`isard_graphic_engine::renderer::frame::Relief`), from the map's
/// relief `source` and its `exaggeration`: its pages, its exaggeration, its altitudes kept on the CPU
#[must_use]
pub fn frame_relief<H: RasterHost, C>(
    source: &RasterLayer<H, C>,
    exaggeration: f32,
) -> Option<isard_graphic_engine::renderer::frame::Relief<'_, isard_map::ground::kept::KeptAltitudes>> {
    Some(isard_graphic_engine::renderer::frame::Relief {
        pages: source.pages(),
        exaggeration,
        altitudes: source.kept_altitudes()?,
    })
}

impl<L: ?Sized, H: RasterHost, C> Default for Map<L, H, C> {
    /// Over Paris, no layer, flat, its ground recorded but not drawn (no grid: a backend gives its own), everything
    /// loading at once, the default budgets
    fn default() -> Self {
        Self {
            nav: Navigation::default(),
            layers: Layers::default(),
            terrain: None,
            ground: isard_graphic_engine::renderer::ground::Ground::default(),
            ground_tiles: isard_map::ground::tiles::GroundTiles::default(),
            frame: 0,
            loading: LoadingProfile::IMMEDIATE,
            uploads_until: 0.0,
            time: 0.0,
            memory_budget: MEMORY_BUDGET,
            tiles_held: 0,
            clip_volume: None,
            sights: isard_analysis::visibility::sight::drawn::SightLines::default(),
            viewshed: isard_analysis::visibility::viewshed::drawn::Viewshed::default(),
            tiles_loading: false,
            atlases: isard_graphic_engine::renderer::glyph_atlas::Atlases::default(),
            sprites: isard_layers::maplibre_style::sprites::Sprites::default(),
            fonts: isard_layers::labels::tile::Fonts::default(),
            vector_tiles: std::collections::BTreeMap::new(),
            arrived_vector_tiles: std::collections::VecDeque::new(),
            vector_tasks: std::collections::BTreeMap::new(),
            vector_labels: std::collections::BTreeMap::new(),
            moved_labels: Vec::new(),
            model_files: isard_layers::city::models::file::ModelFiles::default(),
            placed: std::collections::BTreeMap::new(),
            follows: std::collections::BTreeMap::new(),
            tiles3d_tasks: std::rc::Rc::default(),
            point_cloud_tasks: std::rc::Rc::default(),
            street_wind_tasks: isard_system::HostedTasks::default(),
        }
    }
}

impl<L: Layer + ?Sized, H: RasterHost, C> Map<L, H, C> {
    /// Things placed as `options` says (`PlacedOptions::parse`) into the model layers `models`, their tasks run by
    /// `host`
    ///
    /// # Errors
    ///
    /// The options are not a placed layer's, or not as many model layers as they say
    pub fn add_placed(
        &mut self,
        models: Vec<u32>,
        options: &str,
        host: Box<dyn isard_system::Tasks>,
    ) -> Result<(), String> {
        use isard_layers::city::placed::layer::{PlacedLayer, PlacedOptions};

        let options = PlacedOptions::parse(options)?;

        if models.len() != options.model_layers() {
            return Err(format!(
                "{} model layers for placed things that fill {}",
                models.len(),
                options.model_layers()
            ));
        }
        self.placed.insert(models[0], (models, PlacedLayer::new(options, host)));
        Ok(())
    }

    /// The frame's part of the placed things: each layer's tiles followed around the camera's view, the instances it
    /// chose again for each of its model layers (by id) when they change; a layer whose first model layer was removed
    /// removed with it, its tasks cancelled
    pub fn choose_placed(&mut self) -> Vec<(u32, Vec<isard_layers::city::models::Instance>)> {
        let camera = &self.nav.camera;
        let bounds = camera.view_bounds();
        let layers = &self.layers;
        let mut chosen = Vec::new();

        self.placed.retain(|_, (models, layer)| {
            let kept = layers.iter().any(|(id, _)| *id == models[0]);

            if !kept {
                layer.cancel_all();
            } else if let Some(instances) = layer.frame(camera, bounds) {
                chosen.extend(models.iter().copied().zip(instances));
            }
            kept
        });
        chosen
    }

    /// What its layers loading their own tiles read besides the frame (`Layer::update`): its frame, the camera's
    /// motion (`moving`), how its tiles load, its budgets; `flight` and `relief_tops` are its camera's
    /// (`Navigation::preload_view`, `Navigation::relief_tops`), lent by the caller so that the map stays free to
    /// change while its layers update
    #[must_use]
    pub fn frame_loading<'a>(
        &self,
        moving: bool,
        flight: Option<(u64, &'a View)>,
        relief_tops: &'a ReliefTops,
    ) -> FrameLoading<'a> {
        FrameLoading {
            number: self.frame,
            moving,
            flight,
            loading: self.loading,
            memory: isard_graphic_engine::streaming::budgets::Memory {
                held: self.tiles_held,
                budget: self.tiles_budget(),
            },
            uploads_until: self.uploads_until,
            relief_tops,
        }
    }

    /// Opens the frame's time for its uploads to the GPU: `LoadingProfile::upload_budget_ms` from now, shared by every
    /// layer (`uploads_until`)
    pub fn start_uploads(&mut self) {
        self.uploads_until = H::now() + self.loading.upload_budget_ms;
    }

    /// The GPU memory its layers' tiles may hold: its budget less what the raster pools take (`Layers::tiles_budget`)
    #[must_use]
    pub fn tiles_budget(&self) -> usize {
        self.layers
            .tiles_budget(self.memory_budget, self.terrain.as_ref().map(|(source, _)| source))
    }

    /// Past their budget, unloads the tiles drawn least recently (`isard_map::map::update::keep_to_budget`)
    pub fn keep_to_budgets(&mut self) {
        let budget = self.tiles_budget();

        self.tiles_held = isard_map::map::update::keep_to_budget(&mut self.layers, self.frame, budget);
    }
}

/// A layer of the map
pub enum Slot<L: ?Sized, H: RasterHost, C> {
    /// The ground: consecutive raster layers are composited in one pass over the relief
    Raster(Box<RasterLayer<H, C>>),
    /// Drawn over the ground
    Layer(Box<L>),
}

/// The map's layers in their drawing order, kept by the map (`isard_map::map::layers`), each a raster source or a
/// layer drawn over the ground
pub type Layers<L, H, C> = isard_map::map::layers::Layers<Slot<L, H, C>>;

/// What the map asks of its layers whichever they are (`isard_map::map::update`, `Layers::remove`): a layer drawn
/// over the ground lets go of what it held of a layer removed, and tells the tiles it holds; a raster source holds its
/// pool, counted apart (`tiles_budget`)
impl<L: Layer + ?Sized, H: RasterHost, C> Layer for Slot<L, H, C> {
    fn forget(&mut self, id: u32) {
        if let Self::Layer(layer) = self {
            layer.forget(id);
        }
    }

    fn held(&self) -> usize {
        match self {
            Self::Layer(layer) => layer.held(),
            Self::Raster(_) => 0,
        }
    }

    fn unloadable(&self, frame: u64, layer: usize, out: &mut Vec<Unloadable<(usize, usize)>>) {
        if let Self::Layer(held) = self {
            held.unloadable(frame, layer, out);
        }
    }

    fn unload(&mut self, tile: usize) {
        if let Self::Layer(layer) = self {
            layer.unload(tile);
        }
    }
}

/// What the engine reads of its layers besides their order: the raster sources, the scene's layers, the tiles they
/// hold within the map's budgets
pub trait LayerSlots<L: ?Sized, H: RasterHost, C> {
    /// The raster source of this id
    fn raster(&self, id: u32) -> Option<&RasterLayer<H, C>>;

    /// The raster source of this id
    fn raster_mut(&mut self, id: u32) -> Option<&mut RasterLayer<H, C>>;

    /// The GPU memory the tiles of the layers may hold: the map's `budget` (bytes) less what the raster pools take
    /// (theirs and the relief's `terrain`; `budgets::tiles_budget`)
    fn tiles_budget(&self, budget: usize, terrain: Option<&RasterLayer<H, C>>) -> usize;

    /// The scene's layer of this id if it is a `T` (`Layer::scene_mut`: the backend's layer being it or wrapping it)
    fn scene_layer_mut<T: 'static>(&mut self, id: u32) -> Option<&mut T>;

    /// The scene's layer of this id if it is a `T`, to read
    fn scene_layer<T: 'static>(&self, id: u32) -> Option<&T>;

    /// The scene's layers with their ids, in their drawing order, to change
    fn scene_layers_mut(&mut self) -> impl DoubleEndedIterator<Item = (u32, &mut dyn std::any::Any)>;

    /// Its layers of labels with their ids, from the top down (`isard_layers::labels::placing`)
    fn symbol_layers_mut(&mut self) -> Vec<(u32, &mut isard_layers::labels::layer::SymbolLayer)> {
        self.scene_layers_mut()
            .rev()
            .filter_map(|(id, layer)| Some((id, layer.downcast_mut()?)))
            .collect()
    }

    /// The layers drawn over the ground
    fn layers<'a>(&'a self) -> impl Iterator<Item = &'a L>
    where
        L: 'a;
}

impl<L: Layer + ?Sized, H: RasterHost, C> LayerSlots<L, H, C> for Layers<L, H, C> {
    fn raster(&self, id: u32) -> Option<&RasterLayer<H, C>> {
        match self.iter().find(|(i, _)| *i == id) {
            Some((_, Slot::Raster(source))) => Some(source),
            _ => None,
        }
    }

    fn raster_mut(&mut self, id: u32) -> Option<&mut RasterLayer<H, C>> {
        match self.iter_mut().find(|(i, _)| *i == id) {
            Some((_, Slot::Raster(source))) => Some(source),
            _ => None,
        }
    }

    fn tiles_budget(&self, budget: usize, terrain: Option<&RasterLayer<H, C>>) -> usize {
        let pools: usize = self
            .iter()
            .filter_map(|(_, slot)| match slot {
                Slot::Raster(source) => Some(source.pool_bytes()),
                Slot::Layer(_) => None,
            })
            .chain(terrain.map(RasterLayer::pool_bytes))
            .sum();

        tiles_budget(budget, pools)
    }

    fn scene_layer_mut<T: 'static>(&mut self, id: u32) -> Option<&mut T> {
        let Some((_, Slot::Layer(layer))) = self.iter_mut().find(|(i, _)| *i == id) else {
            return None;
        };

        layer.scene_mut()?.downcast_mut()
    }

    fn scene_layer<T: 'static>(&self, id: u32) -> Option<&T> {
        let Some((_, Slot::Layer(layer))) = self.iter().find(|(i, _)| *i == id) else {
            return None;
        };

        layer.scene()?.downcast_ref()
    }

    fn scene_layers_mut(&mut self) -> impl DoubleEndedIterator<Item = (u32, &mut dyn std::any::Any)> {
        self.iter_mut().filter_map(|(id, slot)| match slot {
            Slot::Layer(layer) => Some((id, layer.scene_mut()?)),
            Slot::Raster(_) => None,
        })
    }

    fn layers<'a>(&'a self) -> impl Iterator<Item = &'a L>
    where
        L: 'a,
    {
        self.iter().filter_map(|(_, slot)| match slot {
            Slot::Layer(layer) => Some(layer.as_ref()),
            Slot::Raster(_) => None,
        })
    }
}

/// What a frame gives the map preparing it: the frame its relief and its raster layers update in (its view, its time,
/// the GPU's memory; neither relief nor drape in it, `LayerFrame::of_view`), and what the map tells its layers
/// besides (`Map::frame_loading`)
#[derive(Clone, Copy)]
pub struct FrameInputs<'a> {
    /// The frame of the relief and the raster layers
    pub frame: &'a LayerFrame<'a, View, KeptAltitudes>,
    /// The map's budgets, the camera's motion, the relief's tops
    pub loading: &'a FrameLoading<'a>,
}

/// A step of a frame's draw, in the layers' order: a group of raster layers (or the relief alone), by its draw in the
/// map's ground; a layer, by its place among the layers
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// A group of raster layers (or the ground alone), by its draw in the map's ground (`Ground::list`)
    Rasters(usize),
    /// A layer, by its place in the layers
    Layer(usize),
}

/// What a frame's preparation asks of the backend's engine: the labels placed, a layer prepared (the backend's layer
/// type, with what the backend gives it), a raster source's own part (wgpu: its polar caps), the canvas's columns of
/// a layer of the swipe. Each is given the map as it stands (its layers set aside while they are prepared)
pub trait FrameHooks<L: ?Sized, H: RasterHost, C> {
    /// Asks the host for a frame: pages or masks left for the next one
    fn redraw(&self);

    /// Places the labels before the layers are prepared, from the top layer down
    fn place_labels(&mut self, map: &Map<L, H, C>, layers: &mut Layers<L, H, C>);

    /// Prepares layer `layer` for the frame, the pages of the raster draped on it given; whether its content still loads
    fn prepare_layer(&mut self, map: &Map<L, H, C>, layer: &mut L, drape: Option<SourcePages<'_>>) -> bool;

    /// What the backend prepares of a raster source besides its tiles, before them
    fn prepare_source(&mut self, _source: &mut RasterLayer<H, C>) {}

    /// The canvas's columns raster layer `id` shows in (a side of the swipe); `UNCLIPPED` for the whole canvas
    fn columns(&self, _id: u32) -> [f32; 2] {
        isard_layers::xyz::layer::UNCLIPPED
    }

    /// The fog of the atmosphere over the ground at `view`: its color and range; none without an atmosphere
    fn fog(&self, _view: &isard_map::camera::View) -> Option<([f32; 3], [f32; 2])> {
        None
    }
}

impl<L: Layer + ?Sized, H: RasterHost, C> Map<L, H, C> {
    /// The relief under the raster layers (`map.setTerrain`), from its JSON (`TerrainOptions::from_json`: `true`, a
    /// model's name, the options with their exaggeration); none, or `false`, turns it off. Some of its sources are
    /// read by the application's `loaders` and the grids of its COGs (`cogs`), by the index its options give them. When only the exaggeration changes, the
    /// relief in place keeps its tiles. `redraw` asks the host for a frame as its tiles arrive. Its credits returned. The one setting of the relief, for the page's engine and
    /// the native application
    ///
    /// # Errors
    ///
    /// Not the JSON of a relief, or a relief that cannot be (`presets::resolve`)
    pub fn set_terrain(
        &mut self,
        memory: &dyn Gpu,
        terrain: Option<&str>,
        loaders: Vec<H::TileLoader>,
        cogs: Vec<std::rc::Rc<isard_layers::xyz::file_grid::FileGrid<H>>>,
        redraw: Rc<dyn Fn()>,
    ) -> Result<Vec<String>, String> {
        let given = match terrain {
            Some(json) => TerrainOptions::from_json(json).map_err(|e| format!("isard: {e}"))?,
            None => None,
        };
        let Some(mut options) = given else {
            self.terrain = None;
            return Ok(Vec::new());
        };
        // The exaggeration is the map's: the same relief more or less exaggerated keeps its tiles
        let exaggeration = options.exaggeration.take().unwrap_or(1.0).max(0.0) as f32;
        let body = self.nav.camera.body;

        match &mut self.terrain {
            Some((source, current)) if source.is_relief(&options, &body, &loaders) => *current = exaggeration,
            _ => {
                self.terrain = Some((
                    RasterLayer::relief(memory, options, body, loaders.into(), cogs.into(), redraw)?,
                    exaggeration,
                ));
            }
        }

        Ok(self
            .terrain
            .as_ref()
            .map_or_else(Vec::new, |(source, _)| source.credits().to_vec()))
    }

    /// Cuts the 3D layers by `volume` (`map.setClipVolume`'s object, for the page and the native app alike), placed
    /// on the camera's body; None: the layers whole again
    pub fn set_clip_volume(&mut self, volume: Option<&isard_analysis::visibility::clip::ClipVolume>) {
        let radius = self.nav.camera.body.radius;

        self.clip_volume = volume.map(|volume| volume.placed(radius, css_rgb));
    }

    /// Draws the lines of sight of `json` (`map.addLineOfSight`'s options, a list; for the page and the native app
    /// alike), an empty list taking the drawn lines off
    ///
    /// # Errors
    ///
    /// When `json` is not a list of lines of sight (`sight::lines_from_json`)
    pub fn set_sight_lines(&mut self, json: &str) -> Result<(), String> {
        self.sights
            .set(isard_analysis::visibility::sight::lines_from_json(json, css_rgb)?);

        Ok(())
    }

    /// Shows what can be seen from points from now on (`map.setViewshed`: one observer or a list of them, as JSON),
    /// None or an empty list taking the viewshed off; the same on every backend
    ///
    /// # Errors
    ///
    /// When `json` is not observers (`Settings::from_json`): the viewshed is left as it was
    pub fn set_viewshed(&mut self, json: Option<&str>) -> Result<(), String> {
        let settings = json
            .map(|json| isard_analysis::visibility::viewshed::Settings::from_json(json, css_rgb))
            .transpose()?;

        self.viewshed.set(settings);

        Ok(())
    }

    /// The clipping volume in `view`'s local frame, on the relief under its foot when it stands on the ground;
    /// `NO_CLIP` without one
    #[must_use]
    pub fn clip_in(&self, view: &isard_map::camera::View) -> isard_graphic_engine::renderer::view::Clip {
        let Some(volume) = &self.clip_volume else {
            return isard_graphic_engine::renderer::view::NO_CLIP;
        };
        let ground = if volume.ground {
            self.elevation_at(volume.foot.x, volume.foot.y).unwrap_or(0.0)
        } else {
            0.0
        };

        volume.in_view(view, ground)
    }

    /// The relief's altitude at a position (`map.elevationAt`; metres, exaggeration included), from the copy of its
    /// tiles kept on the CPU (as coarse as the tiles loaded there); none without relief or where none is loaded
    #[must_use]
    pub fn elevation_at(&self, lon: f64, lat: f64) -> Option<f64> {
        if !lon.is_finite() || !lat.is_finite() {
            return None;
        }

        self.relief_at(isard_geodesy::crs::mercator(lon, lat))
    }

    /// The relief's altitude at a Mercator point (metres, exaggeration included), from the copy of its tiles kept on
    /// the CPU; None without relief or before its tiles
    #[must_use]
    pub fn relief_at(&self, m: glam::DVec2) -> Option<f64> {
        isard_map::ground::Ground::relief_at(&relief_ground(&self.terrain), m)
    }

    /// The ground's clock of a frame at `now` (ms): its number, the tiles' fade
    #[must_use]
    pub fn clock(&self, now: f64) -> isard_graphic_engine::renderer::ground::Clock {
        isard_graphic_engine::renderer::ground::Clock {
            frame: self.frame,
            now,
            fade_ms: self.loading.fade_ms,
        }
    }

    /// Prepares the frame of `inputs`: the relief (and round `around`'s tiles, a viewshed's observers and the
    /// projectors, `heights` loaded off the view too), the labels placed, then the layers in their order, the
    /// consecutive raster layers shown in the same columns of the canvas drawn over the relief in one draw of the
    /// ground (their pages composed: `renderer::draping`), the relief under everything even when no raster draws it
    /// first. The steps to draw, and whether tiles are still loading
    pub fn prepare_slots(
        &mut self,
        inputs: &FrameInputs<'_>,
        (around, heights): (&[TileId], Vec<TileId>),
        hooks: &mut impl FrameHooks<L, H, C>,
    ) -> (Vec<Step>, bool) {
        let memory = inputs.frame.gpu;
        let mut loading = false;
        let mut steps = Vec::new();

        self.ground.begin_frame();
        if let Some((terrain, _)) = &mut self.terrain {
            terrain.set_around(heights);
            loading |= terrain.update(inputs.frame, inputs.loading);
        }

        // Taken out while they prepare: the rasters get the relief to drape on
        let mut layers = std::mem::take(&mut self.layers);

        hooks.place_labels(self, &mut layers);
        load_data_masks(&mut layers);
        loading |= prepare_sources(inputs, &mut layers, hooks);
        read_data_masks(&mut layers);

        // The vector layers that cut a raster layer: their polygons drawn first, off the frame, these layers at the
        // bottom of the stack and out of what follows
        let at = (self.nav.camera.zoom, self.nav.camera.bearing, self.terrain.is_some());
        let masks = self.draw_vector_masks(memory, &mut layers, (inputs, at), hooks, &mut steps);

        loading |= masks.loading;

        // The rasters cut by a mask of data and draped on a 3D layer: their pages cut before a layer reads them
        let cut = self.draw_cut_rasters(memory, &mut layers, inputs, &mut steps);

        // The relief's ground under everything even when no raster layer draws it first: the ground layers draw its
        // tiles again
        let on_ground = layers.layers().any(Layer::draws_on_ground);

        // Under a vector style alone, on flat ground as over the relief: its pages, with no raster layer in them
        let first = overlaid_run(&layers, masks.count, at, None, |id| hooks.columns(id));
        // The layers before this one have their pages (`overlaid_run`), and whether the ground drew them
        let mut paged_to = first.as_ref().map_or(0, |run| run.end);
        let mut paged = false;

        if (at.2 || on_ground || first.is_some()) && !first_rasters_on_ground(&layers[masks.count..]) {
            let fog = hooks.fog(inputs.frame.view);
            // Their pages are the ground's own draw when they show as the ground does (opaque, on the whole canvas):
            // else the ground alone first, their pages over it
            let whole = first.as_ref().filter(|run| run.overlaid.whole());
            let own = whole.and_then(|run| self.draw_overlaid(memory, inputs, &run.overlaid, fog));

            paged = own.is_some();
            if whole.is_some() || first.is_none() || at.2 || on_ground {
                let draw = own.unwrap_or_else(|| self.draw_ground_alone(inputs));

                steps.push(Step::Rasters(draw));
            }
            if let Some(run) = first.as_ref().filter(|run| !run.overlaid.whole()) {
                let over = self.draw_overlaid(memory, inputs, &run.overlaid, fog);

                paged = over.is_some();
                steps.extend(over.map(Step::Rasters));
            }
        }

        let mut i = masks.count;

        while i < layers.len() {
            // A layer drawing into the ground's pages past those of the layers before it (a layer drawn into the frame
            // in between, another opacity, another side of a swipe): pages of its own, over what is drawn so far
            if i >= paged_to
                && let Some(run) = overlaid_run(&layers, i, at, None, |id| hooks.columns(id))
            {
                let fog = hooks.fog(inputs.frame.view);
                let over = self.draw_overlaid(memory, inputs, &run.overlaid, fog);

                paged = over.is_some();
                paged_to = run.end;
                steps.extend(over.map(Step::Rasters));
            }
            if let Some((layer, drape)) = layer_and_drape(&mut layers, i) {
                layer.take_pages(self.ground.overlaid_pages().filter(|_| paged && i < paged_to));
                // Cut by a mask of data: its pages, none where the GPU makes none, else its own tiles
                let drape = drape.and_then(|(id, source)| match cut.iter().find(|&&(of, _)| of == id) {
                    Some(&(_, draw)) => Some(SourcePages {
                        pool: self.ground.pages(draw?)?.pool(),
                        ..source.pages()
                    }),
                    None => Some(source.pages()),
                });

                loading |= hooks.prepare_layer(self, layer, drape);
                steps.push(Step::Layer(i));
                i += 1;
                continue;
            }

            // Consecutive raster layers: a draw of the ground for those shown in the same columns
            let mut j = i;

            while j < layers.len() && matches!(layers[j].1, Slot::Raster(_)) {
                j += 1;
            }

            // What the layers after them draw into their pages (a vector style's fills and lines), those shown as
            // the last of them on the ground is (its columns of the canvas)
            let under = columns_under(&layers[i..j], hooks);
            let run = overlaid_run(&layers, j, at, under, |id| hooks.columns(id));
            let overlaid = run.as_ref().map(|run| &run.overlaid);
            let slots = layers.iter_mut().skip(i).take(j - i);
            let draws = self.draw_rasters(memory, slots, (inputs, overlaid), hooks);

            paged = !draws.is_empty();
            // No raster layer of theirs on the ground: the pages of the layers after them alone
            if let (true, Some(overlaid)) = (draws.is_empty(), overlaid) {
                let fog = hooks.fog(inputs.frame.view);
                let over = self.draw_overlaid(memory, inputs, overlaid, fog);

                paged = over.is_some();
                steps.extend(over.map(Step::Rasters));
            } else if draws.is_empty() && (at.2 || on_ground) && self.ground.ground_drawn().is_none() {
                // First on the ground and nothing of them to show (their tiles missing): the relief's ground alone,
                // as when no raster layer draws it first
                steps.push(Step::Rasters(self.draw_ground_alone(inputs)));
            }
            steps.extend(draws.into_iter().map(Step::Rasters));
            paged_to = run.map_or(j, |run| run.end);
            i = j;
        }
        // A mask's tiles arrived in this frame, after the layers they cut read them: their pages in the next
        let masks_late = data_masks_changed(&layers);

        self.layers = layers;
        // Pages past the frame's budget (`draping`): composed in the next frames, the camera still or not
        if self.ground.pages_late() || masks_late {
            loading = true;
            hooks.redraw();
        }
        self.draw_relief_around(inputs, around);
        if let Some((terrain, _)) = &self.terrain {
            terrain.finish();
        }

        (steps, loading)
    }

    /// Records the relief's draws over the tiles `around` the viewshed's observers and the projectors, drawn in the
    /// observers' cubes and the projectors' depths alone
    fn draw_relief_around(&mut self, inputs: &FrameInputs<'_>, around: &[TileId]) {
        if around.is_empty() {
            return;
        }

        let clock = self.clock(inputs.frame.now);

        if let Some((terrain, exaggeration)) = &mut self.terrain {
            isard_map::ground::tiles::draw_around(
                &mut self.ground,
                inputs.frame.view,
                around,
                (terrain, *exaggeration),
                clock,
            );
        }
    }

    /// Records the relief's ground alone over its own tiles (`Ground::draw_ground`: its depth, its color left as it
    /// is): its index
    fn draw_ground_alone(&mut self, inputs: &FrameInputs<'_>) -> usize {
        let clock = self.clock(inputs.frame.now);
        let tiles = self.ground_tiles.update(inputs.frame.view, inputs.loading.relief_tops);
        let terrain = self.terrain.as_mut().map(|(source, e)| (source, *e));

        self.ground
            .draw_ground(&ground_view(inputs.frame.view), tiles, terrain, clock)
    }

    /// Records the ground's draw over its own tiles with the pages of what the layers draw into them (`overlaid`), no
    /// raster layer under them, flat or over the relief: its index, none when there is no tile to draw or no page
    fn draw_overlaid(
        &mut self,
        memory: &dyn Gpu,
        inputs: &FrameInputs<'_>,
        overlaid: &Overlaid,
        fog: Option<([f32; 3], [f32; 2])>,
    ) -> Option<usize> {
        let clock = self.clock(inputs.frame.now);
        let tiles = self.ground_tiles.update(inputs.frame.view, inputs.loading.relief_tops);
        let terrain = self.terrain.as_mut().map(|(source, e)| (source, *e));

        self.ground.draw(
            memory,
            &ground_view(inputs.frame.view),
            &mut [],
            terrain,
            clock,
            fog,
            Some((overlaid, tiles)),
        )
    }

    /// The relief round the viewshed's observers and the projectors as one list (`Ground::relief_list(true)`, the
    /// draws `prepare_slots` recorded round `around`'s tiles and the frame's tiles kept there), drawn into the
    /// observers' and the projectors' depths in place of the camera's; none on flat ground, or while no depth is drawn
    /// from a point (`observing`: no viewshed's observer, no projector throwing an image)
    #[must_use]
    pub fn observed_relief(&self, observing: bool) -> Option<isard_graphic_engine::renderer::draw::DrawList> {
        (observing && self.terrain.is_some()).then(|| self.ground.relief_list(true))
    }

    /// Records the pages of each raster layer cut by a mask of data and draped on a 3D layer (`Ground::draw_cut`),
    /// their steps before any layer's: its id and its draw (none where the GPU makes no such pages)
    fn draw_cut_rasters(
        &mut self,
        memory: &dyn Gpu,
        layers: &mut Layers<L, H, C>,
        inputs: &FrameInputs<'_>,
        steps: &mut Vec<Step>,
    ) -> Vec<(u32, Option<usize>)> {
        let clock = self.clock(inputs.frame.now);
        let ids: Vec<u32> = data_masked(layers)
            .into_iter()
            .map(|(id, _)| id)
            .filter(|&id| is_draped(layers, id))
            .collect();

        ids.into_iter()
            .filter_map(|id| {
                let draw = self.ground.draw_cut(memory, layers.raster_mut(id)?, clock);

                steps.extend(draw.map(Step::Rasters));

                Some((id, draw))
            })
            .collect()
    }

    /// The tiles of the ground raster layer `i` of `layers` is drawn over in this frame, with the consecutive raster
    /// layers shown in the same columns (`draw_rasters`), prepared already
    pub(crate) fn tiles_under(
        &mut self,
        layers: &Layers<L, H, C>,
        i: usize,
        (inputs, at): (&FrameInputs<'_>, (f64, f64, bool)),
        hooks: &impl FrameHooks<L, H, C>,
    ) -> Vec<Tile> {
        let is_layer = |(_, slot): &(u32, Slot<L, H, C>)| matches!(slot, Slot::Layer(_));
        let start = layers[..i].iter().rposition(is_layer).map_or(0, |k| k + 1);
        let end = layers[i..].iter().position(is_layer).map_or(layers.len(), |k| i + k);
        let stack: Vec<(u32, &RasterLayer<H, C>)> = layers[start..end]
            .iter()
            .filter_map(|(id, slot)| match slot {
                Slot::Raster(source) if source.options.ground => Some((*id, source.as_ref())),
                _ => None,
            })
            .collect();
        let under = columns_under(&layers[start..end], hooks);
        let overlaid = overlaid_run(layers, end, at, under, |id| hooks.columns(id)).is_some();
        let own: &[Tile] = if overlaid && shows_deepest(stack.iter().map(|&(_, source)| source)) {
            self.ground_tiles.update(inputs.frame.view, inputs.loading.relief_tops)
        } else {
            &[]
        };
        let groups: Vec<_> = stack
            .chunk_by(|(_, a), (_, b)| same_columns(GroundSource::look(*a), GroundSource::look(*b)))
            .collect();
        let last = groups.len().saturating_sub(1);
        let Some((g, group)) = groups
            .iter()
            .enumerate()
            .find(|(_, group)| group.iter().any(|&(id, _)| id == layers[i].0))
        else {
            return Vec::new();
        };
        let sources: Vec<_> = group
            .iter()
            .map(|&(_, source)| (GroundSource::max_z(source), GroundSource::tiles(source)))
            .collect();

        tiles_drawn(&sources, if g == last { own } else { &[] }).map_or_else(Vec::new, |(_, tiles)| tiles.to_vec())
    }

    /// Records the draws of consecutive raster layers `slots` (each with its id), prepared already, over the relief: one
    /// for each group shown in the same columns of the canvas (a swipe's sides). Those off the ground are drawn by no
    /// pass
    fn draw_rasters<'a>(
        &mut self,
        memory: &dyn Gpu,
        slots: impl Iterator<Item = (u32, &'a mut Slot<L, H, C>)>,
        (inputs, overlaid): (&FrameInputs<'_>, Option<&Overlaid>),
        hooks: &mut impl FrameHooks<L, H, C>,
    ) -> Vec<usize>
    where
        L: 'a,
        C: 'a,
    {
        let (mut stack, off): (Vec<_>, Vec<_>) = slots
            .filter_map(|(_, slot)| match slot {
                Slot::Raster(source) => Some(source.as_mut()),
                Slot::Layer(_) => None,
            })
            .partition(|source| source.options.ground);

        for source in &off {
            source.finish();
        }
        if stack.is_empty() {
            return Vec::new();
        }

        let clock = self.clock(inputs.frame.now);
        let fog = hooks.fog(inputs.frame.view);
        let mut terrain = self
            .terrain
            .as_mut()
            .map(|(source, exaggeration)| (source, *exaggeration));
        let view = ground_view(inputs.frame.view);
        let mut draws = Vec::new();

        // Under what layers draw into the pages, the ground's own tiles where every source stops short of the view's
        // level (`Ground::draw`): walked only when the finest source shows its deepest level
        let own: &[_] = if overlaid.is_some() && shows_deepest(stack.iter().map(|source| &**source)) {
            self.ground_tiles.update(inputs.frame.view, inputs.loading.relief_tops)
        } else {
            &[]
        };
        let mut groups: Vec<_> = stack
            .chunk_by_mut(|a, b| same_columns(GroundSource::look(&**a), GroundSource::look(&**b)))
            .collect();
        let last = groups.len() - 1;

        for (g, group) in groups.iter_mut().enumerate() {
            let terrain = terrain
                .as_mut()
                .map(|(source, exaggeration)| (&mut **source, *exaggeration));
            // The layers after the rasters draw into the pages of the last group, the one under them
            let overlaid = overlaid.filter(|_| g == last).map(|overlaid| (overlaid, own));

            draws.extend(self.ground.draw(memory, &view, group, terrain, clock, fog, overlaid));
        }
        drop(groups);
        for source in &stack {
            source.finish();
        }

        draws
    }
}

/// Whether the finest of raster sources `stack` shows its deepest level: it may stop short of the view's
fn shows_deepest<'a, H: RasterHost, C: 'a>(stack: impl Iterator<Item = &'a RasterLayer<H, C>>) -> bool {
    stack
        .filter(|&source| !GroundSource::tiles(source).is_empty())
        .max_by_key(|&source| GroundSource::max_z(source))
        .is_some_and(|source| {
            GroundSource::tiles(source)
                .iter()
                .any(|tile| tile.0 >= GroundSource::max_z(source))
        })
}

/// The columns of the canvas the last of raster layers `rasters` on the ground shows in: what the layers after them
/// draw into their pages shows there
fn columns_under<L: Layer + ?Sized, H: RasterHost, C>(
    rasters: &[(u32, Slot<L, H, C>)],
    hooks: &impl FrameHooks<L, H, C>,
) -> Option<[f32; 2]> {
    rasters.iter().rev().find_map(|(id, slot)| match slot {
        Slot::Raster(source) if source.options.ground => Some(hooks.columns(*id)),
        _ => None,
    })
}

/// Whether a 3D layer of `layers` has raster layer `raster` draped on it
pub(crate) fn is_draped<L: Layer + ?Sized, H: RasterHost, C>(layers: &Layers<L, H, C>, raster: u32) -> bool {
    layers.layers().any(|layer| layer.drape() == Some(raster))
}

/// The raster layers cut by a mask of data (`RasterLayer::set_data_mask`), each with its mask's layer
pub(crate) fn data_masked<L: Layer + ?Sized, H: RasterHost, C>(layers: &Layers<L, H, C>) -> Vec<(u32, u32)> {
    layers
        .iter()
        .filter_map(|(id, slot)| match slot {
            Slot::Raster(source) => Some((*id, source.data_mask()?.by)),
            Slot::Layer(_) => None,
        })
        .collect()
}

/// Has the layer of each mask of data load the tiles the raster layer it cuts is drawn over, besides its own view's
/// (another tile size: other levels). A layer that cuts none keeps none
fn load_data_masks<L: Layer + ?Sized, H: RasterHost, C>(layers: &mut Layers<L, H, C>) {
    let mut wanted: HashMap<u32, Vec<TileId>> = HashMap::new();

    for (id, by) in data_masked(layers) {
        let drawn = layers.raster(id).map(|source| GroundSource::tiles(source).to_vec());
        let tiles = drawn
            .unwrap_or_default()
            .into_iter()
            .map(|(z, x, y)| TileId::new(z, x, y));

        wanted.entry(by).or_default().extend(tiles);
    }
    for (id, slot) in layers.iter_mut() {
        if let Slot::Raster(source) = slot {
            source.set_around(wanted.remove(&id).unwrap_or_default());
        }
    }
}

/// Gives each raster layer cut by a mask of data the tiles its mask's layer holds, copied again only when they changed
/// (`RasterLayer::set_mask_pages`)
fn read_data_masks<L: Layer + ?Sized, H: RasterHost, C>(layers: &mut Layers<L, H, C>) {
    for (id, by) in data_masked(layers) {
        // Cut by a vector layer: given its pages once they are drawn (`draw_vector_masks`)
        if is_vector_mask(layers, by) {
            continue;
        }

        let (Some(source), by) = (layers.raster(id), layers.raster(by)) else {
            continue;
        };

        if by.is_some_and(|by| !source.mask_changed(GroundSource::pool(by))) {
            continue;
        }

        let cut = source.data_mask().map(|mask| mask.cut);
        let pages = by.zip(cut).map(|(by, cut)| MaskPages::of(GroundSource::pool(by), cut));

        if let Some(source) = layers.raster_mut(id) {
            source.set_mask_pages(pages);
        }
    }
}

/// Whether the tiles of a mask's layer changed since the layer it cuts read them (`read_data_masks`)
fn data_masks_changed<L: Layer + ?Sized, H: RasterHost, C>(layers: &Layers<L, H, C>) -> bool {
    data_masked(layers).into_iter().any(|(id, by)| {
        let (Some(source), Some(by)) = (layers.raster(id), layers.raster(by)) else {
            return false;
        };

        source.mask_changed(GroundSource::pool(by))
    })
}

/// Whether two raster layers show in the same columns of the canvas (the same side of a swipe, or all of it): one
/// draw of the ground then
fn same_columns(a: Look, b: Look) -> bool {
    a.clip.map(f32::to_bits) == b.clip.map(f32::to_bits)
}

/// Whether the first slots are raster layers of which one draws on the ground: the ground is then drawn by them, not
/// alone first
fn first_rasters_on_ground<L: ?Sized, H: RasterHost, C>(layers: &[(u32, Slot<L, H, C>)]) -> bool {
    layers
        .iter()
        .map_while(|(_, slot)| match slot {
            Slot::Raster(source) => Some(source.options.ground),
            Slot::Layer(_) => None,
        })
        .any(|ground| ground)
}

/// Consecutive layers drawing into the same pages of the ground: what they draw there as one, and the index past the
/// last of them
struct Run {
    overlaid: Overlaid,
    end: usize,
}

/// The layers from `from` on that draw into the same pages of the ground at `zoom` and `bearing`, over the `relief` or not
/// (`Layer::overlaid`), as one; none when the first of them draws into none. The run ends at the next raster
/// layer, at a layer drawn into the frame (the layers after it are over it: pages of their own, drawn after it) and at
/// a layer shown otherwise (`columns`: its columns of the canvas by its id; an opacity of its own is the ground's
/// draw's, so such a layer is alone in its pages). The labels (`above_shadows`) are over the pages and end no run.
/// `under`: the columns of the raster layers whose pages the run draws into; a first layer shown otherwise draws into
/// none of them
fn overlaid_run<L: Layer + ?Sized, H: RasterHost, C>(
    layers: &[(u32, Slot<L, H, C>)],
    from: usize,
    (zoom, bearing, relief): (f64, f64, bool),
    under: Option<[f32; 2]>,
    columns: impl Fn(u32) -> [f32; 2],
) -> Option<Run> {
    let same = |a: [f32; 2], b: [f32; 2]| a.map(f32::to_bits) == b.map(f32::to_bits);
    let mut run: Option<Run> = None;

    for (i, (id, slot)) in layers.iter().enumerate().skip(from) {
        let Slot::Layer(layer) = slot else {
            break;
        };
        let Some(overlaid) = layer.overlaid(zoom, bearing, relief) else {
            if layer.above_shadows() {
                continue;
            }

            break;
        };
        let clip = columns(*id);

        match &mut run {
            None => {
                if under.is_some_and(|under| overlaid.opacity < 1.0 || !same(clip, under)) {
                    break;
                }
                run = Some(Run {
                    overlaid: Overlaid { clip, ..overlaid },
                    end: i + 1,
                });
            }
            Some(run) => {
                if run.overlaid.opacity < 1.0 || overlaid.opacity < 1.0 || !same(clip, run.overlaid.clip) {
                    break;
                }
                run.overlaid.pieces.extend(overlaid.pieces);
                run.overlaid.state = run.overlaid.state.rotate_left(1) ^ overlaid.state;
                run.end = i + 1;
            }
        }
    }

    run
}

/// Prepares the raster layers, on the ground or off it, before what draws them or reads their tiles: the tiles each
/// draws in this frame are known from then on. Whether tiles are still loading
fn prepare_sources<L: Layer + ?Sized, H: RasterHost, C>(
    inputs: &FrameInputs<'_>,
    layers: &mut Layers<L, H, C>,
    hooks: &mut impl FrameHooks<L, H, C>,
) -> bool {
    let mut loading = false;

    for (id, slot) in layers.iter_mut() {
        if let Slot::Raster(source) = slot {
            source.set_columns(hooks.columns(id));
            hooks.prepare_source(source);
            loading |= source.update(inputs.frame, inputs.loading);
        }
    }

    loading
}

/// A layer, and the raster layer draped on it with its id
type LayerAndDrape<'a, L, H, C> = (&'a mut L, Option<(u32, &'a RasterLayer<H, C>)>);

/// Layer `index` of `layers` (None for a raster layer) and the raster layer draped on it (`Layer::drape`) with its id,
/// when that one is on the map
fn layer_and_drape<L: Layer + ?Sized, H: RasterHost, C>(
    layers: &mut Layers<L, H, C>,
    index: usize,
) -> Option<LayerAndDrape<'_, L, H, C>> {
    let (Slot::Layer(layer), mut others) = layers.split_mut(index)? else {
        return None;
    };
    let drape = layer.drape().and_then(|raster| {
        others.find_map(|(id, slot)| match slot {
            Slot::Raster(source) if id == raster => Some((id, source.as_ref())),
            _ => None,
        })
    });

    Some((layer.as_mut(), drape))
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_layers::xyz::layer::UNCLIPPED;

    /// A layer that records the ids it was told to forget
    #[derive(Default)]
    struct Linked(Vec<u32>);

    impl Layer for Linked {
        fn forget(&mut self, id: u32) {
            self.0.push(id);
        }
    }

    /// A layer drawing into the ground's pages at an opacity as a whole, or into the frame (none), or labels
    #[derive(Default)]
    struct Paged {
        paged: Option<f32>,
        /// Labels: over the shadows
        labels: bool,
    }

    impl Layer for Paged {
        fn overlaid(&self, _zoom: f64, _bearing: f64, _relief: bool) -> Option<Overlaid> {
            self.paged.map(|opacity| Overlaid {
                opacity,
                ..Overlaid::default()
            })
        }

        fn above_shadows(&self) -> bool {
            self.labels
        }
    }

    /// A stack of layers: each drawing into the ground's pages at an opacity, or into the frame (none)
    fn stack(paged: &[Option<f32>]) -> Layers<Paged, isard_layers::xyz::native::Native, ()> {
        let mut layers = Layers::default();

        for &paged in paged {
            layers.add(Slot::Layer(Box::new(Paged {
                paged,
                ..Paged::default()
            })));
        }
        layers
    }

    /// The end of the run of `layers` from `from`, each layer in `columns` by its place in the stack
    fn run_end(
        layers: &Layers<Paged, isard_layers::xyz::native::Native, ()>,
        from: usize,
        under: Option<[f32; 2]>,
        columns: &[[f32; 2]],
    ) -> Option<usize> {
        let place = |id: u32| layers.iter().position(|(i, _)| *i == id).unwrap_or(0);

        overlaid_run(layers, from, (10.0, 0.0, false), under, |id| columns[place(id)]).map(|run| run.end)
    }

    #[test]
    fn a_layer_drawn_into_the_frame_ends_the_run_of_the_pages() {
        // A vector layer, circles drawn into the frame, a vector layer: the second is over the circles, in pages of
        // its own
        let layers = stack(&[Some(1.0), None, Some(1.0)]);
        let all = [UNCLIPPED; 3];

        assert_eq!(run_end(&layers, 0, None, &all), Some(1));
        assert_eq!(run_end(&layers, 1, None, &all), None);
        assert_eq!(run_end(&layers, 2, None, &all), Some(3));
        // Two vector layers in a row share their pages
        assert_eq!(run_end(&stack(&[Some(1.0), Some(1.0)]), 0, None, &all), Some(2));
    }

    #[test]
    fn the_labels_end_no_run() {
        let mut layers = stack(&[Some(1.0)]);

        layers.add(Slot::Layer(Box::new(Paged {
            labels: true,
            ..Paged::default()
        })));
        layers.add(Slot::Layer(Box::new(Paged {
            paged: Some(1.0),
            ..Paged::default()
        })));

        assert_eq!(run_end(&layers, 0, None, &[UNCLIPPED; 3]), Some(3));
    }

    #[test]
    fn a_layer_on_another_side_of_the_swipe_has_pages_of_its_own() {
        let layers = stack(&[Some(1.0), Some(1.0)]);
        let left = [0.0, 300.0];

        // The second on the left of the swipe alone: not in the first's pages
        assert_eq!(run_end(&layers, 0, None, &[UNCLIPPED, left]), Some(1));
        assert_eq!(run_end(&layers, 1, None, &[UNCLIPPED, left]), Some(2));
        // Over raster layers on the whole canvas, a layer on the left draws into none of their pages; one shown as
        // they are does
        assert_eq!(run_end(&layers, 0, Some(UNCLIPPED), &[left, left]), None);
        assert_eq!(run_end(&layers, 0, Some(left), &[left, left]), Some(2));

        let run = overlaid_run(&layers, 0, (10.0, 0.0, false), None, |_| left).map(|run| run.overlaid.clip);

        assert_eq!(run, Some(left));
    }

    #[test]
    fn a_translucent_layer_is_alone_in_its_pages() {
        let all = [UNCLIPPED; 3];
        let layers = stack(&[Some(1.0), Some(0.5), Some(1.0)]);

        assert_eq!(run_end(&layers, 0, None, &all), Some(1));
        assert_eq!(run_end(&layers, 1, None, &all), Some(2));
        // Its opacity is its ground's draw's, not the raster layers' under it
        assert_eq!(run_end(&layers, 1, Some(UNCLIPPED), &all), None);

        let opacity = overlaid_run(&layers, 1, (10.0, 0.0, false), None, |_| UNCLIPPED).map(|run| run.overlaid.opacity);

        assert_eq!(opacity, Some(0.5));
    }

    #[test]
    fn a_layer_removed_is_forgotten_by_the_others() {
        let mut layers: Layers<Linked, isard_layers::xyz::native::Native, ()> = Layers::default();

        layers.add(Slot::Layer(Box::default()));

        let gone = layers.add(Slot::Layer(Box::default()));

        layers.move_to_bottom(gone);
        assert_eq!(layers.first().map(|(id, _)| *id), Some(gone));

        layers.remove(gone);

        let Some((_, Slot::Layer(left))) = layers.first() else {
            unreachable!("a layer left");
        };

        assert_eq!(layers.len(), 1);
        assert_eq!(left.0, vec![gone]);
    }
}
