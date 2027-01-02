//! A map with what its layers share: the map of `isard-map` (the camera, the layers, the relief, the frame's loop)
//! and, beside it, the state of one map that names this crate's layers and the analyses, which the map, under them,
//! cannot hold (the sprites and fonts, the vector tiles' loading, the placed things, the followed WFS, the task
//! hosts, the clipping volume, the sight lines, the viewshed). What a renderer's engine holds: wgpu's for the page,
//! the native application's. The engine's layer type is `L` (trait objects of `Layer`), its raster layers' host `H`.
//!
//! - `feature_tables`: the feature tables of a map's layer, whatever its kind, for a style or values written into them

pub mod effects;
pub mod feature_tables;
pub mod frame;
pub mod host;
pub mod probes_and_picking;
pub mod view;
pub mod view_host;

use crate::relief::layer::ReliefLayer;
use crate::xyz::host::RasterHost;
use isard_analysis::visibility::probe::ProbedGround;
use isard_map::ground::ReliefAltitude;
use isard_map::map::Map;
use isard_map::map::layer::Layer;

/// The map's layers in their drawing order, kept by the map (`isard_map::map::layers`): the engine's layers and
/// the raster layers alike, each boxed as the engine's layer type
pub type Layers<L> = isard_map::map::layers::Layers<Box<L>>;

/// What `LayeredMap::choose_placed` gives: the instances chosen again by model layer, and when a frame is wanted (ms)
pub type ChosenPlaced = (Vec<(u32, Vec<crate::city::models::Instance>)>, Option<f64>);

/// The map (`map`) and, beside it, what its layers share that names this crate's layers and the analyses
pub struct LayeredMap<L: ?Sized, H: RasterHost> {
    /// The map without a GPU: its camera, its layers, its relief, its ground, its budgets
    pub map: Map<L, ReliefLayer<H>>,
    /// The images of its vector basemaps' sprites, cut into the icon atlas on first use (`Sprites::add`)
    pub sprites: crate::maplibre_style::sprites::Sprites,
    /// The glyph ranges its GeoJSON symbol layers' texts are shaped with, as its host fetched them
    /// (`crate::labels::features`)
    pub fonts: crate::labels::tile::Fonts,
    /// The loading of its vector tile layers: their streams, their tasks, their labels, the tiles come and waiting for
    /// their upload
    pub vector_tiles: crate::vector_tiles::loading::VectorTileLoading,
    /// Where its model layers' files are loaded (the page's decoding workers, native threads), by layer id
    pub model_files: crate::city::models::file::ModelFiles,
    /// The things placed in vector tiles around the view (trees, lamps, furniture), by the first of the model layers
    /// they fill (all of them, in the order of `PlacedOptions::model_layers`)
    pub placed: std::collections::BTreeMap<u32, (Vec<u32>, crate::city::placed::layer::PlacedLayer)>,
    /// The WFS followed as the camera moves (`followWfs`), by id
    pub follows: crate::feature_layers::follow::Follows,
    /// Where its 3D Tiles layers' contents are downloaded and decoded (`set_tiles3d_tasks`), shared by those layers
    pub tiles3d_tasks: std::rc::Rc<std::cell::RefCell<crate::city::tiles3d::task::Tiles3dTasks>>,
    /// Where its point clouds' contents are downloaded and decoded (`set_point_cloud_tasks`), shared by those layers
    pub point_cloud_tasks: std::rc::Rc<std::cell::RefCell<isard_system::HostedTasks>>,
    /// Where its street wind layers' squares are solved (`crate::fields::step`), shared by those layers
    pub street_wind_tasks: isard_system::HostedTasks,
    /// The volume cutting the 3D layers (`set_clip_volume`), None: nothing cut
    pub clip_volume: Option<isard_analysis::visibility::clip::PlacedVolume>,
    /// The lines of sight drawn (`map.addLineOfSight`)
    pub sights: isard_analysis::visibility::sight::drawn::SightLines,
    /// What can be seen from points (`setViewshed`), the same for every backend
    pub viewshed: isard_analysis::visibility::viewshed::drawn::Viewshed,
}

/// A CSS color's red, green and blue (0 to 1) as the analyses take them (`isard-analysis` does not know the layers'
/// styles: it is given their reader); None when `css` is not a color
fn css_rgb(css: &str) -> Option<[f32; 3]> {
    let crate::maplibre_style::color::Color([red, green, blue, _]) =
        crate::maplibre_style::color::parse_css_color(css)?;

    Some([red as f32, green as f32, blue as f32])
}

impl<L: ?Sized, H: RasterHost> LayeredMap<L, H> {
    /// What a position or a line of sight is measured on: the map's `relief` (`relief_ground`), and whether its tiles
    /// still load
    pub fn probed_ground<'a>(&self, relief: &'a dyn ReliefAltitude) -> ProbedGround<'a> {
        ProbedGround {
            relief,
            terrain: self.map.terrain.is_some(),
            tiles_loading: self.map.tiles_loading,
        }
    }
}

impl<L: ?Sized, H: RasterHost> Default for LayeredMap<L, H> {
    /// The map's own default (`isard_map::map::Map::default`), nothing beside it
    fn default() -> Self {
        Self {
            map: Map::default(),
            clip_volume: None,
            sights: isard_analysis::visibility::sight::drawn::SightLines::default(),
            viewshed: isard_analysis::visibility::viewshed::drawn::Viewshed::default(),
            sprites: crate::maplibre_style::sprites::Sprites::default(),
            fonts: crate::labels::tile::Fonts::default(),
            vector_tiles: crate::vector_tiles::loading::VectorTileLoading::default(),
            model_files: crate::city::models::file::ModelFiles::default(),
            placed: std::collections::BTreeMap::new(),
            follows: crate::feature_layers::follow::Follows::default(),
            tiles3d_tasks: std::rc::Rc::default(),
            point_cloud_tasks: std::rc::Rc::default(),
            street_wind_tasks: isard_system::HostedTasks::default(),
        }
    }
}

