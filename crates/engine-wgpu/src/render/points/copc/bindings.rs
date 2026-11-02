//! The JavaScript API of the point clouds (COPC): the cloud added, styled and measured

use super::PointCloudLayer;
use crate::engine::Engine;
use crate::js;
use pointcloud::stream::Style;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
impl Engine {
    /// A COPC point cloud from the URLs of its files (HTTP range requests), the first opened first. `resolve(wkt)`
    /// gives the CRS of a file from its WKT (undefined if it has none): its inverse projection, whether its altitudes
    /// are above the geoid, the metres of a unit of z; it may throw (an unknown CRS), the file then stays out.
    /// The files are read later: a bad file, or a `resolve` that throws, leaves it out
    #[wasm_bindgen(js_name = addPointCloud)]
    pub fn add_point_cloud(
        &mut self,
        urls: Vec<String>,
        #[wasm_bindgen(unchecked_param_type = "(wkt: string | undefined) => PointCloudCrs")] resolve: js_sys::Function,
    ) -> u32 {
        let gpu = (&self.gpu.device, &self.gpu.queue, self.shared.as_ref());
        let layer = PointCloudLayer::new(gpu, urls, resolve, self.loader.clone(), &self.redraw);

        self.add_layer(Box::new(layer))
    }

    /// The files of a point cloud now, the first opened first: those kept stay loaded, the others are closed
    #[wasm_bindgen(js_name = setPointCloudFiles)]
    pub fn set_point_cloud_files(&mut self, id: u32, urls: Vec<String>) {
        if let Some(layer) = self.layer_mut::<PointCloudLayer>(id) {
            layer.set_files(urls);
        }
    }

    /// The style of a point cloud: 14 numbers (see `Style::parse`), the colors of the 256 classes (RGBA,
    /// alpha 0 hides a class) and the ramp of the altitudes (256 RGBA texels)
    #[wasm_bindgen(js_name = setPointCloudStyle)]
    pub fn set_point_cloud_style(&mut self, id: u32, style: &[f64], palette: &[u8], ramp: &[u8]) {
        let queue = self.gpu.queue.clone();

        if let Some(layer) = self.layer_mut::<PointCloudLayer>(id) {
            layer.style = Style::parse(style);
            layer.draws.set_palette(&queue, palette);
            layer.draws.set_ramp(&queue, ramp);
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
                ("files", s.files.into()),
            ])
        })
    }

    /// What a point cloud says of itself (its first file open), undefined before a head is read
    #[wasm_bindgen(js_name = pointCloudInfo, unchecked_return_type = "PointCloudInfo | undefined")]
    #[must_use]
    pub fn point_cloud_info(&self, id: u32) -> JsValue {
        let Some(cloud) = self.layer::<PointCloudLayer>(id).and_then(PointCloudLayer::first_cloud) else {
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
}
