//! The map itself, without a GPU: its camera, its layers in their drawing order, its relief, the ground of the frame,
//! how its tiles load and what they may hold. A backend's engine holds one and draws it. The map is generic over what
//! its host holds of a layer (`L`: a renderer's layers, `dyn Layer`) and over its relief (`R`: a raster layer of
//! `isard-layers`, which the map cannot name, being under the layers).
//!
//! - `layer`: what the map asks of a layer, the one contract of a layer (`Layer`)
//! - `host`: what a layer loading its own data asks of the application (`LayerHost`)
//! - `update`: what a frame gives its layers at each step, the tiles they unload past the map's budget
//! - `ground_draws`: the ground's draws of a frame: the raster layers composed, the pages layers draw into, the relief
//!   alone
//! - `masks`: the raster layers cut by a mask of data, given their mask's tiles
//! - `pick`: the layers a picking pass draws and the feature its answer names
//! - `model`: what an application keeps of its map across engines: the layers' order, the clock, the sun (`Model`)
//! - `layers`: the layers in their drawing order, each with its id, the labels kept over the others (`Layers`)
//! - `api`: the map's settings, its methods of time and its description's keys the SDKs are generated from

#[cfg(isard_api)]
pub mod api;
pub mod failures;
pub mod ground_draws;
pub mod host;
pub mod layer;
pub mod layers;
pub mod masks;
pub mod model;
pub mod pick;
pub mod update;

use crate::camera::View;
use crate::camera::tiles::ReliefTops;
use crate::ground::tiles::GroundTiles;
use crate::ground::{Relief, ReliefAltitude as _, relief_ground};
use crate::navigation::{Navigation, Probes};
use isard_graphic_engine::renderer::glyph_atlas::Atlases;
use isard_graphic_engine::renderer::ground::{Clock, Ground};
use isard_graphic_engine::streaming::budgets::{LoadingProfile, MEMORY_BUDGET, Memory, tiles_budget};
use layer::Layer;
use layers::Layers;
use update::FrameLoading;

/// A map without a GPU: its camera, its layers and its relief, its frames counted, how its tiles load and what they
/// may hold
pub struct Map<L: ?Sized, R> {
    /// The camera's state
    pub nav: Navigation,
    /// Its layers in their drawing order, the raster layers among the others (`Layer::ground_source`)
    pub layers: Layers<Box<L>>,
    /// The relief: its elevation source and vertical exaggeration; None on flat ground
    pub terrain: Option<(R, f32)>,
    /// The ground of the frame: the raster layers' groups drawn over the relief, the relief alone
    /// (`isard_graphic_engine::renderer::ground`), drawn by the backend from its lists
    pub ground: Ground,
    /// The tiles of the ground drawn alone (no raster layer under the others), streamed by the view
    pub ground_tiles: GroundTiles,
    /// The frames drawn
    pub frame: u64,
    /// How its tiles load and show
    pub loading: LoadingProfile,
    /// When the frame's uploads to the GPU stop (ms, the host's clock): one budget for every layer of the frame
    /// (`start_uploads`), each still uploading one tile past it so that none stops loading
    pub uploads_until: f64,
    /// The map's time (ms since 1970, the page's clock) the model layers and the dated features of 3D Tiles stand at
    /// (`LayeredMap::set_time`)
    pub time: f64,
    /// The GPU memory its tiles and pools may hold (bytes, `setMemoryBudget`)
    pub memory_budget: usize,
    /// What its layers' tiles held on the GPU after the last frame (bytes)
    pub tiles_held: usize,
    /// Tiles were still loading at the last frame
    pub tiles_loading: bool,
    /// The glyph and icon atlases its symbol layers and patterns read (`Atlases::add_glyphs`, `IconAtlas::add`)
    pub atlases: Atlases,
}

