//! The camera that frames a box: a ground box (its corners at an altitude) or a box in space (from a bottom to a top
//! altitude), at a pitch and a bearing, within the viewport less a padding. The zoom searched (a box only grows on
//! screen as the camera comes closer), the camera turning around the box's middle at the altitude it will hold there
//! (the relief's under it: the box framed as the camera will see it once set).

use super::{Camera, View};
use glam::DVec2;
use isard_geodesy::crs::{lon_lat, mercator};

/// Halvings of the zoom's range searched: far finer than a pixel, at no visible cost
const STEPS: u32 = 40;

/// A box to frame: longitudes and latitudes (degrees), and its altitudes (metres; both the same for a ground box)
#[derive(Clone, Copy, Debug)]
pub struct FitBox {
    /// Its western longitude (degrees)
    pub west: f64,
    /// Its southern latitude (degrees)
    pub south: f64,
    /// Its eastern longitude (degrees)
    pub east: f64,
    /// Its northern latitude (degrees)
    pub north: f64,
    /// Its lowest altitude (metres above the ellipsoid)
    pub bottom: f64,
    /// Its highest altitude (metres above the ellipsoid)
    pub top: f64,
}

/// Room left around the box (CSS pixels): top, right, bottom, left
pub type Padding = [f64; 4];

impl Camera {
    /// A copy of this camera framing `fit` within the viewport less `padding`, at `pitch` and `bearing` (degrees):
    /// centred on the box's middle, turning around it at `elevation` (metres: the ground there, which the camera
    /// will follow), as close as all its corners stay inside. None for a box that is not one (not finite, or west
    /// past east, south past north)
    #[must_use]
    pub fn fitted(&self, fit: FitBox, padding: Padding, pitch: f64, bearing: f64, elevation: f64) -> Option<Self> {
        let FitBox {
            west,
            south,
            east,
            north,
            bottom,
            top,
        } = fit;

        if ![west, south, east, north, bottom, top, pitch, bearing, elevation]
            .iter()
            .all(|v| v.is_finite())
            || west > east
            || south > north
        {
            return None;
        }

        let (min, max) = (mercator(west, north), mercator(east, south));
        let middle = lon_lat((min + max) / 2.0);
        let corners: Vec<(DVec2, f64)> = [min.x, max.x]
            .into_iter()
            .flat_map(|x| [min.y, max.y].map(|y| DVec2::new(x, y)))
            .flat_map(|m| [bottom.min(top), bottom.max(top)].map(|h| (m, h)))
            .collect();
        let mut camera = self.clone();

        camera.first_person = None;
        camera.elevation = elevation;

        let fits = |camera: &mut Self, zoom: f64| {
            camera.set_view(middle.x, middle.y, zoom, pitch, bearing);

            let view = camera.view();

            corners.iter().all(|&(m, h)| inside(camera, &view, m, h, padding))
        };
        let (mut lo, mut hi) = (self.min_zoom, self.max_zoom);

        // The farthest zoom does not fit either (a box larger than the world from any distance): the farthest
        if !fits(&mut camera, lo) {
            camera.set_view(middle.x, middle.y, lo, pitch, bearing);

            return Some(camera);
        }
        for _ in 0..STEPS {
            let zoom = f64::midpoint(lo, hi);

            if fits(&mut camera, zoom) {
                lo = zoom;
            } else {
                hi = zoom;
            }
        }
        camera.set_view(middle.x, middle.y, lo, pitch, bearing);

        Some(camera)
    }
}

/// Whether a Mercator point at an altitude (metres) is seen within the viewport less the padding: in front of the
/// camera, on the side of the globe facing it
fn inside(camera: &Camera, view: &View, m: DVec2, altitude: f64, [top, right, bottom, left]: Padding) -> bool {
    // On the copy of the world nearest to the center
    let (ground, up) = view.ground_and_up(m, -(m.x - camera.center.x).round());

    if view.globe.factor > 0.0 && !view.faces_camera(ground) {
        return false;
    }

    let clip = view.view_proj * (ground + up * altitude * view.pixels_per_metre_at(m)).extend(1.0);

    if clip.w <= 0.0 {
        return false;
    }

    let x = f64::midpoint(clip.x / clip.w, 1.0) * camera.width;
    let y = f64::midpoint(-clip.y / clip.w, 1.0) * camera.height;

    x >= left && x <= camera.width - right && y >= top && y <= camera.height - bottom
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_past_180_degrees_is_framed_as_the_same_one_away_from_the_antimeridian() {
        let mut camera = Camera::new(2.35, 48.85, 5.0);

        (camera.width, camera.height) = (1200.0, 800.0);

        let framed = |west: f64, east: f64| {
            let fit = FitBox {
                west,
                south: -19.0,
                east,
                north: -16.0,
                bottom: 0.0,
                top: 0.0,
            };

            camera.fitted(fit, [20.0; 4], 0.0, 0.0, 0.0).expect("a box")
        };
        let ordinary = framed(8.15, 11.85);

        // Across the antimeridian, then in longitudes from 0° to 360°
        for (west, east) in [(178.15, 181.85), (268.15, 271.85)] {
            let camera = framed(west, east);
            let from_middle = lon_lat(camera.center).x - f64::midpoint(west, east);

            assert!((camera.zoom - ordinary.zoom).abs() < 1e-6, "{west}: {}", camera.zoom);
            assert!(
                (from_middle - 360.0 * (from_middle / 360.0).round()).abs() < 1e-9,
                "{west}"
            );
        }
    }
}
