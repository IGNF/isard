//! The JavaScript API of the point clouds (COPC): the cloud added, styled and measured

use super::PointCloudLayer;
use crate::engine::Engine;
use crate::js;
use pointcloud::stream::Style;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
impl Engine {
    /// A COPC point cloud from its URL (HTTP range requests). `resolve(wkt)` gives the CRS of the file from its WKT
    /// (undefined if it has none): its inverse projection, whether its altitudes are above the geoid, the metres of
    /// a unit of z; it may throw (an unknown CRS), the layer then stays empty
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when a WebGL object cannot be created or a shader fails to compile (the error carries its
    /// info log). The file itself is read later: a bad file, or a `resolve` that throws, leaves the layer empty
    #[wasm_bindgen(js_name = addPointCloud)]
    pub fn add_point_cloud(
        &mut self,
        url: String,
        #[wasm_bindgen(unchecked_param_type = "(wkt: string | undefined) => PointCloudCrs")] resolve: js_sys::Function,
    ) -> Result<u32, JsValue> {
        let layer = PointCloudLayer::new(&self.gl, url, resolve, self.loader.clone(), &self.redraw)?;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// The style of a point cloud: 14 numbers (see `Style::parse`), the colors of the 256 classes (RGBA,
    /// alpha 0 hides a class) and the ramp of the altitudes (256 RGBA texels)
    #[wasm_bindgen(js_name = setPointCloudStyle)]
    pub fn set_point_cloud_style(&mut self, id: u32, style: &[f64], palette: &[u8], ramp: &[u8]) {
        if let Some((layer, gl)) = self.layer_mut::<PointCloudLayer>(id) {
            layer.style = Style::parse(style);
            layer.program.set_palette(gl, palette);
            layer.program.set_ramp(gl, ramp);
            (self.redraw)();
        }
    }

    /// Counters of a point cloud layer, undefined if there is none with this id
    #[wasm_bindgen(js_name = pointCloudStats, unchecked_return_type = "PointCloudStats | undefined")]
    #[must_use]
    pub fn point_cloud_stats(&self, id: u32) -> JsValue {
        self.layer::<PointCloudLayer>(id).map_or(JsValue::UNDEFINED, |layer| {
            let s = layer.stats;

            js::object(&[
                ("points", (s.points as f64).into()),
                ("nodes", s.nodes.into()),
                ("loaded", s.loaded.into()),
                ("inFlight", s.in_flight.into()),
                ("gpuMb", (s.gpu_bytes as f64 / 1_048_576.0).into()),
                ("known", s.known.into()),
            ])
        })
    }

    /// What a point cloud says of itself, undefined before its head is read
    #[wasm_bindgen(js_name = pointCloudInfo, unchecked_return_type = "PointCloudInfo | undefined")]
    #[must_use]
    pub fn point_cloud_info(&self, id: u32) -> JsValue {
        let Some(cloud) = self.layer::<PointCloudLayer>(id).and_then(|l| l.cloud.as_ref()) else {
            return JsValue::UNDEFINED;
        };
        let h = &cloud.copc.header;
        let root = &cloud.hierarchy.nodes[0].geodetic;
        let mut entries = vec![
            ("points", (h.point_count as f64).into()),
            ("format", h.point_format.into()),
            ("center", js::pair(root.x, root.y)),
            (
                "altitudes",
                js::pair(h.min[2] * cloud.crs.units.vertical, h.max[2] * cloud.crs.units.vertical),
            ),
        ];

        if let Some(wkt) = &cloud.copc.wkt {
            entries.push(("wkt", JsValue::from_str(wkt)));
        }

        js::object(&entries)
    }

    /// The point of a point cloud picked by `pick` or `pollPick` (its index there), read back from the GPU; undefined
    /// once it is no longer drawn
    #[wasm_bindgen(js_name = pointCloudPoint, unchecked_return_type = "PointCloudPoint | undefined")]
    #[must_use]
    pub fn point_cloud_point(&self, id: u32, index: u32) -> JsValue {
        self.layer::<PointCloudLayer>(id)
            .and_then(|layer| layer.point(&self.gl, index))
            .unwrap_or(JsValue::UNDEFINED)
    }
}
