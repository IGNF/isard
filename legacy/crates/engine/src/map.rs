//! What a backend's engine holds beside the map (`isard_map::map::Map`: the camera, the layers, the relief, the
//! frame's loop): the state shared by the layers of one map that names the layers' and the analyses' crates, which the
//! map, under them, cannot hold (the sprites and fonts, the vector tiles' streams and tasks, the placed things, the
//! followed WFS, the task hosts, the clipping volume, the sight lines, the viewshed). It holds the map itself and
//! reads through to it (`Deref`), so that a backend writes `map.nav`, `map.layers` as before. The backend's layer
//! type is `L` (wgpu's `Layer` trait objects, a native host's `dyn Layer`s), what it draws with a raster source besides
//! its tiles `C`.

use isard_graphic_engine::renderer::pages::SourcePages;
use isard_layers::xyz::host::RasterHost;
use isard_layers::xyz::layer::RasterLayer;
use isard_map::camera::View;
use isard_map::camera::tiles::TileId;
use isard_map::map::layer::Layer;
use isard_map::map::update::{DrawnMasks, FrameHooks, FrameInputs, Step};
use isard_rhi::memory::Gpu;

/// The map of `isard-map` as a backend holds it: its relief a raster layer of the backend's host
pub type MapOf<L, H, C> = isard_map::map::Map<L, RasterLayer<H, C>>;

/// The map (`map`) and, beside it, what its layers share that names the layers' and the analyses' crates
pub struct Map<L: ?Sized, H: RasterHost, C> {
    /// The map without a GPU: its camera, its layers, its relief, its ground, its budgets
    pub map: MapOf<L, H, C>,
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

impl<L: ?Sized, H: RasterHost, C> std::ops::Deref for Map<L, H, C> {
    type Target = MapOf<L, H, C>;

    fn deref(&self) -> &Self::Target {
        &self.map
    }
}

impl<L: ?Sized, H: RasterHost, C> std::ops::DerefMut for Map<L, H, C> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.map
    }
}

/// A CSS color's red, green and blue (0 to 1) as the analyses take them (`isard-analysis` does not know the layers'
/// styles: the engine gives it their reader); None when `css` is not a color
fn css_rgb(css: &str) -> Option<[f32; 3]> {
    let isard_layers::maplibre_style::color::Color([red, green, blue, _]) =
        isard_layers::maplibre_style::color::parse_css_color(css)?;

    Some([red as f32, green as f32, blue as f32])
}

impl<L: ?Sized, H: RasterHost, C> Default for Map<L, H, C> {
    /// The map's own default (`isard_map::map::Map::default`), nothing beside it
    fn default() -> Self {
        Self {
            map: MapOf::default(),
            clip_volume: None,
            sights: isard_analysis::visibility::sight::drawn::SightLines::default(),
            viewshed: isard_analysis::visibility::viewshed::drawn::Viewshed::default(),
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

impl<L: Layer + ?Sized, H: RasterHost, C: 'static> Map<L, H, C> {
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
        let camera = &self.map.nav.camera;
        let bounds = camera.view_bounds();
        let layers = &self.map.layers;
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
}

/// The map's layers in their drawing order, kept by the map (`isard_map::map::layers`): the backend's layers and
/// the raster layers alike, each boxed as the backend's layer type
pub type Layers<L> = isard_map::map::layers::Layers<Box<L>>;

/// The raster layer `layer` is, when it is one, by its type (`RasterLayer` gives itself as `Layer::scene`): what a
/// backend sets of it (its options, its caps). The map's loop finds it by `Layer::ground_source`
#[must_use]
pub fn as_raster<L: Layer + ?Sized, H: RasterHost, C: 'static>(layer: &L) -> Option<&RasterLayer<H, C>> {
    layer.scene()?.downcast_ref()
}

/// The raster layer `layer` is, when it is one, to change
pub fn as_raster_mut<L: Layer + ?Sized, H: RasterHost, C: 'static>(layer: &mut L) -> Option<&mut RasterLayer<H, C>> {
    layer.scene_mut()?.downcast_mut()
}

/// The raster layer of this id, to change
pub fn raster_mut<L: Layer + ?Sized, H: RasterHost, C: 'static>(
    layers: &mut Layers<L>,
    id: u32,
) -> Option<&mut RasterLayer<H, C>> {
    let (_, layer) = layers.iter_mut().find(|(i, _)| *i == id)?;

    as_raster_mut(&mut **layer)
}

