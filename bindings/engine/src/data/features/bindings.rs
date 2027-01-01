//! The JavaScript API shared by the feature layers: their styles (evaluated feature by feature in
//! `isard_layers::feature_layers::style`), their features' properties, the map's time, their values

use crate::engine::Engine;
use isard_graphic_engine::renderer::feature_tables::FeatureTables;
use isard_layers::city::extrusion::ExtrusionLayer;
use isard_layers::feature_layers::identities::Identities;
use isard_layers::feature_layers::style::{FeatureStyle, LayerRestyle, StyledFeatures};
use isard_layers::layered_map::feature_tables::with_features;
use wasm_bindgen::prelude::*;

/// A feature layer's style from its JSON, its refusal as the page's error
fn read_style(kind: &str, style: &str) -> Result<FeatureStyle, JsError> {
    FeatureStyle::parse(kind, style).map_err(|e| JsError::new(&format!("isard: {e}")))
}

#[wasm_bindgen]
impl Engine {
    /// Reads a style as `styleFeatures` does and changes nothing: for features the page has not sent yet
    ///
    /// # Errors
    /// What `styleFeatures` refuses
    #[wasm_bindgen(js_name = checkFeatureStyle)]
    pub fn check_feature_style(&self, kind: &str, style: &str) -> Result<(), JsError> {
        read_style(kind, style).map(|_| ())
    }

    /// Style of the features of a line, circle, fill, volume or extrusion layer (batch `key` of the last), `kind` the
    /// layer's (`lines`, `circles`, `fills`, `volumes`, `extrusions`): a JSON object of the public API's style (`color`, `width`, `radius`,
    /// `strokeColor`, `strokeWidth`, `outlineColor`, `outlineWidth`, `height`, `base`, `opacity`, `minZoom`, `maxZoom`, `visible`, `filter`, `time`,
    /// `ramp`), each value a constant, zoom stops, a MapLibre expression or `{ "values": [...] }` (what the
    /// application's function gave for each feature); evaluated at the map's time `now` (ms since 1970)
    ///
    /// # Errors
    /// If the style is not JSON or the kind not a feature layer's
    #[wasm_bindgen(js_name = styleFeatures)]
    pub fn style_features(
        &mut self,
        id: u32,
        kind: &str,
        style: &str,
        now: f64,
        key: Option<u32>,
    ) -> Result<(), JsError> {
        let style = read_style(kind, style)?;

        for warning in style.unsupported_warnings(&mut self.unsupported) {
            isard_system::platform::warn(&warning);
        }

        let (ramp, layer) = (style.ramp.clone(), style.layer);
        let shared = self.shared.clone();

        // The buildings keep their ramp and layer-wide style for all their batches
        let extrusions = self.layer_mut::<ExtrusionLayer>(id).map(|extrusions| {
            extrusions.set_ramp(
                &*shared.memory,
                ramp.as_ref().map(|r| (r.rgba.as_slice(), r.min, r.max)),
            );
            extrusions.layer = layer;
        });

        let mut style = Some(style);
        let styles = &mut self.feature_styles;

        with_features(
            &mut self.map_view.layered.map.layers,
            id,
            key,
            |features: &mut FeatureTables| {
                let Some(style) = style.take() else { return };
                let features_style = styles
                    .entry((id, key))
                    .or_insert_with(|| StyledFeatures::new(features.count));
                let (floats, mask) = features_style.set_style(style, now);

                features.set_style(&*shared.memory, &floats);
                features.set_mask(&*shared.memory, mask);
                if extrusions.is_none() {
                    features.set_ramp(
                        &*shared.memory,
                        ramp.as_ref().map(|r| (r.rgba.as_slice(), r.min, r.max)),
                    );
                    features.layer = layer;
                }
            },
        );

        Ok(())
    }

