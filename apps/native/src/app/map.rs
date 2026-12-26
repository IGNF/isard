//! The map the application opens, from public data that needs no key: the IGN's relief (RGE ALTI, the Géoplateforme's
//! WMS, raised by the geoid as the SDK's `terrain: { model: 'ign' }`), the Géoplateforme's orthophotos or PLAN IGN
//! (WMTS) over it, OpenFreeMap's buildings raised in 3D (`vectors`), the sun of a summer evening casting their
//! shadows; the engine's settings those a page's map has by default (the globe, the sky, `maxPitch` 70). By default
//! over Grenoble: a city in its mountains.

use super::network::{Shared, Wake};
use super::placed::{PlacedThings, Things};
use super::vectors::{BUILDINGS, LABELS, VectorLayer};
use isard_bindings_engine::Engine;
use isard_layers::xyz::{basemaps, geoplateforme};
use isard_system::native::Network;
use std::sync::Arc;

/// The IGN terrain model (RGE ALTI and its fill-ins), raised by the geoid: the relief's options, as the SDK's
/// `terrain: { model: 'ign' }` (`isard_layers::relief::presets`)
pub(super) const TERRAIN: &str = r#"{"model":"ign"}"#;
/// The source tiles kept in memory for the levels cut from them
const SOURCE_TILES: usize = 64;
/// A summer evening, 21 June 2026 at 17:30 UTC (milliseconds since 1970): the sun in the west, some 18° up over
/// Grenoble
const SUMMER_EVENING: f64 = 1_782_063_000_000.0;
/// The shadows' opacity (the SDK's default)
const SHADOWS: f32 = 0.35;

/// The application's sun, as the SDK's `setSun({ date })` sets it: where it stands on a summer evening over the first
/// view's center (azimuth, altitude, degrees), the shadows' opacity and the night under it
pub(super) fn sun() -> (f64, f64, f32, f32) {
    let [lon, lat] = View::default().center;
    let sun = isard_map::time::sun::position(SUMMER_EVENING, lon, lat);
    let night = isard_map::time::sun::night(sun.altitude) as f32;

    (sun.azimuth, sun.altitude, SHADOWS * (1.0 - night), night)
}
/// The Earth's halo (RGB, strength) and the lowest and highest altitudes of its relief, as the SDK sets the body
pub(super) const EARTH: (f64, f64) = (6_378_137.0, 1.0 / 298.257_223_563);
pub(super) const HALO: [f32; 4] = [0.42, 0.66, 1.0, 1.0];
pub(super) const RELIEF: (f64, f64) = (-450.0, 8900.0);
/// The page's background (the SDK's default)
pub(super) const BACKGROUND: [f32; 3] = [0.949, 0.949, 0.941];

/// Where the camera looks first
#[derive(Clone, Copy, Debug)]
pub struct View {
    /// Longitude, latitude (degrees)
    pub center: [f64; 2],
    /// Zoom level, pitch and bearing (degrees)
    pub zoom: f64,
    pub pitch: f64,
    pub bearing: f64,
}

impl Default for View {
    /// Grenoble from the south, the Isère, the Bastille and the Chartreuse behind it
    fn default() -> Self {
        Self {
            center: [5.7245, 45.1850],
            zoom: 14.8,
            pitch: 70.0,
            bearing: -20.0,
        }
    }
}

/// The raster basemap
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Basemap {
    /// The orthophotos, JPEG
    Ortho,
    /// PLAN IGN, PNG
    Plan,
    /// PLAN IGN served in Lambert-93 (JPEG), each Web Mercator tile drawn by the engine from its tiles there
    PlanLambert93,
}

impl Basemap {
    /// Its name, as the SDK's `basemap` gives it
    const fn name(self) -> &'static str {
        match self {
            Self::Ortho => "ign-ortho",
            Self::Plan | Self::PlanLambert93 => "ign-plan",
        }
    }

    /// Its tiles' template, and the grid they are in where it is not Web Mercator's
    #[must_use]
    pub fn source(
        self,
    ) -> (
        String,
        Option<std::rc::Rc<isard_layers::xyz::grid::Grid<isard_layers::xyz::native::Native>>>,
    ) {
        if self != Self::PlanLambert93 {
            return (self.preset().template(), None);
        }

        let (first, deepest) = (6, 20);
        let name = format!("2154_10cm_{first}_{deepest}");
        let template =
            geoplateforme::wmts_template("GEOGRAPHICALGRIDSYSTEMS.PLANIGNV2.L93", "image/jpeg", "normal", &name);
        let lambert93 =
            isard_geodesy::crs::Crs::from_epsg(2154).unwrap_or_else(|| unreachable!("Lambert-93 is built in"));
        let set = geoplateforme::lambert93_grid(&name, first, deepest);
        let grid = isard_layers::xyz::grid::Grid::new(
            set.matrices.iter().map(Into::into).collect(),
            set.bounds,
            Box::new(lambert93),
        );

        (template, Some(std::rc::Rc::new(grid)))
    }

    /// Its zooms: its grid's where it has one, else its preset's
    #[must_use]
    pub fn zooms(self, grid: Option<&isard_layers::xyz::grid::Grid<isard_layers::xyz::native::Native>>) -> (u8, u8) {
        grid.map_or_else(
            || {
                let preset = self.preset();

                (preset.min_zoom, preset.max_zoom)
            },
            isard_layers::xyz::grid::Grid::zooms,
        )
    }

    /// The Géoplateforme's basemap it is (`isard_layers::xyz::geoplateforme`)
    #[must_use]
    pub fn preset(self) -> geoplateforme::Basemap {
        let name = self.name();

        geoplateforme::basemap(name).unwrap_or_else(|| unreachable!("{name} is a basemap of the Géoplateforme"))
    }

    /// The globe's color under its tiles, as the SDK's `setBasemap` sets it (`isard_layers::xyz::basemaps`)
    #[must_use]
    pub fn sea(self) -> [f32; 3] {
        let name = self.name();

        basemaps::sea(name)
            .unwrap_or_else(|| unreachable!("{name} is a basemap"))
            .map(|channel| channel as f32)
    }
}

