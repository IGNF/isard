//! The clipping volume (`setClipVolume`): a box, a cylinder or a prism on a polygon set on the map (its foot's position,
//! its size in metres) outside which, or inside which, the 3D layers are cut (the models, the 3D Tiles and their
//! splats, the extrusions, the point clouds: `Material::clipped`, `compute::Kernel::clipped`); the ground and the flat layers stay whole. Each frame it goes into the
//! view's uniforms in the local frame (`Clip`, `in_view`), where every 3D layer's fragments test it (`clipped` in
//! `view.wgsl`; a point cloud's vertices): the camera's pass, the sun's shadows and the picking pass cut alike, what
//! measures the scene as it stands (a probe, a viewshed) not. The faces seen from behind through the cut, the inside
//! of closed meshes, are filled with the sections' color. Every backend's: wgpu's, Metal's.

use crate::view::camera::View;
use glam::{DVec2, DVec3};
use isard_graphic_engine::renderer::view::{Clip, NO_CLIP};

/// The vertices a polygon keeps at most (`view.wgsl`'s `clip`; the page's handles keep as many, `POLYGON` in
/// `packages/typescript/src/analysis/clip-volume.ts`)
pub const POLYGON: usize = 16;

/// What the volume is, across and along its heading
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// Half its width and length
    Box(DVec2),
    /// Its radius
    Cylinder {
        /// Metres
        radius: f64,
    },
    /// Its vertices east and north of its foot's center (metres)
    Polygon(Vec<DVec2>),
}

/// A clipping volume as the page set it
#[derive(Clone, Debug, PartialEq)]
pub struct ClipVolume {
    /// Longitude, latitude (degrees) of its foot's center, the foot's altitude (metres)
    pub foot: DVec3,
    /// The altitude above the relief (else above the ellipsoid)
    pub ground: bool,
    /// Metres up
    pub height: f64,
    /// Radians clockwise from north of a box's length
    pub heading: f64,
    /// Its shape
    pub shape: Shape,
    /// What is inside cut (else what is outside)
    pub inside: bool,
    /// The sections' color (RGB 0-1), or none: the cut left open
    pub section: Option<[f32; 3]>,
}

impl ClipVolume {
    /// The page's numbers (`setClipVolume`): `values` its foot's longitude, latitude (degrees) and altitude (metres),
    /// its width, length and height (metres; a cylinder's width its diameter), its heading (degrees clockwise from
    /// north of a box's length), 1 to cut what is inside it (else what is outside), 1 for an altitude above the relief
    /// (else above the ellipsoid), its shape (0 a box, 1 a cylinder, 2 a prism on a polygon); `polygon` the polygon's
    /// vertices east and north of its foot's center (metres, `POLYGON` at most); `section` the color of the faces the
    /// cut opens (RGB 0-1), empty to leave them open. None unless `values` holds those ten numbers
    #[must_use]
    pub fn from_page(values: &[f64], polygon: &[f64], section: &[f32]) -> Option<Self> {
        let &[
            lon,
            lat,
            altitude,
            width,
            length,
            height,
            heading,
            inside,
            ground,
            shape,
        ] = values
        else {
            return None;
        };
        let shape = match shape as u32 {
            1 => Shape::Cylinder {
                radius: width.abs() / 2.0,
            },
            2 => Shape::Polygon(
                polygon
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .take(POLYGON)
                    .map(|&[x, y]| DVec2::new(x, y))
                    .collect(),
            ),
            _ => Shape::Box(DVec2::new(width, length).abs() / 2.0),
        };

        Some(Self {
            foot: DVec3::new(lon, lat, altitude),
            ground: ground > 0.5,
            height: height.abs(),
            // A polygon's vertices are east and north
            heading: if matches!(shape, Shape::Polygon(_)) {
                0.0
            } else {
                heading.to_radians()
            },
            shape,
            inside: inside > 0.5,
            section: <[f32; 3]>::try_from(section).ok(),
        })
    }

