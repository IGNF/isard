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
use isard_graphic_engine::renderer::draping::{Cut, MaskPages};
use isard_graphic_engine::renderer::ground::GroundSource;
use isard_graphic_engine::renderer::pages::{Pool, SourcePages};
use kept::KeptAltitudes;

/// The relief's altitude under a point, without waiting for the GPU
pub trait Ground {
    /// The relief's altitude at a Mercator point (metres, exaggeration included), from the copy of its tiles kept on
    /// the CPU; None without relief or before its tiles
    fn relief_at(&self, m: DVec2) -> Option<f64>;
}

/// The relief's altitude under a point as the camera reads it: the kept altitudes times the vertical exaggeration
pub struct Exaggerated<'a> {
    /// The relief's kept altitudes; None without relief
    pub altitudes: Option<&'a KeptAltitudes>,
    /// Its vertical exaggeration (1: true relief)
    pub exaggeration: f32,
}

impl Ground for Exaggerated<'_> {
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
}

/// The relief's altitude under a point as the camera reads it (`Ground`), from a map's `terrain`: a function of the
/// field alone, so that the camera's state (`nav`) stays free to move by it
#[must_use]
pub fn relief_ground<R: Relief>(terrain: &Option<(R, f32)>) -> Exaggerated<'_> {
    Exaggerated {
        altitudes: terrain.as_ref().and_then(|(source, _)| source.kept_altitudes()),
        exaggeration: terrain.as_ref().map_or(1.0, |(_, exaggeration)| *exaggeration),
    }
}

/// The relief as the layers read it for a frame (`isard_graphic_engine::renderer::frame::Relief`), from the map's
/// relief `source` and its `exaggeration`: its pages, its exaggeration, its altitudes kept on the CPU
#[must_use]
pub fn frame_relief<R: Relief>(
    source: &R,
    exaggeration: f32,
) -> Option<isard_graphic_engine::renderer::frame::Relief<'_, KeptAltitudes>> {
    Some(isard_graphic_engine::renderer::frame::Relief {
        pages: source.pages(),
        exaggeration,
        altitudes: source.kept_altitudes()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use kept::KEPT_SIDE;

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