/// The map: what it keeps of its layers
pub struct Map {
    buildings: VectorLayer,
    labels: VectorLayer,
    placed: PlacedThings,
    night: bool,
    /// A set of panoramas and its first panorama, shown once the relief under it is known (`--panoramas`)
    pub panorama: Option<(u32, super::imagery::ShownPanorama)>,
    /// The videos playing in the scene, each with its image in the scene's id (`--video`)
    pub videos: Vec<(u32, super::imagery::PlayedVideo)>,
}

impl Map {
    /// The map opened on `engine` at `view`, its tiles fetched through `http`
    pub fn open(
        engine: &mut Engine,
        (view, basemap, night): (&View, Basemap, bool),
        placed: &[Things],
        http: Network,
        wake: &Wake,
    ) -> Result<Self, String> {
        let sea = basemap.sea();
        let (template, grid) = basemap.source();
        let (min_zoom, max_zoom) = basemap.zooms(grid.as_deref());
        let basemap = basemap.preset();

        engine.set_body(EARTH.0, EARTH.1, Some(Box::new(HALO)), RELIEF.0, RELIEF.1);
        engine.set_zoom_range(0.0, 22.0);
        engine.set_max_pitch(70.0);
        engine.set_projection(true, None);
        engine.set_sky(true);
        engine.set_immediate_loading(true);
        engine.set_background(BACKGROUND[0], BACKGROUND[1], BACKGROUND[2]);
        engine.set_globe_color(sea[0], sea[1], sea[2]);
        engine
            .set_terrain(Some(TERRAIN.to_owned()), Vec::new(), Vec::new())
            .unwrap_or_else(|e| unreachable!("the IGN relief's options: {e}"));
        engine.add_raster(
            template,
            None,
            Some(min_zoom),
            Some(max_zoom),
            1.0,
            basemap.saturation,
            None,
            None,
            None,
            grid.map(isard_layers::xyz::grid::GridSource::Known),
            // Its blank tiles, known to the engine (`isard_layers::xyz::layer`)
            None,
        );
        engine.move_to(
            isard_map::camera::Pose {
                lon: view.center[0],
                lat: view.center[1],
                zoom: view.zoom,
                pitch: view.pitch,
                bearing: view.bearing,
            },
            isard_map::navigation::Movement::Jump,
        );

        let http = Arc::new(Shared::new(http, SOURCE_TILES));
        let style = Arc::default();
        let buildings = VectorLayer::new(engine, BUILDINGS, (&http, &style), wake)?;
        let labels = VectorLayer::new(engine, LABELS, (&http, &style), wake)?;
        let placed = PlacedThings::new(placed, &http, &style, wake);
        let map = Self {
            buildings,
            labels,
            placed,
            night,
            panorama: None,
            videos: Vec::new(),
        };

        map.set_sun(engine);

        Ok(map)
    }

    /// Before a frame at the map's clock `now` (ms since it opened): the buildings' and the labels' tiles, the videos'
    /// frames
    pub fn update(&mut self, engine: &mut Engine, now: f64) {
        for (id, video) in &mut self.videos {
            if let Some(frame) = video.frame_at(now) {
                engine.set_scene_image_frame(*id, frame.rgba, frame.size);
            }
            // At each frame, not only at a new one: its camera aimed again on the relief loaded since
            engine.set_scene_image_time(*id, video.time());
        }
        self.buildings.update(engine);
        self.labels.update(engine);
        self.placed.update(engine);
        if let Some((id, shown)) = self.panorama.take_if(|(_, shown)| {
            shown
                .ground(engine.elevation_at(shown.lon_lat[0], shown.lon_lat[1]))
                .is_some()
        }) {
            let [lon, lat] = shown.lon_lat;
            let height = shown.ground(engine.elevation_at(lon, lat)).unwrap_or(shown.height);
            let cameras = serde_json::to_string(&[&shown.camera]).unwrap_or_default();

            if let Err(error) =
                engine.set_panorama(id, lon, lat, height, &super::imagery::IDENTITY, &cameras, shown.radius)
            {
                eprintln!("isard-native: the panorama: {error:?}");
            }
            engine.set_panorama_image(id, 0, shown.image);
        }
    }

    /// Whether a video plays: its next frame is shown at the map's next one
    pub fn plays(&self) -> bool {
        self.videos.iter().any(|(_, video)| video.plays())
    }

    /// Whether tiles are on their way: one that comes in is uploaded at the next frame
    pub fn waiting(&self) -> bool {
        self.buildings.waiting() || self.labels.waiting()
    }

    /// The day or the night
    pub fn toggle_night(&mut self, engine: &mut Engine) {
        self.night = !self.night;
        self.set_sun(engine);
    }

    fn set_sun(&self, engine: &mut Engine) {
        if self.night {
            // The sun under the horizon: no shadows, the night's tint, the labels light on dark
            engine.set_sun(f64::NAN, f64::NAN, 0.0, 1.0);
        } else {
            let (azimuth, altitude, opacity, night) = sun();

            engine.set_sun(azimuth, altitude, opacity, night);
        }
    }
}
