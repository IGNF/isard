//! Panoramas: the oriented images of a street-level panorama (a vehicle's cameras around one position, or a 360° photo:
//! one equirectangular camera) projected onto the scene. What the page sets (where the panorama is, how it is turned,
//! its cameras with their intrinsics and radial distortion), and each camera's matrix from the local frame of a view.
//! The engines sample the images over the screen

use glam::{DMat3, DMat4, DVec3};

/// Cameras of a panorama at most
pub use isard_graphic_engine::renderer::projections::panorama::CAMERAS;
/// Metres around the panorama its images color, seen from above (the street it was taken in)
pub const REACH_FROM_ABOVE: f64 = 40.0;
/// Numbers per camera given to `setPanorama`: rotation (9, row-major), position (3), focal x and y, center x and y,
/// skew, image width and height, principal point of the distortion x and y, its three coefficients, its limit
const CAMERA_NUMBERS: usize = 25;

/// A camera of the panorama, as given
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    /// Panorama frame to camera (x right, y down, z forward)
    pub rotation: DMat3,
    /// In the panorama frame, metres
    pub position: DVec3,
    /// Focal x, y, center x, y (pixels); a focal of 0: a 360° camera, its image equirectangular
    pub intrinsics: [f32; 4],
    /// Skew, width, height
    pub size: [f32; 3],
    /// Principal point of the distortion x, y, its r³ and r⁵ coefficients
    pub distortion: [f32; 4],
    /// The r⁷ coefficient and the square of the distortion's limit (`f32::MAX`: none)
    pub limits: [f32; 2],
}

/// What the page set: where the panorama is, how it is turned, its cameras
#[derive(Clone, Debug)]
pub struct Settings {
    /// Longitude, latitude (degrees), ellipsoidal height (metres)
    pub position: DVec3,
    /// Panorama frame to east, north, up
    pub rotation: DMat3,
    /// Its cameras (`CAMERAS` at most)
    pub cameras: Vec<Camera>,
    /// Metres of the backdrop sphere
    pub radius: f64,
    /// The images' opacity (0-1)
    pub opacity: f32,
}

impl Settings {
    /// From the page's numbers: at `lon`, `lat` (degrees) and `height` (metres above the ellipsoid), turned by
    /// `rotation` (9 numbers, row-major: its frame to east, north, up), its `cameras` (25 numbers each: rotation from
    /// the panorama frame, row-major, 9; position in it, 3; focal x, y; center x, y; skew; image width, height;
    /// principal point of the distortion x, y; its coefficients r³, r⁵, r⁷; its limit, pixels), a backdrop sphere of
    /// `radius` metres, at `opacity`
    ///
    /// # Errors
    ///
    /// When `rotation` holds fewer than 9 numbers
    pub fn new(
        (lon, lat, height): (f64, f64, f64),
        rotation: &[f64],
        cameras: &[f64],
        radius: f64,
        opacity: f32,
    ) -> Result<Self, &'static str> {
        let matrix = |m: &[f64]| DMat3::from_cols_array(&[m[0], m[3], m[6], m[1], m[4], m[7], m[2], m[5], m[8]]);

        if rotation.len() < 9 {
            return Err("setPanorama: a rotation of 9 numbers expected");
        }

        let cameras = cameras
            .as_chunks::<CAMERA_NUMBERS>()
            .0
            .iter()
            .take(CAMERAS)
            .map(|c| Camera {
                rotation: matrix(&c[..9]),
                position: DVec3::new(c[9], c[10], c[11]),
                intrinsics: [c[12], c[13], c[14], c[15]].map(|v| v as f32),
                size: [c[16], c[17], c[18]].map(|v| v as f32),
                distortion: [c[19], c[20], c[21], c[22]].map(|v| v as f32),
                // The r⁷ coefficient, the square of the limit (none: no limit)
                limits: [
                    c[23] as f32,
                    if c[24] > 0.0 { (c[24] * c[24]) as f32 } else { f32::MAX },
                ],
            })
            .collect();

        Ok(Self {
            position: DVec3::new(lon, lat, height),
            rotation: matrix(rotation),
            cameras,
            radius: if radius.is_finite() && radius > 0.0 {
                radius
            } else {
                1000.0
            },
            opacity: opacity.clamp(0.0, 1.0),
        })
    }

    /// Each camera's matrix from the local frame's offsets to the panorama (pixels) to the camera (metres), through
    /// east-north-up, the panorama frame, the camera; `to_enu` takes the local frame to the panorama's east-north-up
    /// frame (metres)
    #[must_use]
    pub fn camera_matrices(&self, to_enu: &DMat4) -> Vec<DMat4> {
        let offset = DMat4::from_mat3(DMat3::from_cols(
            to_enu.x_axis.truncate(),
            to_enu.y_axis.truncate(),
            to_enu.z_axis.truncate(),
        ));

        self.cameras
            .iter()
            .map(|c| {
                let rotation = c.rotation * self.rotation.transpose();

                DMat4::from_mat3(rotation) * DMat4::from_translation(-(self.rotation * c.position)) * offset
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cameras_from_numbers() {
        let identity = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let camera: Vec<f64> = identity
            .iter()
            .copied()
            .chain([
                0.0, 0.0, 2.0, 1000.0, 1000.0, 960.0, 540.0, 0.0, 1920.0, 1080.0, 960.0, 540.0,
            ])
            .chain([0.0, 0.0, 0.0, 0.0])
            .collect();
        let s = Settings::new((2.0, 48.0, 50.0), &identity, &camera, f64::NAN, 2.0).expect("a rotation");

        assert_eq!(s.cameras.len(), 1);
        assert_eq!(s.cameras[0].limits[1], f32::MAX);
        assert!((s.radius - 1000.0).abs() < 1e-12 && (s.opacity - 1.0).abs() < 1e-6);
        assert!(Settings::new((0.0, 0.0, 0.0), &[1.0], &[], 1.0, 1.0).is_err());

        // A camera 2 m up the panorama: a point 2 m up is its origin
        let m = s.camera_matrices(&DMat4::IDENTITY)[0];

        assert!(m.transform_point3(DVec3::new(0.0, 0.0, 2.0)).length() < 1e-12);
    }
}