/// What the engine reads of its layers besides their order: the scene's layers by what they are
pub trait LayerSlots<L: ?Sized> {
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
}

impl<L: Layer + ?Sized> LayerSlots<L> for Layers<L> {
    fn scene_layer_mut<T: 'static>(&mut self, id: u32) -> Option<&mut T> {
        let (_, layer) = self.iter_mut().find(|(i, _)| *i == id)?;

        layer.scene_mut()?.downcast_mut()
    }

    fn scene_layer<T: 'static>(&self, id: u32) -> Option<&T> {
        let (_, layer) = self.iter().find(|(i, _)| *i == id)?;

        layer.scene()?.downcast_ref()
    }

    fn scene_layers_mut(&mut self) -> impl DoubleEndedIterator<Item = (u32, &mut dyn std::any::Any)> {
        self.iter_mut().filter_map(|(id, layer)| Some((id, layer.scene_mut()?)))
    }
}

/// The backend's hooks of a frame's update, with the masks this crate draws: the vector layers that cut a raster layer
/// (`vector_masks`), which read the vector tiles' streams held beside the map
struct WithVectorMasks<'a, K, S> {
    hooks: &'a mut K,
    vector_tiles: &'a S,
    memory: &'a dyn Gpu,
}

impl<L: Layer + ?Sized, H: RasterHost, C: 'static, K: FrameHooks<L, RasterLayer<H, C>>> FrameHooks<L, RasterLayer<H, C>>
    for WithVectorMasks<'_, K, crate::vector_masks::Streams>
{
    fn redraw(&self) {
        self.hooks.redraw();
    }

    fn place_labels(&mut self, map: &MapOf<L, H, C>, layers: &mut Layers<L>) {
        self.hooks.place_labels(map, layers);
    }

    fn prepare_layer(&mut self, map: &MapOf<L, H, C>, layer: &mut L, drape: Option<SourcePages<'_>>) -> bool {
        self.hooks.prepare_layer(map, layer, drape)
    }

    fn prepare_source(&mut self, source: &mut L) {
        self.hooks.prepare_source(source);
    }

    fn columns(&self, id: u32) -> [f32; 2] {
        self.hooks.columns(id)
    }

    fn fog(&self, view: &View) -> Option<([f32; 3], [f32; 2])> {
        self.hooks.fog(view)
    }

    fn draws_mask(&self, layers: &Layers<L>, id: u32) -> bool {
        crate::vector_masks::is_vector_mask(layers, id)
    }

    fn draw_masks(
        &mut self,
        map: &mut MapOf<L, H, C>,
        layers: &mut Layers<L>,
        frame: (&FrameInputs<'_>, (f64, f64, bool)),
        steps: &mut Vec<Step>,
    ) -> DrawnMasks {
        let masks = crate::vector_masks::draw_vector_masks(
            (map, self.vector_tiles),
            self.memory,
            layers,
            frame,
            self.hooks,
            steps,
        );

        DrawnMasks {
            count: masks.count,
            loading: masks.loading,
        }
    }
}

impl<L: Layer + ?Sized, H: RasterHost, C: 'static> Map<L, H, C> {
    /// The map's update of a frame (`isard_map::map::Map::update`), the vector layers that cut a raster layer drawn
    /// first (`vector_masks`). The steps to draw, and whether tiles are still loading
    pub fn update(
        &mut self,
        inputs: &FrameInputs<'_>,
        around: (&[TileId], Vec<TileId>),
        hooks: &mut impl FrameHooks<L, RasterLayer<H, C>>,
    ) -> (Vec<Step>, bool) {
        let mut hooks = WithVectorMasks {
            hooks,
            vector_tiles: &self.vector_tiles,
            memory: inputs.frame.gpu,
        };

        self.map.update(inputs, around, &mut hooks)
    }

    /// Cuts the 3D layers by `volume` (`map.setClipVolume`'s object, for the page and the native app alike), placed
    /// on the camera's body; None: the layers whole again
    pub fn set_clip_volume(&mut self, volume: Option<&isard_analysis::visibility::clip::ClipVolume>) {
        let radius = self.map.nav.camera.body.radius;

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
}
