//! The JavaScript API shared by the feature layers: their styles, values, masks, ramps and zoom ranges

use crate::engine::Engine;
use crate::render::layers::extrusions::ExtrusionLayer;
use isard_data::style::layer::{LayerStyle, stops_of};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
impl Engine {
    /// Style of the features of a line, circle, fill, extrusion or vector tile layer (batch or tile `key` of the last
    /// two): 32 floats per feature, its color (RGBA 0-1), its second color (a circle's stroke), then two sizes as zoom
    /// stops (four zooms, four values each): a line's width; a circle's radius and stroke width, CSS pixels; a block's
    /// height and base height, metres
    #[wasm_bindgen(js_name = setFeatureStyle)]
    pub fn set_feature_style(&mut self, id: u32, style: &[f32], key: Option<u32>) {
        self.with_features(id, key, |features, queue| features.set_style(queue, style));
    }

    /// One value per feature, colored through the layer's ramp (`setFeatureRamp`); 1e30 or NaN: its own color
    #[wasm_bindgen(js_name = setFeatureValues)]
    pub fn set_feature_values(&mut self, id: u32, values: &[f32], key: Option<u32>) {
        self.with_features(id, key, |features, queue| features.set_values(queue, values));
    }

    /// One byte per feature, 0 hiding it (the filter)
    #[wasm_bindgen(js_name = setFeatureMask)]
    pub fn set_feature_mask(&mut self, id: u32, mask: &[u8], key: Option<u32>) {
        self.with_features(id, key, |features, queue| features.set_mask(queue, mask));
    }

    /// Colors of the values `min` to `max`, 256 RGBA texels (1024 bytes); undefined: none
    #[wasm_bindgen(js_name = setFeatureRamp)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a wasm-bindgen export: JavaScript hands its values over"
    )]
    pub fn set_feature_ramp(&mut self, id: u32, rgba: Option<Box<[u8]>>, min: f32, max: f32) {
        let ramp = rgba.as_deref().map(|r| (r, min, max));
        let shared = self.shared.clone();

        if let Some(layer) = self.layer_mut::<ExtrusionLayer>(id) {
            layer.set_ramp(&shared.memory, ramp);

            return;
        }
        self.with_features(id, None, |features, queue| features.set_ramp(queue, ramp));
    }

    /// Layer-wide style of a feature layer: opacity as zoom stops (four zooms then four values), the zoom range it
    /// shows in (`min_zoom` included, `max_zoom` excluded), whether it shows at all
    #[wasm_bindgen(js_name = setFeatureLayer)]
    pub fn set_feature_layer(&mut self, id: u32, opacity: &[f32], min_zoom: f64, max_zoom: f64, visible: bool) {
        let mut style = LayerStyle {
            min_zoom,
            max_zoom,
            visible,
            ..LayerStyle::default()
        };

        if let Some(stops) = stops_of(opacity) {
            style.opacity = stops;
        }
        if let Some(layer) = self.layer_mut::<ExtrusionLayer>(id) {
            layer.layer = style;

            return;
        }
        self.with_features(id, None, |features, _| features.layer = style);
    }
}
