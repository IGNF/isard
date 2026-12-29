//! Technique · streaming: the volume a view sees, tested against bounding spheres and against sample points. It does
//! not know what the volumes hold.

use glam::{DMat4, DVec3, DVec4};

/// The six planes of the frustum as bits, in the order left, right, bottom, top, near, far (`Frustum::cover`)
pub const ALL_PLANES: u8 = 0b11_1111;

/// The frustum's planes without the far one
pub const NO_FAR_PLANE: u8 = 0b01_1111;

/// The volume a view sees, as the six planes built from the caller's view matrix. The traversals of the 3D Tiles, of
/// the point clouds and of the models test their bounding volumes against it. `cover` and `reaches_points` test
/// points against the same planes, in the clip cube of that matrix, for the tiles in view and the relief's blocks
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frustum {
    /// Left, right, bottom, top, near, far, normalized, inside when `dot(n, p) + w >= 0`
    pub planes: [DVec4; 6],
}

impl Frustum {
    /// The frustum of a view's matrix `view_proj` (OpenGL's clip cube), in the frame of the points that matrix takes
    #[must_use]
    pub fn of_matrix(view_proj: &DMat4) -> Self {
        let m = view_proj.transpose();
        let (r0, r1, r2, r3) = (m.x_axis, m.y_axis, m.z_axis, m.w_axis);

        Self {
            planes: [r3 + r0, r3 - r0, r3 + r1, r3 - r1, r3 + r2, r3 - r2].map(|p| p / p.truncate().length()),
        }
    }

    /// Whether the sphere at `center` of `radius` is not wholly behind one of the planes
    #[must_use]
    pub fn reaches_sphere(&self, center: DVec3, radius: f64) -> bool {
        !self.planes.iter().any(|p| p.truncate().dot(center) + p.w < -radius)
    }

    /// Which planes of `planes` the point is beyond, in the clip cube of `view_proj`, one bit each as in `ALL_PLANES`
    #[inline]
    fn beyond(view_proj: &DMat4, point: DVec3, planes: u8) -> u8 {
        let c = *view_proj * point.extend(1.0);

        (u8::from(c.x < -c.w)
            | u8::from(c.x > c.w) << 1
            | u8::from(c.y < -c.w) << 2
            | u8::from(c.y > c.w) << 3
            | u8::from(c.z < -c.w) << 4
            | u8::from(c.z > c.w) << 5)
            & planes
    }

    /// Whether sample points may be in the frustum of `view_proj`, tested against some of its planes (`ALL_PLANES`).
    /// The test is conservative, the points being out only when all are beyond the same plane
    #[inline]
    #[must_use]
    pub fn reaches_points(view_proj: &DMat4, points: &[DVec3], planes: u8) -> bool {
        // One bit per plane, kept while every point is beyond it
        let mut outside = planes;

        for p in points {
            outside &= Self::beyond(view_proj, *p, planes);
            if outside == 0 {
                return true;
            }
        }

        false
    }

    /// The answer of `reaches_points`, and whether every point is inside all of `planes`. A block of a quadtree whose
    /// points are all inside is in view whole, so nothing in it has to be tested again
    #[inline]
    #[must_use]
    pub fn cover(view_proj: &DMat4, points: &[DVec3], planes: u8) -> (bool, bool) {
        // One bit per plane, kept while every point is beyond it
        let mut outside = planes;
        // The planes some point is beyond
        let mut crossed = 0;

        for p in points {
            let bits = Self::beyond(view_proj, *p, planes);

            outside &= bits;
            crossed |= bits;
        }

        (outside == 0, crossed == 0)
    }
}
