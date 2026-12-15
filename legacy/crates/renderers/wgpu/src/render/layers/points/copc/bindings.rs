//! The API of the point clouds (COPC): the cloud added, styled and measured; to the page (JavaScript), and the same
//! natively to the application (its CRS a Rust function, its counters and description Rust values)

use super::PointCloudLayer;
use crate::engine::Engine;
use lidar::stream::Style;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

/// What a point cloud says of itself once its head is read (its first file's, for a cloud of many: `PointCloudInfo`)
#[derive(Clone, Debug, PartialEq)]
pub struct PointCloudInfo {
    /// Points in the file (the whole EPT)
    pub points: u64,
    /// LAS point format of a COPC file (6 to 8); none for an EPT, its nodes saying theirs
    pub format: Option<u8>,
    /// The WKT of its CRS, if the file has one
    pub wkt: Option<String>,
    /// The center of its cube: longitude, latitude
    pub center: [f64; 2],
    /// Its altitudes, lowest and highest (metres)
    pub altitudes: [f64; 2],
}

impl PointCloudLayer {
    /// What its first file open says of itself, none before a head is read
    fn info(&self) -> Option<PointCloudInfo> {
        let cloud = self.clouds.iter().flatten().next()?;
        let vertical = cloud.crs.units.vertical;
        let [low, high] = cloud.altitudes;

        Some(PointCloudInfo {
            points: cloud.points,
            format: cloud.point_format,
            wkt: cloud.wkt.clone(),
            center: cloud.center,
            altitudes: [low * vertical, high * vertical],
        })
    }