    /// The volume in `view`'s local frame, `ground` the relief's altitude at its foot (metres, 0 without)
    #[must_use]
    pub fn in_view(&self, view: &View, ground: f64) -> Clip {
        let center = DVec3::new(self.foot.x, self.foot.y, self.foot.z + self.height / 2.0 + ground);
        // Its east, north and up axes in the local frame, scaled to its pixels per metre
        let frame = view.enu_matrix(center);
        let (e, n, u) = (
            frame.x_axis.truncate(),
            frame.y_axis.truncate(),
            frame.z_axis.truncate(),
        );
        let (sin, cos) = self.heading.sin_cos();
        // Across and along its heading, up
        let axes = [e * cos - n * sin, e * sin + n * cos, u];
        let scale = e.length();
        let at = frame.w_axis.truncate();
        let uniform = |v: DVec3, half: f64| {
            let length = v.length();
            let unit = v / length.max(1e-12);

            [unit.x as f32, unit.y as f32, unit.z as f32, (half * length) as f32]
        };
        let [r, g, b] = self.section.unwrap_or_default();
        let (half, kind, vertices) = match &self.shape {
            Shape::Box(half) => (*half, 0.0, &[][..]),
            Shape::Cylinder { radius } => (DVec2::splat(*radius), 1.0, &[][..]),
            Shape::Polygon(vertices) => (DVec2::ZERO, 2.0, &vertices[..]),
        };
        let mut clip = NO_CLIP;

        clip[0] = [
            at.x as f32,
            at.y as f32,
            at.z as f32,
            if self.inside { 2.0 } else { 1.0 },
        ];
        clip[1] = uniform(axes[0], half.x);
        clip[2] = uniform(axes[1], half.y);
        clip[3] = uniform(axes[2], self.height / 2.0);
        clip[4] = [r, g, b, if self.section.is_some() { 1.0 } else { 0.0 }];
        clip[5] = [kind, vertices.len() as f32, 0.0, 0.0];
        // The polygon's vertices in local units, two a slot
        for (k, v) in vertices.iter().enumerate() {
            let slot = &mut clip[6 + k / 2];
            let offset = 2 * (k % 2);

            slot[offset] = (v.x * scale) as f32;
            slot[offset + 1] = (v.y * scale) as f32;
        }

        clip
    }
}

/// Whether `clip` cuts anything (a volume's mode in its first slot: `NO_CLIP` none)
#[must_use]
pub fn cuts(clip: &Clip) -> bool {
    clip[0][3] != 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pages_numbers_make_a_volume_or_none() {
        assert_eq!(ClipVolume::from_page(&[2.0, 48.0, 0.0], &[], &[]), None);

        let boxed = ClipVolume::from_page(
            &[2.0, 48.0, 5.0, 30.0, -20.0, -12.0, 90.0, 1.0, 1.0, 0.0],
            &[],
            &[1.0, 0.5],
        )
        .expect("a box");

        // Its sizes taken as lengths, its heading in radians, a section color of three components only
        assert_eq!(boxed.shape, Shape::Box(DVec2::new(15.0, 10.0)));
        assert_eq!((boxed.height, boxed.inside, boxed.ground), (12.0, true, true));
        assert!((boxed.heading - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        assert_eq!(boxed.section, None);

        let cylinder = ClipVolume::from_page(&[2.0, 48.0, 0.0, 8.0, 0.0, 3.0, 0.0, 0.0, 0.0, 1.0], &[], &[]);

        assert_eq!(cylinder.map(|v| v.shape), Some(Shape::Cylinder { radius: 4.0 }));
    }

    #[test]
    fn a_polygon_keeps_its_first_vertices_and_no_heading() {
        let vertices: Vec<f64> = (0..40).map(f64::from).collect();
        let polygon = ClipVolume::from_page(&[2.0, 48.0, 0.0, 0.0, 0.0, 3.0, 45.0, 1.0, 0.0, 2.0], &vertices, &[])
            .expect("a prism");
        let Shape::Polygon(kept) = &polygon.shape else {
            panic!("a polygon");
        };

        assert_eq!(kept.len(), POLYGON);
        assert_eq!(kept[1], DVec2::new(2.0, 3.0));
        assert_eq!(polygon.heading, 0.0);
    }

    #[test]
    fn nothing_is_cut_without_a_volume() {
        assert!(!cuts(&NO_CLIP));

        let mut clip = NO_CLIP;

        clip[0][3] = 1.0;
        assert!(cuts(&clip));
    }
}