impl<L: ?Sized, R> Default for Map<L, R> {
    /// Over Paris, no layer, flat, its ground recorded but not drawn (no grid: a backend gives its own), everything
    /// loading at once, the default budgets
    fn default() -> Self {
        Self {
            nav: Navigation::default(),
            layers: Layers::default(),
            terrain: None,
            ground: Ground::default(),
            ground_tiles: GroundTiles::default(),
            frame: 0,
            loading: LoadingProfile::IMMEDIATE,
            uploads_until: 0.0,
            time: 0.0,
            memory_budget: MEMORY_BUDGET,
            tiles_held: 0,
            tiles_loading: false,
            atlases: Atlases::default(),
        }
    }
}

impl<L: Layer + ?Sized, R: Relief> Map<L, R> {
    /// What its layers loading their own tiles read at the frame's steps (`Layer::stream`, `Layer::upload`,
    /// `Layer::update`): its frame, the frame's time (`now`, ms), the camera's motion (`moving`), how its
    /// tiles load, its budgets; `flight` and `relief_tops` are its camera's (`Navigation::preload_view`,
    /// `Navigation::relief_tops`), lent by the caller so that the map stays free to change while its layers update
    #[must_use]
    pub fn frame_loading<'a>(
        &self,
        (now, moving): (f64, bool),
        flight: Option<(u64, &'a View)>,
        relief_tops: &'a ReliefTops,
    ) -> FrameLoading<'a> {
        FrameLoading {
            number: self.frame,
            now,
            moving,
            flight,
            loading: self.loading,
            memory: Memory {
                held: self.tiles_held,
                budget: self.tiles_budget(),
            },
            uploads_until: self.uploads_until,
            relief_tops,
        }
    }

    /// Opens the frame's time for its uploads to the GPU: `LoadingProfile::upload_budget_ms` from `now` (ms, the
    /// host's clock), shared by every layer (`uploads_until`)
    pub fn start_uploads(&mut self, now: f64) {
        self.uploads_until = now + self.loading.upload_budget_ms;
    }

    /// The GPU memory its layers' tiles may hold: its budget less what the raster pools take (theirs and the
    /// relief's; `budgets::tiles_budget`). A raster layer holds its pool whole from its creation, so it counts for
    /// nothing among the tiles (`Layer::gpu_bytes`)
    #[must_use]
    pub fn tiles_budget(&self) -> usize {
        let pools: usize = self
            .layers
            .iter()
            .filter_map(|(_, layer)| Some(layer.ground_source()?.pool_bytes()))
            .chain(self.terrain.as_ref().map(|(source, _)| source.pool_bytes()))
            .sum();

        tiles_budget(self.memory_budget, pools)
    }

    /// Past their budget, unloads the tiles drawn least recently (`update::keep_to_budget`)
    pub fn keep_to_budgets(&mut self) {
        let budget = self.tiles_budget();

        self.tiles_held = update::keep_to_budget(&mut self.layers, self.frame, budget);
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

    /// Where the relief draws the sea level at a position in degrees (`ground::sea_level`)
    #[must_use]
    pub fn sea_level(&self, lon: f64, lat: f64) -> f64 {
        let relief = self
            .terrain
            .as_ref()
            .and_then(|(source, exaggeration)| crate::ground::frame_relief(source, *exaggeration));

        crate::ground::sea_level(relief, lon, lat)
    }

    /// The relief's altitude above the sea at a position in degrees (`elevation_at` less `sea_level`), as a sensor's
    /// altitude is given
    #[must_use]
    pub fn altitude_above_sea(&self, lon: f64, lat: f64) -> Option<f64> {
        self.elevation_at(lon, lat)
            .map(|altitude| altitude - self.sea_level(lon, lat))
    }

    /// The relief's altitude above the sea at a position in degrees, and the sea level's height above the ellipsoid,
    /// both without the vertical exaggeration: what an altitude in true metres is compared with. The altitude is None
    /// as `elevation_at`'s is
    #[must_use]
    pub fn true_heights(&self, lon: f64, lat: f64) -> (Option<f64>, f64) {
        let Some((source, _)) = &self.terrain else {
            return (None, 0.0);
        };
        let sea = crate::ground::sea_level(crate::ground::frame_relief(source, 1.0), lon, lat);
        let ground = (lon.is_finite() && lat.is_finite())
            .then(|| {
                source
                    .kept_altitudes()?
                    .altitude(isard_geodesy::crs::mercator(lon, lat))
            })
            .flatten();

        (ground.map(|altitude| altitude - sea), sea)
    }

    /// The relief's altitude at a Mercator point (metres, exaggeration included), from the copy of its tiles kept on
    /// the CPU; None without relief or before its tiles
    #[must_use]
    pub fn relief_at(&self, m: glam::DVec2) -> Option<f64> {
        relief_ground(&self.terrain).relief_at(m)
    }

    /// The ground's clock of a frame at `now` (ms): its number, the tiles' fade
    #[must_use]
    pub fn clock(&self, now: f64) -> Clock {
        Clock {
            frame: self.frame,
            now,
            fade_ms: self.loading.fade_ms,
        }
    }
}

