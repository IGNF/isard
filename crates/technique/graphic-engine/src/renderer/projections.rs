//! Images projected onto the scene, drawn over the frame once the layers are: a panorama's images (`panorama`), a
//! projector's (`projectors`), an image laid on four corners (`quads`). Each is a list of one draw and its resources in
//! the GPU's memory, set by numbers (matrices, corners, an opacity) and the page's images; what they show and where
//! (a panorama's calibration, a drone's camera) is the imagery layers'. Over the screen, the panorama and the
//! projectors read the camera's depth of the solid scene back into the local frame (deferred projective texturing):
//! one pass whatever the layers, none of whose shaders knows them. What they share: the page's image copied
//! (`Picture`), a quad's projective texture coordinates.

pub mod panorama;
pub mod projectors;
pub mod quads;

use glam::DVec3;
use isard_rhi::memory::{Gpu, Image, ImageSource};

/// The page's image a projector or a quad shows (a video's frame, a photo), in the GPU's memory (`Gpu::picture`): made
/// at the image's size, made again when its size changes (a stream's resolution, another photo) or its kind (a still
/// photo gets mipmaps, seen from afar without shimmering; a video's frames, copied at each one, do not)
pub struct Picture {
    image: Image,
    size: (u32, u32),
    still: bool,
}

impl Picture {
    /// Copies `source`, `size` texels, into `picture`, made first when there is none or it does not fit
    ///
    /// # Errors
    ///
    /// When the image is empty or passes the GPU's largest texture, or the GPU copies no image of its kind
    pub fn copy(
        gpu: &dyn Gpu,
        picture: &mut Option<Self>,
        source: ImageSource<'_>,
        size: (u32, u32),
    ) -> Result<(), String> {
        let still = !source.is_video_frame();

        if picture.as_ref().is_none_or(|p| p.size != size || p.still != still) {
            *picture = Some(Self {
                image: gpu.picture(size, still)?,
                size,
                still,
            });
        }
        if let Some(picture) = picture {
            gpu.copy_image(source, &picture.image, 0)?;
        }

        Ok(())
    }

    /// Its image in the GPU's memory
    #[must_use]
    pub fn image(&self) -> &Image {
        &self.image
    }
}

/// The `q` of a quad's corners (in order round it, in a plane): its texture coordinates multiplied by them, and divided
/// back per pixel, lay the image as the plane in perspective, not broken along the diagonal the quad is drawn with. Each
/// corner's distance to where the diagonals cross, over the opposite corner's, plus one; 1 for a corner of a quad with
/// no crossing (flat, or folded)
#[must_use]
pub fn projective(corners: [DVec3; 4]) -> [f64; 4] {
    let [a, b, c, d] = corners;
    // The diagonals a → c and b → d, where they come nearest
    let (u, v, w) = (c - a, d - b, a - b);
    let (uu, uv, vv, uw, vw) = (u.dot(u), u.dot(v), v.dot(v), u.dot(w), v.dot(w));
    let det = uu * vv - uv * uv;

    if det <= 1e-12 * uu * vv {
        return [1.0; 4];
    }

    let s = (uv * vw - vv * uw) / det;
    let t = (uu * vw - uv * uw) / det;

    if !(0.0..=1.0).contains(&s) || !(0.0..=1.0).contains(&t) {
        return [1.0; 4];
    }

    let distance = [s, t, 1.0 - s, 1.0 - t];

    std::array::from_fn(|i| {
        let opposite = distance[(i + 2) % 4];

        if opposite > 1e-9 {
            (distance[i] + opposite) / opposite
        } else {
            1.0
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trapezoid_lays_its_image_in_perspective() {
        // A rectangle: the same q at each corner
        let rectangle = [DVec3::ZERO, DVec3::X * 2.0, DVec3::new(2.0, 1.0, 0.0), DVec3::Y];

        assert!(projective(rectangle).iter().all(|q| (q - 2.0).abs() < 1e-9));

        // A trapezoid, its top twice as long as its bottom (a rectangle seen at an angle): the middle of the image,
        // interpolated along a diagonal and divided by q, where the diagonals cross
        let trapezoid = [
            DVec3::new(0.0, 1.0, 0.0),
            DVec3::new(4.0, 1.0, 0.0),
            DVec3::new(3.0, 0.0, 0.0),
            DVec3::new(1.0, 0.0, 0.0),
        ];
        let q = projective(trapezoid);
        let (uv0, uv2) = ([0.0, 0.0], [1.0, 1.0]);
        // The crossing is 2/3 of the way from corner 0 to corner 2
        let f = 2.0 / 3.0;
        let mixed = |i: usize| (uv0[i] * q[0] * (1.0 - f) + uv2[i] * q[2] * f) / (q[0] * (1.0 - f) + q[2] * f);

        assert!((mixed(0) - 0.5).abs() < 1e-9 && (mixed(1) - 0.5).abs() < 1e-9);
    }
}
