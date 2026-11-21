//! The clipping volume on wgpu (`isard_core::analysis::clip`): the page's, kept by the engine, in each view's local
//! frame the frame's passes read

use crate::engine::Engine;
use crate::render::shared::view::{Clip, NO_CLIP};
use isard_core::analysis::clip::ClipVolume;
use isard_core::view::camera::View;
use wasm_bindgen::prelude::*;

impl Engine {
    /// The clipping volume in `view`'s local frame, `NO_CLIP` without one
    pub(in crate::engine) fn clip_in(&self, view: &View) -> Clip {
        self.clip_volume.as_ref().map_or(NO_CLIP, |v| {
            let ground = if v.ground {
                self.relief_at(isard_core::view::camera::mercator(v.foot.x, v.foot.y))
                    .unwrap_or(0.0)
            } else {
                0.0
            };

            v.in_view(view, ground)
        })
    }
}

#[wasm_bindgen]
impl Engine {
    /// Cuts the 3D layers by a volume: `values` its foot's longitude, latitude (degrees) and altitude (metres), its
    /// width, length and height (metres; a cylinder's width its diameter), its heading (degrees clockwise from north of
    /// a box's length), 1 to cut what is inside it (else what is outside), 1 for an altitude above the relief (else
    /// above the ellipsoid), its shape (0 a box, 1 a cylinder, 2 a prism on a polygon); `polygon` the polygon's
    /// vertices east and north of its foot's center (metres, 16 at most); `section` the color of the faces the cut
    /// opens (RGB 0-1), empty to leave them open
    #[wasm_bindgen(js_name = setClipVolume)]
    pub fn set_clip_volume(&mut self, values: &[f64], polygon: &[f64], section: &[f32]) {
        if let Some(volume) = ClipVolume::from_page(values, polygon, section) {
            self.clip_volume = Some(volume);
            (self.redraw)();
        }
    }

    /// Removes the clipping volume: the layers whole again
    #[wasm_bindgen(js_name = clearClipVolume)]
    pub fn clear_clip_volume(&mut self) {
        if self.clip_volume.take().is_some() {
            (self.redraw)();
        }
    }
}
