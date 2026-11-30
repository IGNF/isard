//! The map the application opens, from public data that needs no key: the IGN's relief (RGE ALTI, the Géoplateforme's
//! WMS, raised by the geoid as the SDK's `terrain: { model: 'ign' }`), the Géoplateforme's orthophotos or PLAN IGN
//! (WMTS) over it, OpenFreeMap's buildings raised in 3D (`buildings`), the sun of a summer evening casting their
//! shadows; the engine's settings those a page's map has by default (the globe, the sky, `maxPitch` 70). By default
//! over Grenoble: a city in its mountains.

use super::buildings::Buildings;
use super::labels::Labels;
use super::network::{Shared, Wake};
use isard_system::native::Network;
use isard_wgpu::Engine;
use std::sync::Arc;

/// The Géoplateforme's WMTS: a layer's tiles in Web Mercator (`PM`)
pub(super) const WMTS: &str = "https://data.geopf.fr/wmts?SERVICE=WMTS&REQUEST=GetTile&VERSION=1.0.0&STYLE=normal\
&TILEMATRIXSET=PM&TILEMATRIX={z}&TILEROW={y}&TILECOL={x}";
/// The IGN terrain model (RGE ALTI and its fill-ins), raw altitudes in metres from the Géoplateforme's WMS, finest at
/// level 15 (the SDK's `TERRAIN_URL`)
pub(super) const TERRAIN: &str = "https://data.geopf.fr/wms-r/wms?SERVICE=WMS&VERSION=1.3.0&REQUEST=GetMap\
&LAYERS=ELEVATION.ELEVATIONGRIDCOVERAGE.HIGHRES&STYLES=&CRS=EPSG:3857&BBOX={bbox}&WIDTH=256&HEIGHT=256\
&FORMAT=image/x-bil;bits=32";
pub(super) const TERRAIN_MAX_ZOOM: u8 = 15;
/// The white images the WMTS answers where a layer has no data (byte length, FNV-1a 64 as two words): no tile
pub(super) const BLANK_TILES: [u32; 6] = [1651, 0x941c_1842, 0xdb20_164b, 755, 0x098b_3fa2, 0xebc9_f180];
/// The source tiles kept in memory for the levels cut from them
const SOURCE_TILES: usize = 64;
/// The sun of a summer evening (azimuth, altitude, degrees) and the shadows' opacity (the SDK's default)
pub(super) const SUN: (f64, f64, f32) = (285.0, 18.0, 0.35);
/// The Earth's halo (RGB, strength) and the lowest and highest altitudes of its relief, as the SDK sets the body
pub(super) const EARTH: (f64, f64) = (6_378_137.0, 1.0 / 298.257_223_563);
pub(super) const HALO: [f32; 4] = [0.42, 0.66, 1.0, 1.0];
pub(super) const RELIEF: (f64, f64) = (-450.0, 8900.0);
/// The page's background and the globe's color under the tiles (the SDK's defaults)
pub(super) const BACKGROUND: [f32; 3] = [0.949, 0.949, 0.941];
pub(super) const GLOBE: [f32; 3] = [0.761, 0.784, 0.792];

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
}

impl Basemap {
    /// Its WMTS layer and its images' format
    #[must_use]
    pub fn layer(self) -> (&'static str, &'static str) {
        match self {
            Self::Ortho => ("ORTHOIMAGERY.ORTHOPHOTOS", "image/jpeg"),
            Self::Plan => ("GEOGRAPHICALGRIDSYSTEMS.PLANIGNV2", "image/png"),
        }
    }
}

/// The map: what it keeps of its layers
pub struct Map {
    buildings: Buildings,
    labels: Labels,
    night: bool,
}

impl Map {
    /// The map opened on `engine` at `view`, its tiles fetched through `http`
    pub fn open(
        engine: &mut Engine,
        view: &View,
        basemap: Basemap,
        night: bool,
        http: Network,
        wake: &Wake,
    ) -> Result<Self, String> {
        let (layer, format) = basemap.layer();

        engine.set_body(EARTH.0, EARTH.1, Some(Box::new(HALO)), RELIEF.0, RELIEF.1);
        engine.set_zoom_range(0.0, 22.0);
        engine.set_max_pitch(70.0);
        engine.set_globe(true);
        engine.set_sky(true);
        engine.set_immediate_loading(true);
        engine.set_background(BACKGROUND[0], BACKGROUND[1], BACKGROUND[2]);
        engine.set_globe_color(GLOBE[0], GLOBE[1], GLOBE[2]);
        engine.set_terrain(Some(TERRAIN.to_owned()), 1.0, Some(TERRAIN_MAX_ZOOM), Some(true), None);
        engine.add_raster(
            format!("{WMTS}&LAYER={layer}&FORMAT={format}"),
            0,
            19,
            1.0,
            1.0,
            None,
            None,
            None,
            None,
            Some(Box::new(BLANK_TILES)),
        );
        engine.set_camera(view.center[0], view.center[1], view.zoom, view.pitch, view.bearing);

        let http = Arc::new(Shared::new(http, SOURCE_TILES));
        let template = Arc::default();
        let buildings = Buildings::new(engine, &http, &template, wake)?;
        let labels = Labels::new(engine, &http, &template, wake)?;
        let map = Self {
            buildings,
            labels,
            night,
        };

        map.set_sun(engine);

        Ok(map)
    }

    /// Before a frame: the buildings' tiles
    pub fn update(&mut self, engine: &mut Engine, now: f64) {
        self.buildings.update(engine, now);
        self.labels.update(engine, now);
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
            engine.set_sun(SUN.0, SUN.1, SUN.2, 0.0);
        }
    }
}
