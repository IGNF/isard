//! The clipping box (`setClipBox`): a box set on the map (its foot's position, its size in metres, its heading) outside
//! which, or inside which, the 3D layers are cut (the models, the 3D Tiles, the extrusions, the point clouds); the
//! ground and the flat layers stay whole. Each frame it goes into the view's uniforms in the local frame (`Clip`),
//! where every 3D layer's fragments test it (`clipped` in `view.wgsl`): the camera's pass, the sun's shadows and the
//! picking pass cut alike, what measures the scene as it stands (a probe, a viewshed) not. The faces seen from behind
//! through the cut, the inside of closed meshes, are filled with the sections' color.

use super::Engine;
use crate::render::view::{Clip, NO_CLIP};
use geo::view::camera::View;
use glam::DVec3;
use wasm_bindgen::prelude::*;

/// A clipping box as the page set it
pub struct ClipBox {
    /// Longitude, latitude (degrees) of its foot's center, the foot's altitude (metres)
    foot: DVec3,
    /// The altitude above the relief (else above the ellipsoid)
    ground: bool,
    /// Its half width (across its heading), half length (along it) and half height, metres
    half: DVec3,
    /// Radians clockwise from north of its length
    heading: f64,
    /// What is inside cut (else what is outside)
    inside: bool,
    /// The sections' color (RGB 0-1), or none: the cut left open
    section: Option<[f32; 3]>,
}

impl ClipBox {
    /// The box in `view`'s local frame, `ground` the relief's altitude at its foot (metres, 0 without)
    fn in_view(&self, view: &View, ground: f64) -> Clip {
        let center = DVec3::new(self.foot.x, self.foot.y, self.foot.z + self.half.z + ground);
        // Its east, north and up axes in the local frame, scaled to its pixels per metre
        let frame = view.enu_matrix(center);
        let (e, n, u) = (
            frame.x_axis.truncate(),
            frame.y_axis.truncate(),
            frame.z_axis.truncate(),
        );
        let (sin, cos) = self.heading.sin_cos();
        // Across and along its heading
        let axes = [e * cos - n * sin, e * sin + n * cos, u];
        let at = frame.w_axis.truncate();
        let uniform = |v: DVec3, half: f64| {
            let length = v.length();
            let unit = v / length.max(1e-12);

            [unit.x as f32, unit.y as f32, unit.z as f32, (half * length) as f32]
        };
        let [r, g, b] = self.section.unwrap_or_default();

        [
            [
                at.x as f32,
                at.y as f32,
                at.z as f32,
                if self.inside { 2.0 } else { 1.0 },
            ],
            uniform(axes[0], self.half.x),
            uniform(axes[1], self.half.y),
            uniform(axes[2], self.half.z),
            [r, g, b, if self.section.is_some() { 1.0 } else { 0.0 }],
        ]
    }
}

impl Engine {
    /// The clipping box in `view`'s local frame, `NO_CLIP` without one
    pub(super) fn clip_in(&self, view: &View) -> Clip {
        self.clip_box.as_ref().map_or(NO_CLIP, |b| {
            let ground = if b.ground {
                self.relief_at(geo::view::camera::mercator(b.foot.x, b.foot.y))
                    .unwrap_or(0.0)
            } else {
                0.0
            };

            b.in_view(view, ground)
        })
    }
}

#[wasm_bindgen]
impl Engine {
    /// Cuts the 3D layers by a box: `values` its foot's longitude, latitude (degrees) and altitude (metres), its
    /// width, length and height (metres), its heading (degrees clockwise from north of its length), 1 to cut what is
    /// inside it (else what is outside), 1 for an altitude above the relief (else above the ellipsoid); `section` the
    /// color of the faces the cut opens (RGB 0-1), empty to leave them open
    #[wasm_bindgen(js_name = setClipBox)]
    pub fn set_clip_box(&mut self, values: &[f64], section: &[f32]) {
        let &[lon, lat, altitude, width, length, height, heading, inside, ground] = values else {
            return;
        };

        self.clip_box = Some(ClipBox {
            foot: DVec3::new(lon, lat, altitude),
            ground: ground > 0.5,
            half: DVec3::new(width, length, height).abs() * 0.5,
            heading: heading.to_radians(),
            inside: inside > 0.5,
            section: <[f32; 3]>::try_from(section).ok(),
        });
        (self.redraw)();
    }

    /// Removes the clipping box: the layers whole again
    #[wasm_bindgen(js_name = clearClipBox)]
    pub fn clear_clip_box(&mut self) {
        if self.clip_box.take().is_some() {
            (self.redraw)();
        }
    }
}