    /// Its style, the colors of the 256 classes (RGBA, alpha 0 hides a class) and the ramp of the altitudes (256 RGBA
    /// texels)
    fn set_style(&mut self, gpu: &dyn isard_rhi::memory::Gpu, (style, palette, ramp): (Style, &[u8], &[u8])) {
        self.style = style;
        self.draws.set_palette(gpu, palette);
        self.draws.set_ramp(gpu, ramp);
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r"
/** The page's side of the point clouds' tasks (`setPointCloudTasks`): its decoding workers, or the page itself */
export interface PointCloudTaskHost {
  /** Runs task `request` (`input`: `PointCloudTask::to_bytes`, a view of the engine's memory valid during the call
   * only: copied to be kept or posted): its words given back by `pointCloudArrived`, a failure by `pointCloudFailed` */
  start(request: number, input: Uint8Array<ArrayBuffer>): void;
  /** Task `request` is no longer wanted: aborted, nothing given back */
  cancel(request: number): void;
}
";

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
extern "C" {
    /// The page's side of the point clouds' tasks (`setPointCloudTasks`): its decoding workers
    pub type PointCloudTaskHost;

    /// Runs task `request` on a decoding worker
    #[wasm_bindgen(method)]
    fn start(this: &PointCloudTaskHost, request: u32, input: &[u8]);

    /// Task `request` is no longer wanted: aborted
    #[wasm_bindgen(method)]
    fn cancel(this: &PointCloudTaskHost, request: u32);
}

/// `Tasks` on the page's decoding workers: each task numbered as one request of the worker pool (`next_request`, which
/// the 3D Tiles and the models share), its result given back through the page's own call (`pointCloudArrived`,
/// `pointCloudFailed`)
#[cfg(target_arch = "wasm32")]
struct PagePointCloudTasks(PointCloudTaskHost);

#[cfg(target_arch = "wasm32")]
impl isard_system::Tasks for PagePointCloudTasks {
    fn broadcast(&mut self, _version: u32, _state: &[u8]) {}

    fn start(&mut self, task: isard_system::Task) {
        self.0.start(task.id, &task.input);
    }

    fn cancel(&mut self, id: u32) {
        self.0.cancel(id);
    }

    fn forget(&mut self, _id: u32) {}

    fn finished(&mut self) -> Vec<(u32, isard_system::Output)> {
        Vec::new()
    }
}

/// The page's: the CRS a JavaScript function, the style its numbers, the counters and description JavaScript objects
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
    /// Where the point clouds' contents are downloaded and decoded: the page's decoding workers (or the page itself
    /// without them), through `host`. Without it a point cloud stays empty, said once
    #[wasm_bindgen(js_name = setPointCloudTasks)]
    pub fn set_point_cloud_tasks(&mut self, host: PointCloudTaskHost) {
        self.point_cloud_tasks
            .borrow_mut()
            .set_host(Box::new(PagePointCloudTasks(host)));
    }

    /// Task `request` of a point cloud finished (`PointCloudTaskHost.start`): its words (`Loaded::to_words`), taken in
    /// by the next frame
    #[wasm_bindgen(js_name = pointCloudArrived)]
    pub fn point_cloud_arrived(&mut self, request: u32, words: Box<[u64]>) {
        self.point_cloud_tasks.borrow_mut().arrived(request, Ok(words));
        (self.redraw)();
    }

    /// Task `request` of a point cloud failed (`PointCloudTaskHost.start`): asked again after a pause
    #[wasm_bindgen(js_name = pointCloudFailed)]
    pub fn point_cloud_failed(&mut self, request: u32, error: String) {
        self.point_cloud_tasks.borrow_mut().arrived(request, Err(error));
        (self.redraw)();
    }

    /// A point cloud cut in files, its files from now on: those of the VPC at `vpc` (a `data:` URL holds one), the
    /// page's `files` (`(bbox, { signal }) => Promise<{ url, bbox }[]>`, asked for each cell of zoom `min_zoom` the view
    /// reaches), else the IGN's `LiDAR HD`. Each file opened once its footprint counts on screen; the former files closed
    #[wasm_bindgen(js_name = setPointCloudFiles)]
    pub fn set_point_cloud_files(
        &mut self,
        id: u32,
        vpc: Option<String>,
        files: Option<js_sys::Function>,
        min_zoom: f64,
    ) {
        let source = match (vpc, files) {
            (Some(url), _) => super::FilesSource::Vpc(url),
            (None, Some(files)) => super::FilesSource::Own(files),
            (None, None) => super::FilesSource::LidarHd,
        };
        let (files, own) = source.split(min_zoom.clamp(0.0, 24.0) as u32);

        if let Some(layer) = self.layer_mut::<PointCloudLayer>(id) {
            layer.set_files(files, own);
        }
    }

    /// The URLs of a point cloud's files open, the first read first
    #[wasm_bindgen(js_name = pointCloudFiles)]
    pub fn point_cloud_files(&self, id: u32) -> Vec<String> {
        self.layer::<PointCloudLayer>(id)
            .map(PointCloudLayer::files)
            .unwrap_or_default()
    }

    /// The style of a point cloud: 14 numbers (see `Style::parse`), the colors of the 256 classes (RGBA,
    /// alpha 0 hides a class) and the ramp of the altitudes (256 RGBA texels)
    #[wasm_bindgen(js_name = setPointCloudStyle)]
    pub fn set_point_cloud_style(&mut self, id: u32, style: &[f64], palette: &[u8], ramp: &[u8]) {
        let shared = self.shared.clone();

        if let Some(layer) = self.layer_mut::<PointCloudLayer>(id) {
            layer.set_style(&shared.memory, (Style::parse(style), palette, ramp));
            (self.redraw)();
        }
    }

    /// A point cloud from its file's URL (a COPC file by range requests, an EPT, a Potree; none: its files set by
    /// `setPointCloudFiles`); `resolve(wkt, code)` gives the CRS of a file's EPSG code (`{ inverse, code? }`, undefined
    /// if unknown), `crs` the geoid (1, 0), the vertical scale and offset (NaN: as the file says). A bad file, or a CRS
    /// unknown, stays out
    #[wasm_bindgen(js_name = addPointCloud)]
    pub fn add_point_cloud(
        &mut self,
        url: Option<String>,
        #[wasm_bindgen(
            unchecked_param_type = "(wkt: string | undefined, code: number | undefined) => PointCloudOwnCrs | undefined"
        )]
        resolve: js_sys::Function,
        crs: &[f64],
    ) -> u32 {
        let gpu = (&self.gpu.device, &self.gpu.queue, self.shared.as_ref());
        let crs = (resolve, super::PointCloudCrs::from_page(crs));
        let layer = PointCloudLayer::new(gpu, url, crs, self.point_cloud_tasks.clone(), &self.redraw);

        self.add_layer(Box::new(layer))
    }

    /// Counters of a point cloud layer, undefined if there is none with this id
    #[wasm_bindgen(js_name = pointCloudStats, unchecked_return_type = "PointCloudStats | undefined")]
    #[must_use]
    pub fn point_cloud_stats(&self, id: u32) -> JsValue {
        self.layer::<PointCloudLayer>(id).map_or(JsValue::UNDEFINED, |layer| {
            let stats = layer.stats;

            crate::js::object(&[
                ("points", (stats.points as f64).into()),
                ("nodes", stats.nodes.into()),
                ("loaded", stats.loaded.into()),
                ("inFlight", stats.in_flight.into()),
                ("gpuMb", (stats.gpu_bytes as f64 / 1_048_576.0).into()),
                ("known", stats.known.into()),
                ("files", stats.files.into()),
            ])
        })
    }

    /// What a point cloud says of itself (its first file open), undefined before a head is read
    #[wasm_bindgen(js_name = pointCloudInfo, unchecked_return_type = "PointCloudInfo | undefined")]
    #[must_use]
    pub fn point_cloud_info(&self, id: u32) -> JsValue {
        let Some(info) = self.layer::<PointCloudLayer>(id).and_then(PointCloudLayer::info) else {
            return JsValue::UNDEFINED;
        };
        let [lon, lat] = info.center;
        let [low, high] = info.altitudes;
        let mut entries = vec![
            ("points", (info.points as f64).into()),
            ("center", crate::js::pair(lon, lat)),
            ("altitudes", crate::js::pair(low, high)),
        ];

        if let Some(format) = info.format {
            entries.push(("format", format.into()));
        }
        if let Some(wkt) = &info.wkt {
            entries.push(("wkt", JsValue::from_str(wkt)));
        }

        crate::js::object(&entries)
    }
}

