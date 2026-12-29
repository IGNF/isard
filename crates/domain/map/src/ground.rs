//! What the camera and its navigation ask of the map about the ground: the relief's altitude under a point, from the
//! copy of its tiles kept on the CPU. Implemented by the relief's layer; the renderer's measures of what it drew (the
//! depth copy, the probes) are `navigation::Probes`. And what the map's loop asks of a raster layer and of the relief
//! besides a layer's contract (`Raster`, `Relief`): the map is under the layers, so it reads theirs through these.
//!
//! - `kept`: the copy of each elevation tile kept on the CPU and what the map reads of them (`KeptAltitudes`)
//! - `pyramid`: a tiled source's tiles as the quadtree the engine streams (`XyzSource`), a tile as a node of it
//! - `tiles`: the tiles the ground is drawn over where no raster layer gives them (`GroundTiles`)

pub mod kept;
pub mod pyramid;
pub mod tiles;

use crate::camera::tiles::TileId;
use crate::map::layer::Layer;
use glam::DVec2;
use isard_graphic_engine::renderer::frame;
use isard_graphic_engine::renderer::ground::GroundSource;
use isard_graphic_engine::renderer::ground_pages::{Cut, MaskPages};
use isard_graphic_engine::renderer::pages::{Pool, SourcePages};
use kept::KeptAltitudes;
use serde::{Deserialize, Serialize};

/// The relief's altitude under a point, without waiting for the GPU
pub trait ReliefAltitude {
    /// The relief's altitude at a Mercator point (metres, exaggeration included), from the copy of its tiles kept on
    /// the CPU; None without relief or before its tiles
    fn relief_at(&self, m: DVec2) -> Option<f64>;
}

/// What an altitude is above: `'ground'`, `'sea'` or `'ellipsoid'`
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(isard_api, api(rename_all = "lowercase"))]
pub enum AltitudeReference {
    /// Metres above the ground: the relief, as drawn
    #[default]
    Ground,
    /// Metres above the sea: the geoid, where the relief draws it
    Sea,
    /// Metres above the ellipsoid (a GNSS height, the heights of 3D Tiles)
    Ellipsoid,
}

impl AltitudeReference {
    /// The reference of this name, as the page gives it; None for a name that is none
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "ground" => Some(Self::Ground),
            "sea" => Some(Self::Sea),
            "ellipsoid" => Some(Self::Ellipsoid),
            _ => None,
        }
    }

    /// The altitude above this reference of an object `above_the_sea` metres above the sea at a longitude and a latitude
    /// (an IFC site's elevation); on the ground, 0: the object stands on it
    #[must_use]
    pub fn of_sea_altitude(self, above_the_sea: f64, (lon, lat): (f64, f64)) -> f64 {
        match self {
            Self::Ground => 0.0,
            Self::Sea => above_the_sea,
            Self::Ellipsoid => above_the_sea + isard_geodesy::geoid::height(lon, lat),
        }
    }

    /// Where an altitude above it is counted from (metres): `ground` the relief's altitude as drawn, `sea` the sea
    /// level's (`sea_level`), each read only for its own reference
    pub fn origin(self, ground: impl FnOnce() -> f64, sea: impl FnOnce() -> f64) -> f64 {
        match self {
            Self::Ground => ground(),
            Self::Sea => sea(),
            Self::Ellipsoid => 0.0,
        }
    }
}

/// The relief's altitude under a point as the camera reads it: the kept altitudes times the vertical exaggeration
pub struct Exaggerated<'a> {
    /// The relief's kept altitudes; None without relief
    pub altitudes: Option<&'a KeptAltitudes>,
    /// Its vertical exaggeration (1: true relief)
    pub exaggeration: f32,
}

impl ReliefAltitude for Exaggerated<'_> {
    fn relief_at(&self, m: DVec2) -> Option<f64> {
        self.altitudes?.altitude(m).map(|h| h * f64::from(self.exaggeration))
    }
}

/// What the map's loop asks of a raster layer besides a layer's contract (`Layer::ground_source`): its tiles as the
/// ground draws them (`GroundSource`), whether it is on the ground, the pages a 3D layer drapes, its pool's size, its
/// mask of data
pub trait Raster: GroundSource {
    /// Whether the ground draws it; else it only gives its tiles to the layers it is draped on
    fn on_ground(&self) -> bool;

    /// Its tiles as a layer it is draped on reads them
    fn pages(&self) -> SourcePages<'_>;

    /// What its pool holds on the GPU (bytes), whole from its creation
    fn pool_bytes(&self) -> usize;

    /// Loads these tiles besides its view's (the tiles of the layer it cuts, the relief round an observer)
    fn set_around(&mut self, tiles: Vec<TileId>);

    /// Shows it in these columns of the canvas only (device pixels: its side of a swipe)
    fn set_columns(&mut self, columns: [f32; 2]);