impl<L: Layer + ?Sized, H: RasterHost> LayeredMap<L, H> {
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
        use crate::city::placed::layer::{PlacedLayer, PlacedOptions};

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
    /// removed with it, its tasks cancelled. A tile that failed is told to `warn`; with the instances, when the first of
    /// those is asked for again (ms, from `now`): a frame is wanted then
    pub fn choose_placed(&mut self, now: f64, warn: &dyn Fn(&str)) -> ChosenPlaced {
        let camera = &self.map.nav.camera;
        let bounds = camera.view_bounds();
        let layers = &self.map.layers;
        let mut chosen = Vec::new();
        let mut wake_at: Option<f64> = None;

        self.placed.retain(|_, (models, layer)| {
            let kept = layers.contains(models[0]);

            // Hidden, its tiles are not followed
            if kept && models.iter().all(|&id| layers.index_of(id).is_none()) {
                return true;
            }
            if kept {
                if let Some(instances) = layer.frame(camera, bounds, (now, warn)) {
                    chosen.extend(models.iter().copied().zip(instances));
                }
                wake_at = wake_at.into_iter().chain(layer.retry_at()).reduce(f64::min);
            } else {
                layer.cancel_all();
            }
            kept
        });
        (chosen, wake_at)
    }

    /// The map's time (ms since 1970) given to the layers that follow it, whichever their trade, and kept for those
    /// added after: the instances of the model layers placed where their paths are then, a clip following the clock
    /// moved there; the features of 3D Tiles shown by their dates; the flow layers that follow the clock shown at it.
    /// Whether the models or the tiles shown changed: the map is then to be drawn again
    pub fn set_time(&mut self, time: f64) -> bool {
        let mut changed = false;

        self.map.time = time;
        // The hidden ones too: right at once when shown again
        for (_, layer) in self.map.layers.all_mut() {
            let Some(layer) = layer.as_any_mut() else {
                continue;
            };

            if let Some(models) = layer.downcast_mut::<crate::city::models::layer::HeldModels>() {
                changed |= models.models.place_at(time);
                continue;
            }
            #[cfg(feature = "tiles3d")]
            if let Some(tiles) = layer.downcast_mut::<crate::city::tiles3d::layer::Tiles3dLayer>() {
                changed |= tiles.set_time(time);
                continue;
            }
            #[cfg(feature = "fields")]
            if let Some(flow) = layer.downcast_mut::<crate::fields::layer::FlowLayer>() {
                flow.set_map_time(time);
            }
        }

        changed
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

    /// The clipping volume in `view`'s local frame, its altitude counted from the relief under its foot, the
    /// sea level or the ellipsoid (`AltitudeReference`); `NO_CLIP` without one
    #[must_use]
    pub fn clip_in(&self, view: &isard_map::camera::View) -> isard_graphic_engine::renderer::view::Clip {
        let Some(volume) = &self.clip_volume else {
            return isard_graphic_engine::renderer::view::NO_CLIP;
        };
        let (lon, lat) = (volume.foot.x, volume.foot.y);
        let from = volume.reference.origin(
            || self.map.elevation_at(lon, lat).unwrap_or(0.0),
            || self.map.sea_level(lon, lat),
        );

        volume.in_view(view, from)
    }
}

#[cfg(all(test, feature = "native"))]
mod tests {
    use super::*;
    use crate::labels::layer::SymbolLayer;
    use crate::xyz::native::Native;
    use isard_rhi::memory::Numbers;
    use isard_system::{Output, Task};
    use std::cell::Cell;
    use std::rc::Rc;

    /// Counts the tasks started
    struct Started(Rc<Cell<usize>>);

    impl isard_system::Tasks for Started {
        fn broadcast(&mut self, _: u32, _: &[u8]) {}
        fn start(&mut self, _: Task) {
            self.0.set(self.0.get() + 1);
        }
        fn cancel(&mut self, _: u32) {}
        fn forget(&mut self, _: u32) {}
        fn finished(&mut self) -> Vec<(u32, Output)> {
            Vec::new()
        }
    }

    #[test]
    fn things_placed_ask_for_no_tile_while_their_layers_are_hidden_and_for_them_once_shown() {
        let mut map = LayeredMap::<dyn Layer, Native>::default();
        let started = Rc::new(Cell::new(0));
        // Whatever layer: the placed things only look at whether it is there and shown
        let models = map
            .map
            .layers
            .add(Box::new(SymbolLayer::new(&Numbers::default()).unwrap()));
        let camera = &mut map.map.nav.camera;

        (camera.width, camera.height) = (800.0, 600.0);
        camera.set_view(2.35, 48.85, 17.0, 0.0, 0.0);
        map.add_placed(
            vec![models],
            r#"{"lamps":{},"models":1,"level":14}"#,
            Box::new(Started(started.clone())),
        )
        .unwrap();

        map.map.layers.set_visible(models, false);
        map.choose_placed(0.0, &|_| {});
        assert_eq!(started.get(), 0);

        map.map.layers.set_visible(models, true);
        map.choose_placed(1.0, &|_| {});
        assert!(started.get() > 0);
    }
}
