//! The relief: the altitudes of the ground, served as elevation tiles. What it is, not how it is drawn: the levels a
//! relief shows at on each body, whether its altitudes are raised by the geoid, the altitudes of a tile made ready
//! (`altitudes`), the copy of its tiles kept on the CPU (`kept`) and the altitude under a point the camera asks
//! (`Exaggerated`, `isard_map::ground::Ground`). Its tiles stream and are drawn by the graphic engine: which pages of
//! the renderer's pool hold altitudes is said here, the pool and its page tables are the renderer's
//! (`graphic_engine::renderer::pages`).

pub mod altitudes;
#[cfg(isard_api)]
pub mod api;
pub mod composed;
pub mod dted;
pub mod encodings;
pub mod grid;
pub mod kept;
pub mod presets;
pub mod source;

use glam::DVec2;
use isard_geodesy::body::Body;
use isard_map::ground::Ground;
use kept::KeptAltitudes;

/// Side of an elevation tile, altitudes
pub const SIDE: usize = 256;

/// Levels of the relief: coarser, it would not show; finer, even a 1 m grid (RGE ALTI) gains nothing at a 16 × 16 mesh
const MIN_LEVEL: u8 = 6;
const MAX_LEVEL: u8 = 15;

/// First and last levels of the relief of a body, `max_z` asked (the finest by default): from level 6 on the Earth,
/// as many levels coarser as the body's relief is larger for its size (it shows from further away: level 3 on the
/// Moon and Mars)
#[must_use]
pub fn terrain_levels(body: &Body, max_z: Option<u8>) -> (u8, u8) {
    let coarser = body.relief_scale().log2().round().clamp(0.0, f64::from(MIN_LEVEL));
    let min_z = MIN_LEVEL - coarser as u8;

    (min_z, max_z.unwrap_or(MAX_LEVEL).clamp(min_z, MAX_LEVEL))
}

/// Whether the altitudes of a relief are raised by the French geoid: when asked (not by default: the altitudes as
/// served), and only on the Earth, whose geoid it is
#[must_use]
pub fn terrain_geoid(geoid: Option<bool>, body: &Body) -> bool {
    geoid.unwrap_or(false) && body.is_earth()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_geoid_only_when_asked_and_on_the_earth() {
        assert!(!terrain_geoid(None, &Body::EARTH));
        assert!(terrain_geoid(Some(true), &Body::EARTH));
        assert!(!terrain_geoid(Some(false), &Body::EARTH));
        assert!(!terrain_geoid(Some(true), &Body::MOON));
        assert!(!terrain_geoid(Some(true), &Body::MARS));
    }

    #[test]
    fn relief_starts_coarser_on_smaller_bodies() {
        assert_eq!(terrain_levels(&Body::EARTH, None), (6, 15));
        assert_eq!(terrain_levels(&Body::EARTH, Some(3)), (6, 6));
        assert_eq!(terrain_levels(&Body::EARTH, Some(20)), (6, 15));
        assert_eq!(terrain_levels(&Body::MOON, Some(8)), (3, 8));
        assert_eq!(terrain_levels(&Body::MARS, Some(8)), (3, 8));

        // A body flatter than the Earth starts at level 6 all the same
        let flat = Body {
            relief: (-10.0, 10.0),
            ..Body::MOON
        };

        assert_eq!(terrain_levels(&flat, None), (6, 15));
    }

    #[test]
    fn the_camera_reads_the_altitude_exaggerated() {
        let mut altitudes = KeptAltitudes::new(0, 20);

        altitudes.install(
            isard_map::camera::tiles::TileId::new(0, 0, 0),
            vec![100.0; kept::KEPT_SIDE * kept::KEPT_SIDE].into_boxed_slice().into(),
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
