//! The map the application opens, from public data that needs no key: the IGN's relief (RGE ALTI, the Géoplateforme's
//! WMS, raised by the geoid as the SDK's `terrain: { model: 'ign' }`), the Géoplateforme's orthophotos or PLAN IGN
//! (WMTS) over it, OpenFreeMap's buildings raised in 3D (`vectors`), the sun of a summer evening casting their
//! shadows; its settings those a page's map has by default (the globe, the sky, `maxPitch` 70). By default
//! over Grenoble: a city in its mountains.

use isard_layers::xyz::{basemaps, geoplateforme};

/// The IGN terrain model (RGE ALTI and its fill-ins), raised by the geoid: the relief's options, as the SDK's
/// `terrain: { model: 'ign' }` (`isard_layers::relief::presets`)
pub(super) const TERRAIN: &str = r#"{"model":"ign"}"#;
/// The source tiles kept in memory for the levels cut from them
pub(super) const SOURCE_TILES: usize = 64;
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
    /// PLAN IGN served in Lambert-93 (JPEG), each Web Mercator tile drawn from its tiles there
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