/// The camera before a frame (`Navigation::follow`), for the page and the native app alike: the application's pitch
/// and zoom given back, the relief's tops made again as finer relief comes in (`KeptAltitudes::tops` and `lows`, times
/// its exaggeration, which the camera holds too), the center down to the relief, the eye kept clear of it and of what
/// the `probes` measure
pub fn follow_camera<R: Relief>(nav: &mut Navigation, terrain: &Option<(R, f32)>, probes: &mut dyn Probes) {
    let tops = || {
        terrain
            .as_ref()
            .and_then(|(source, exaggeration)| {
                let kept = source.kept_altitudes()?;

                Some(ReliefTops::new(kept.tops(*exaggeration)).with_lows(kept.lows(*exaggeration)))
            })
            .unwrap_or_default()
    };
    let relief = terrain
        .as_ref()
        .map(|(source, _)| (source.generation(), &tops as &dyn Fn() -> _));

    nav.camera.exaggeration = terrain
        .as_ref()
        .map_or(1.0, |(_, exaggeration)| f64::from(*exaggeration));
    nav.follow(&relief_ground(terrain), probes, relief);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::View;
    use crate::camera::tiles::TileId;
    use crate::ground::Raster;
    use crate::ground::kept::{KEPT_SIDE, KeptAltitudes};
    use crate::map::layer::FrameScene;
    use crate::navigation::{Arm, ArmEnds, EyeTop};
    use glam::DVec2;
    use isard_graphic_engine::renderer::frame::LayerFrame;
    use isard_graphic_engine::renderer::graph::Layering;
    use isard_graphic_engine::renderer::ground::{GroundSource, Look};
    use isard_graphic_engine::renderer::ground_pages::{Cut, MaskPages};
    use isard_graphic_engine::renderer::pages::{Pool, Sample, SourcePages, Tile};
    use isard_rhi::memory::{ArrayFormat, Numbers};

    /// A relief of one altitude everywhere, raised by the geoid, its tiles drawn nowhere
    struct Plateau {
        pool: Pool,
        altitudes: KeptAltitudes,
    }

    impl Plateau {
        /// At a height above the ellipsoid (metres), as a relief raised by the geoid keeps its altitudes
        fn at(height: f32) -> Self {
            let mut altitudes = KeptAltitudes::new(0, 0);
            let heights = vec![height; KEPT_SIDE * KEPT_SIDE].into_boxed_slice();

            altitudes.install(TileId::new(0, 0, 0), heights.into());

            Self {
                pool: Pool::new(&Numbers::default(), ArrayFormat::Rgba8, 4, 1).expect("a pool"),
                altitudes,
            }
        }
    }

    impl Layer for Plateau {
        fn update(&mut self, _frame: &LayerFrame<'_, View, KeptAltitudes>, _loading: &FrameLoading<'_>) -> bool {
            false
        }

        fn lists<'a>(&'a self, _scene: &mut FrameScene<'a>, _layering: Layering) {}
    }

    impl GroundSource for Plateau {
        fn pool(&self) -> &Pool {
            &self.pool
        }

        fn max_z(&self) -> u8 {
            0
        }

        fn tiles(&self) -> &[Tile] {
            &[]
        }

        fn look(&self) -> Look {
            unreachable!("it is not drawn")
        }

        fn sample(&mut self, _tile: Tile, _clock: Clock) -> Sample {
            unreachable!("it is not drawn")
        }

        fn heights(&mut self, _tile: Tile, _frame: u64) -> [f32; 4] {
            unreachable!("it is not drawn")
        }
    }

    impl Raster for Plateau {
        fn set_columns(&mut self, _columns: [f32; 2]) {}

        fn on_ground(&self) -> bool {
            false
        }

        fn pages(&self) -> SourcePages<'_> {
            SourcePages {
                pool: &self.pool,
                max_z: 0,
                strength: [1.0, 1.0],
            }
        }

        fn pool_bytes(&self) -> usize {
            0
        }

        fn set_around(&mut self, _tiles: Vec<TileId>) {}

        fn data_mask(&self) -> Option<(u32, Cut)> {
            None
        }

        fn mask_changed(&self, _pool: &Pool) -> bool {
            false
        }

        fn set_mask_pages(&mut self, _pages: Option<MaskPages>) {}

        fn finish(&self) {}
    }

    impl Relief for Plateau {
        fn kept_altitudes(&self) -> Option<&KeptAltitudes> {
            Some(&self.altitudes)
        }

        fn generation(&self) -> u64 {
            0
        }

        fn raised_by_geoid(&self) -> bool {
            true
        }
    }

    #[test]
    fn the_true_heights_are_those_without_the_exaggeration_of_the_relief() {
        // Paris, where the geoid is some 44 m above the ellipsoid
        let (lon, lat) = (2.35, 48.85);
        let geoid = isard_geodesy::geoid::height(lon, lat);
        let map: Map<dyn Layer, Plateau> = Map {
            terrain: Some((Plateau::at(100.0), 2.0)),
            ..Map::default()
        };
        let (ground, sea) = map.true_heights(lon, lat);

        assert!((40.0..50.0).contains(&geoid), "{geoid}");
        assert!((sea - geoid).abs() < 1e-9, "the sea at {sea}, the geoid at {geoid}");
        assert!(
            (ground.expect("a tile there") - (100.0 - geoid)).abs() < 1e-3,
            "{ground:?}"
        );
        // What is drawn is twice as high, the sea level too
        assert!((map.sea_level(lon, lat) - 2.0 * geoid).abs() < 1e-9);
        assert_eq!(map.elevation_at(lon, lat), Some(200.0));
    }

    #[test]
    fn the_altitude_above_the_sea_is_that_of_the_relief_less_the_geoid_which_raises_it() {
        let (lon, lat) = (2.35, 48.85);
        let geoid = isard_geodesy::geoid::height(lon, lat);
        let mut map: Map<dyn Layer, Plateau> = Map::default();

        assert_eq!(map.altitude_above_sea(lon, lat), None, "no relief");

        map.terrain = Some((Plateau::at(100.0), 1.0));

        let altitude = map.altitude_above_sea(lon, lat).expect("a tile there");

        assert_eq!(map.elevation_at(lon, lat), Some(100.0));
        assert!((altitude - (100.0 - geoid)).abs() < 1e-3, "{altitude}");
        assert_eq!(map.altitude_above_sea(f64::NAN, lat), None);
    }

    #[test]
    fn the_camera_holds_the_exaggeration_of_the_relief_while_there_is_one() {
        struct NothingMeasured;

        impl Probes for NothingMeasured {
            fn depth_at(&self, _: f64, _: f64) -> Option<(f64, View)> {
                None
            }
            fn under_center(&mut self, _: DVec2) -> Option<f64> {
                None
            }
            fn arm(&mut self, _: ArmEnds) -> Option<Arm> {
                None
            }
            fn top_round_eye(&mut self, _: DVec2, _: f64) -> Option<EyeTop> {
                None
            }
        }

        let mut nav = Navigation::default();

        follow_camera(&mut nav, &Some((Plateau::at(100.0), 2.0)), &mut NothingMeasured);
        assert_eq!(nav.camera.exaggeration, 2.0);
        follow_camera(&mut nav, &None::<(Plateau, f32)>, &mut NothingMeasured);
        assert_eq!(nav.camera.exaggeration, 1.0);
    }
}