/// The application's, natively: as the page's
#[cfg(not(target_arch = "wasm32"))]
impl Engine {
    /// A point cloud from its file's URL (HTTP range requests through the application's network; none: its files set by
    /// `set_point_cloud_files`). A file's CRS is the one its WKT names, built in, unless the application gives its own
    /// (`resolve`: its inverse and the EPSG code it is, if one), as the page's `crs`; `crs` what it says of the
    /// altitudes over what the files say (the geoid, the vertical scale and offset). The files are read later: a bad
    /// file, or a CRS neither built in nor the application's, leaves it out
    pub fn add_point_cloud(
        &mut self,
        url: Option<String>,
        (resolve, crs): (super::Resolve, super::PointCloudCrs),
    ) -> u32 {
        let gpu = (&self.gpu.device, &self.gpu.queue, self.shared.as_ref());
        let layer = PointCloudLayer::new(gpu, url, (resolve, crs), self.point_cloud_tasks.clone(), &self.redraw);

        self.add_layer(Box::new(layer))
    }

    /// Where the point clouds' contents are downloaded and decoded from now on: threads running
    /// `isard_layers::lidar::task::download_and_decode` (the application's network). Without them a point cloud stays
    /// empty, said once
    pub fn set_point_cloud_tasks(&mut self, host: Box<dyn isard_system::Tasks>) {
        self.point_cloud_tasks.borrow_mut().set_host(host);
    }

    /// Counters of a point cloud layer, none if there is none with this id (`pointCloudStats`)
    #[must_use]
    pub fn point_cloud_stats(&self, id: u32) -> Option<super::PointCloudStats> {
        self.layer::<PointCloudLayer>(id).map(|layer| layer.stats)
    }

    /// What a point cloud says of itself (its first file open), none before a head is read (`pointCloudInfo`)
    #[must_use]
    pub fn point_cloud_info(&self, id: u32) -> Option<PointCloudInfo> {
        self.layer::<PointCloudLayer>(id).and_then(PointCloudLayer::info)
    }

    /// A point cloud cut in files, its files from now on (`setPointCloudFiles`): from `source`, the application's own
    /// asked for each cell of zoom `min_zoom` the view reaches; each file opened once its footprint counts on screen
    pub fn set_point_cloud_files(&mut self, id: u32, source: super::FilesSource, min_zoom: u32) {
        let (files, own) = source.split(min_zoom);

        if let Some(layer) = self.layer_mut::<PointCloudLayer>(id) {
            layer.set_files(files, own);
        }
    }

    /// The URLs of a point cloud's files open, the first read first (`pointCloudFiles`)
    #[must_use]
    pub fn point_cloud_files(&self, id: u32) -> Vec<String> {
        self.layer::<PointCloudLayer>(id)
            .map(PointCloudLayer::files)
            .unwrap_or_default()
    }

    /// The style of a point cloud (`setPointCloudStyle`, typed): its classes over the defaults
    /// (`isard_layers::lidar::style::CLASSIFICATIONS`), its ramp of the altitudes
    pub fn set_point_cloud_style(&mut self, id: u32, style: &PointCloudStyle) {
        let shared = self.shared.clone();

        if let Some(layer) = self.layer_mut::<PointCloudLayer>(id) {
            let palette = isard_layers::lidar::style::palette(&style.classes);
            let ramp = isard_layers::lidar::style::ramp_texels(&style.elevation_ramp);

            layer.set_style(&shared.memory, (style.style, &palette, &ramp));
            (self.redraw)();
        }
    }
}

/// A point cloud's style, natively (the page's `PointCloudStyle`): how its points are drawn, its classes over the
/// defaults, its ramp of the altitudes
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug, PartialEq)]
pub struct PointCloudStyle {
    /// Colors, sizes, EDL, ranges, budget, rate (`isard_lidar::stream::Style`)
    pub style: Style,
    /// The classes changed (code, color and visibility), over `CLASSIFICATIONS`
    pub classes: Vec<(u8, isard_layers::lidar::style::ClassStyle)>,
    /// The ramp of the altitudes, low to high (value, RGBA): `ELEVATION_RAMP` by default
    pub elevation_ramp: Vec<(f64, [u8; 4])>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Default for PointCloudStyle {
    fn default() -> Self {
        Self {
            style: Style::default(),
            classes: Vec::new(),
            elevation_ramp: isard_layers::lidar::style::ELEVATION_RAMP.to_vec(),
        }
    }
}