    /// A change of the style of a line, circle, fill or volume layer that leaves its features' look as it is: `style`, a
    /// JSON object of its `opacity`, `minZoom`, `maxZoom` and `visible`, all of them, and its `filter` if that changed
    /// (null: none), written as for `styleFeatures`. The features' colors and sizes are not evaluated again
    ///
    /// # Errors
    /// If the style is not JSON
    #[wasm_bindgen(js_name = restyleLayer)]
    pub fn restyle_layer(&mut self, id: u32, style: &str) -> Result<(), JsError> {
        let change = LayerRestyle::parse(style).map_err(|e| JsError::new(&format!("isard: {e}")))?;

        for warning in change.unsupported_warnings(&mut self.unsupported) {
            isard_system::platform::warn(&warning);
        }

        let shared = self.shared.clone();
        let layer = change.layer;
        let mask = self
            .feature_styles
            .get_mut(&(id, None))
            .and_then(|styled| styled.refilter(change));

        with_features(
            &mut self.map_view.layered.map.layers,
            id,
            None,
            |features: &mut FeatureTables| {
                features.layer = layer;
                if let Some(mask) = mask {
                    features.set_mask(&*shared.memory, mask);
                }
            },
        );

        Ok(())
    }

    /// The properties of the features of a line, circle, fill or extrusion layer (batch `key` of the last), a JSON
    /// list of objects in their order: what the style's expressions, filter and dates read. Sent before the style
    /// that reads them, again when the features change
    ///
    /// # Errors
    /// If the text is not a JSON list
    #[wasm_bindgen(js_name = setFeatureProperties)]
    pub fn set_feature_properties(&mut self, id: u32, properties: &str, key: Option<u32>) -> Result<(), JsError> {
        self.styled_features(id, key).map_or(Ok(()), |styled| {
            styled.set_properties(properties).map_err(|e| JsError::new(&e))
        })
    }

    /// The geometry types and ids of the features of a line, circle, fill, volume or extrusion layer (batch `key` of
    /// the last; `isard_layers::feature_layers::identities::Identities::new`), sent before a style whose expressions
    /// read them, again when the features change
    #[wasm_bindgen(js_name = setFeatureIdentities)]
    pub fn set_feature_identities(&mut self, id: u32, types: &[u8], ids: Vec<f64>, key: Option<u32>) {
        if let Some(styled) = self.styled_features(id, key) {
            styled.set_identities(Identities::new(types, ids));
        }
    }

    /// The map's time (ms since 1970) for the features of layer `id` shown by their dates (`time` of their style):
    /// whether other features stand then (the page then asks for a frame)
    #[wasm_bindgen(js_name = setFeatureTime)]
    pub fn set_feature_time(&mut self, id: u32, now: f64) -> bool {
        let shared = self.shared.clone();
        let mut changed = false;

        for (&(layer, key), styled) in self.feature_styles.iter_mut().filter(|((layer, _), _)| *layer == id) {
            if let Some(mask) = styled.set_time(now) {
                with_features(
                    &mut self.map_view.layered.map.layers,
                    layer,
                    key,
                    |features: &mut FeatureTables| {
                        features.set_mask(&*shared.memory, mask);
                    },
                );
                changed = true;
            }
        }

        changed
    }

    /// One value per feature, colored through the layer's ramp (`ramp` of its style); 1e30 or NaN: its own color
    #[wasm_bindgen(js_name = setFeatureValues)]
    pub fn set_feature_values(&mut self, id: u32, values: &[f32], key: Option<u32>) {
        self.with_features(id, key, |features, queue| features.set_values(queue, values));
    }
}

impl Engine {
    /// The features of a layer (batch `key` of an extrusion layer) as their style sees them; none without such a layer
    fn styled_features(&mut self, id: u32, key: Option<u32>) -> Option<&mut StyledFeatures> {
        let mut count = None;

        with_features(
            &mut self.map_view.layered.map.layers,
            id,
            key,
            |features: &mut FeatureTables| {
                count = Some(features.count);
            },
        );

        let count = count?;

        Some(
            self.feature_styles
                .entry((id, key))
                .or_insert_with(|| StyledFeatures::new(count)),
        )
    }
}