    /// The mask of data that cuts it: the other layer's id, and where that layer's tiles keep this one
    fn data_mask(&self) -> Option<(u32, Cut)>;

    /// Whether `pool` (its mask's tiles) changed since it read them (`set_mask_pages`)
    fn mask_changed(&self, pool: &Pool) -> bool;

    /// Gives it the pages of its mask, none while its mask has none
    fn set_mask_pages(&mut self, pages: Option<MaskPages>);

    /// The frame's draws are recorded: asks for another frame while its tiles load or fade
    fn finish(&self);
}

/// What the map asks of its relief: a raster layer whose tiles are altitudes, a copy of them kept on the CPU
pub trait Relief: Raster + Layer {
    /// The copy of its tiles kept on the CPU; none before its first tile
    fn kept_altitudes(&self) -> Option<&KeptAltitudes>;

    /// Another number each time its tiles change
    fn generation(&self) -> u64;

    /// Whether its altitudes, above the sea, are raised by the geoid's height to heights above the ellipsoid
    fn raised_by_geoid(&self) -> bool;
}

/// The relief's altitude under a point as the camera reads it (`ReliefAltitude`), from a map's `terrain`: a function of
/// the field alone, so that the camera's state (`nav`) stays free to move by it
#[must_use]
pub fn relief_ground<R: Relief>(terrain: &Option<(R, f32)>) -> Exaggerated<'_> {
    Exaggerated {
        altitudes: terrain.as_ref().and_then(|(source, _)| source.kept_altitudes()),
        exaggeration: terrain.as_ref().map_or(1.0, |(_, exaggeration)| *exaggeration),
    }
}

/// Where a frame's `relief` draws the sea level at a position in degrees (metres, exaggeration included): at the geoid,
/// when the relief's altitudes are raised by it to heights above the ellipsoid (`Relief::raised_by_geoid`); else at 0,
/// where a relief left as served, or a map without one, has it. An altitude above the sea is drawn from there
#[must_use]
pub fn sea_level<A: ?Sized>(relief: Option<frame::Relief<'_, A>>, lon: f64, lat: f64) -> f64 {
    relief.filter(|relief| relief.raised_by_geoid).map_or(0.0, |relief| {
        isard_geodesy::geoid::height(lon, lat) * f64::from(relief.exaggeration)
    })
}

/// The relief as the layers read it for a frame (`frame::Relief`; None before its first tile), from the map's
/// relief `source` and its `exaggeration`: its pages, its exaggeration, its altitudes kept on the CPU
#[must_use]
pub fn frame_relief<R: Relief>(source: &R, exaggeration: f32) -> Option<frame::Relief<'_, KeptAltitudes>> {
    Some(frame::Relief {
        pages: source.pages(),
        exaggeration,
        altitudes: source.kept_altitudes()?,
        raised_by_geoid: source.raised_by_geoid(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use kept::KEPT_SIDE;

    #[test]
    fn an_altitude_above_the_sea_is_given_above_each_reference() {
        // Fort-de-France: the sea 38.25 m under the ellipsoid (PROJ, RAMART2016)
        let above = |reference: AltitudeReference| reference.of_sea_altitude(100.0, (-61.07, 14.6));

        assert!(above(AltitudeReference::Ground).abs() < 1e-9);
        assert!((above(AltitudeReference::Sea) - 100.0).abs() < 1e-9);
        assert!((above(AltitudeReference::Ellipsoid) - 61.75).abs() < 0.5);
    }

    #[test]
    fn an_altitude_is_counted_from_the_ground_the_sea_or_the_ellipsoid() {
        // Fort-de-France: a hill of 60 m drawn, the geoid 38.25 m under the ellipsoid (PROJ, RAMART2016)
        let from = |reference: AltitudeReference| reference.origin(|| 60.0, || -38.25);

        assert_eq!(from(AltitudeReference::Ground), 60.0);
        assert_eq!(from(AltitudeReference::Sea), -38.25);
        assert_eq!(from(AltitudeReference::Ellipsoid), 0.0);
    }

    #[test]
    fn the_camera_reads_the_altitude_exaggerated() {
        let mut altitudes = KeptAltitudes::new(0, 20);

        altitudes.install(
            TileId::new(0, 0, 0),
            vec![100.0; KEPT_SIDE * KEPT_SIDE].into_boxed_slice().into(),
        );

        let exaggerated = Exaggerated {
            altitudes: Some(&altitudes),
            exaggeration: 1.5,
        };

        assert_eq!(exaggerated.relief_at(DVec2::splat(0.5)), Some(150.0));
        assert_eq!(
            Exaggerated {
                altitudes: None,
                exaggeration: 1.0
            }
            .relief_at(DVec2::splat(0.5)),
            None
        );
    }
}
