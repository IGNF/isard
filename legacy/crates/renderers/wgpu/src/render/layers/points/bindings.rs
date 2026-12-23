//! The API of the point clouds: the cloud added, styled and measured through the map's layer
//! (`isard_layers::lidar::layer`); to the page (JavaScript: its CRS, its own files and its tasks JavaScript functions),
//! and the same natively to the application (its CRS a Rust function, its counters and description Rust values)

use super::Cloud;
use crate::engine::Engine;
#[cfg(not(target_arch = "wasm32"))]
use isard_engine::point_clouds::{FilesSource, PointCloudCrs, PointCloudInfo, PointCloudStats, Resolve};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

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

/** Counters of a point cloud layer */
export interface PointCloudStats {
  /** Points drawn in the last frame */
  points: number;
  /** Nodes drawn in the last frame */
  nodes: number;
  /** Nodes held on the GPU */
  loaded: number;
  /** Downloads under way */
  inFlight: number;
  /** GPU memory of the points, MB */
  gpuMb: number;
  /** Nodes known in the hierarchies (their pages loaded so far) */
  known: number;
  /** Files open (their head read) */
  files: number;
}

/** What a point cloud says of itself once its head is read (its first file's, for a cloud of many) */
export interface PointCloudInfo {
  /** Points in the file (the whole EPT) */
  points: number;
  /** LAS point format of a COPC file (6 to 8: 7 and 8 with colors); none for an EPT, its nodes saying theirs */
  format?: number;
  /** The WKT of its CRS, if the file has one */
  wkt?: string;
  /** The center of its cube: longitude, latitude */
  center: [lon: number, lat: number];
  /** Its altitudes, lowest and highest (metres) */
  altitudes: [min: number, max: number];
}

/** A point picked in a point cloud: the properties of its feature (`PointCloudFeature`) */
export interface PointCloudPoint {
  lonLat: [lon: number, lat: number];
  /** Metres above the ellipsoid */
  height: number;
  /** Its z in the file's vertical datum (metres) */
  altitude: number;
  classification: number;
  intensity: number;
  returnNumber: number;
  numberOfReturns: number;
  /** 8-bit color, files with colors only */
  rgb?: [r: number, g: number, b: number];
}

/** A point picked in a point cloud as a GeoJSON feature: a Point at its longitude, latitude and height, its
 * attributes as properties */
export interface PointCloudFeature {
  type: 'Feature';
  geometry: { type: 'Point'; coordinates: [lon: number, lat: number, height: number] };
  properties: PointCloudPoint;
}

/** The page's CRS for a point cloud's file (`addPointCloud`'s `crs`, made by `pageCrs`): its `crs` option, or one
 * registered or built in */
export interface PointCloudOwnCrs {
  /** x, y pairs of the CRS to longitudes, latitudes (degrees) */
  inverse(xy: Float64Array): Float64Array;
  /** The EPSG code it is, if one (the geoid's default: Lambert-93, the CC zones) */
  code?: number;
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

/// `Tasks` on the page's decoding workers: each task numbered as one request of the worker pool
/// (`isard_system::next_task_id`, which the 3D Tiles and the models share), its result given back through the page's
/// own call (`pointCloudArrived`, `pointCloudFailed`)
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

/// A point picked as the page reads it, a GeoJSON feature (`PointCloudFeature`): a Point at its longitude, latitude and
/// height, its attributes as properties (`PointCloudPoint`)
#[cfg(target_arch = "wasm32")]
pub(crate) fn point_js(point: &isard_layers::lidar::pick::PointCloudPoint) -> JsValue {
    let [lon, lat] = point.lon_lat;
    let mut entries = vec![
        ("lonLat", crate::js::pair(lon, lat)),
        ("height", point.height.into()),
        ("altitude", point.altitude.into()),
        ("classification", point.classification.into()),
        ("intensity", point.intensity.into()),
        ("returnNumber", point.return_number.into()),
        ("numberOfReturns", point.number_of_returns.into()),
    ];

    if let Some([r, g, b]) = point.rgb {
        entries.push(("rgb", js_sys::Array::of3(&r.into(), &g.into(), &b.into()).into()));
    }

    let coordinates = js_sys::Array::of3(&lon.into(), &lat.into(), &point.height.into());
    let geometry = crate::js::object(&[("type", "Point".into()), ("coordinates", coordinates.into())]);

    crate::js::object(&[
        ("type", "Feature".into()),
        ("geometry", geometry),
        ("properties", crate::js::object(&entries)),
    ])
}

/// A point cloud's files as the page gives them (`PointCloudOptions.files`): its function over a cell's box, a Virtual
/// Point Cloud (`{ vpc }`: its URL against the page, or itself as a `data:` URL), the IGN's `LiDAR HD`
/// (`{ lidarHd: true }`); none for undefined
#[cfg(target_arch = "wasm32")]
fn page_files_source(files: &JsValue, base: &str) -> Result<Option<isard_layers::lidar::layer::FilesSource>, String> {
    use isard_layers::lidar::layer::FilesSource;
    use wasm_bindgen::JsCast;

    if files.is_undefined() || files.is_null() {
        return Ok(None);
    }
    if let Some(own) = files.dyn_ref::<js_sys::Function>() {
        return Ok(Some(FilesSource::Own(page_files(own.clone()))));
    }

    let vpc = crate::js::get(files, "vpc");

    if let Some(url) = vpc.as_string() {
        return Ok(Some(FilesSource::Vpc(isard_system::url::resolve(base, &url))));
    }
    if vpc.is_object() {
        let json = js_sys::JSON::stringify(&vpc).map_err(|_| "a VPC that is not JSON")?;
        let json = String::from(js_sys::encode_uri_component(&String::from(json)));

        return Ok(Some(FilesSource::Vpc(format!("data:application/json,{json}"))));
    }
    if crate::js::get(files, "lidarHd").as_bool() == Some(true) {
        return Ok(Some(FilesSource::LidarHd));
    }

    Err("a point cloud's `files`: a function, `{ vpc }` or `{ lidarHd: true }`".into())
}

/// The page's address, the base of its relative URLs (`document.baseURI`); none off a document
#[cfg(target_arch = "wasm32")]
fn page_base() -> Option<String> {
    let document = crate::js::get(&js_sys::global(), "document");

    if document.is_undefined() {
        return None;
    }

    crate::js::get(&document, "baseURI").as_string()
}

/// The page's CRS of a file: its function `resolve(wkt, code)` gives `{ inverse, code? }` (its `crs` option, else the
/// one registered or built in by its geodesy module), undefined for a CRS it does not know
#[cfg(target_arch = "wasm32")]
fn page_resolve(resolve: js_sys::Function) -> isard_layers::lidar::layer::Resolve {
    use isard_layers::lidar::layer::{Inverse, unknown_crs};
    use wasm_bindgen::JsCast;

    std::rc::Rc::new(move |wkt, code| {
        let wkt = wkt.map_or(JsValue::UNDEFINED, JsValue::from_str);
        let code_js = code.map_or(JsValue::UNDEFINED, JsValue::from);
        let resolved = resolve.call2(&JsValue::NULL, &wkt, &code_js).map_err(|e| {
            e.dyn_ref::<js_sys::Error>()
                .map_or_else(|| format!("{e:?}"), |e| String::from(e.message()))
        })?;

        if resolved.is_undefined() || resolved.is_null() {
            return Err(unknown_crs(code));
        }

        let inverse: js_sys::Function = crate::js::get(&resolved, "inverse")
            .dyn_into()
            .map_err(|_| "the CRS has no inverse")?;
        let inverse: Inverse = std::rc::Rc::new(move |xy: &[f64]| {
            let out = inverse
                .call1(&JsValue::NULL, &js_sys::Float64Array::from(xy))
                .map_err(|e| format!("{e:?}"))?;
            let out: js_sys::Float64Array = out.dyn_into().map_err(|_| "the CRS's inverse gave no Float64Array")?;

            Ok(out.to_vec())
        });

        Ok((inverse, crate::js::get(&resolved, "code").as_f64().map(|c| c as u32)))
    })
}

/// The page's own files of a cell: its function `files(bbox, { signal })` gives a promise of `{ url, bbox }[]`, stopped
/// by the signal
#[cfg(target_arch = "wasm32")]
fn page_files(files: js_sys::Function) -> isard_layers::lidar::layer::OwnFiles {
    use isard_layers::lidar::files::PointCloudFile;
    use wasm_bindgen::JsCast;

    std::rc::Rc::new(move |bbox, given| {
        let controller = web_sys::AbortController::new().ok();
        let options = js_sys::Object::new();

        if let Some(controller) = &controller {
            let _ = js_sys::Reflect::set(&options, &"signal".into(), &controller.signal().into());
        }

        let called = files.call2(
            &JsValue::NULL,
            &js_sys::Array::of4(&bbox[0].into(), &bbox[1].into(), &bbox[2].into(), &bbox[3].into()).into(),
            &options.into(),
        );

        crate::host::spawn(async move {
            let found = async {
                let promise: js_sys::Promise = called
                    .map_err(|e| format!("{e:?}"))?
                    .dyn_into()
                    .map_err(|e| format!("{e:?}"))?;
                let found = wasm_bindgen_futures::JsFuture::from(promise)
                    .await
                    .map_err(|e| format!("{e:?}"))?;

                Ok(js_sys::Array::from(&found)
                    .iter()
                    .filter_map(|file| {
                        let url = js_sys::Reflect::get(&file, &"url".into()).ok()?.as_string()?;
                        let bbox = js_sys::Array::from(&js_sys::Reflect::get(&file, &"bbox".into()).ok()?);
                        let at = |i: u32| bbox.get(i).as_f64();

                        Some(PointCloudFile {
                            url,
                            bbox: [at(0)?, at(1)?, at(2)?, at(3)?],
                        })
                    })
                    .collect())
            };

            given(found.await);
        });

        controller.map(|controller| Box::new(move || controller.abort()) as Box<dyn FnOnce()>)
    })
}

/// The page's: the options and the style its objects, the CRS and the files JavaScript functions, the counters and
/// description JavaScript objects
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
    /// Where the point clouds' contents are downloaded and decoded: the page's decoding workers (or the page itself
    /// without them), through `host`. Without it a point cloud stays empty, said once
    #[wasm_bindgen(js_name = setPointCloudTasks)]
    pub fn set_point_cloud_tasks(&mut self, host: PointCloudTaskHost) {
        self.map
            .point_cloud_tasks
            .borrow_mut()
            .set_host(Box::new(PagePointCloudTasks(host)));
    }

    /// Task `request` of a point cloud finished (`PointCloudTaskHost.start`): its words (`Loaded::to_words`), taken in
    /// by the next frame
    #[wasm_bindgen(js_name = pointCloudArrived)]
    pub fn point_cloud_arrived(&mut self, request: u32, words: Box<[u64]>) {
        self.map.point_cloud_tasks.borrow_mut().arrived(request, Ok(words));
        (self.redraw)();
    }

    /// Task `request` of a point cloud failed (`PointCloudTaskHost.start`): asked again after a pause
    #[wasm_bindgen(js_name = pointCloudFailed)]
    pub fn point_cloud_failed(&mut self, request: u32, error: String) {
        self.map.point_cloud_tasks.borrow_mut().arrived(request, Err(error));
        (self.redraw)();
    }

    /// The style of a point cloud: the page's `PointCloudStyle` (`isard_layers::lidar::style::PointCloudStyle`, read as
    /// JSON: its fields left out at their defaults); its classes' colors and its ramp to the GPU, its nodes as they are
    ///
    /// # Errors
    ///
    /// The object is not a point cloud's style
    #[wasm_bindgen(js_name = setPointCloudStyle)]
    pub fn set_point_cloud_style(&mut self, id: u32, style: &JsValue) -> Result<(), crate::host::Error> {
        let json = js_sys::JSON::stringify(style).map_or_else(|_| "{}".to_owned(), String::from);
        let style = isard_layers::lidar::style::PointCloudStyle::from_json(&json)?;
        let shared = self.shared.clone();

        if let Some(layer) = self.map.point_cloud_mut(id) {
            layer.set_style(&shared.memory, &style);
        }

        Ok(())
    }

    /// A point cloud from the page's options (`PointCloudOptions`): its file's URL or its files (`page_files_source`),
    /// both against the page; with a files function, the zoom of the cells it is asked for (default `CELL_ZOOM`);
    /// `crs(wkt, code)` the page's CRS of a file (`{ inverse, code? }`, undefined if unknown: `pageCrs`), each inverse
    /// called once per batch of points; what the page says of its altitudes over its files (the geoid, the vertical
    /// scale and offset); its requests a second at most (default `Opened::requests_per_second`). A bad file, or a CRS
    /// unknown, stays out
    ///
    /// # Errors
    ///
    /// A 3D Tiles tileset, neither a URL nor files, files of no known kind, or the layer's palette and ramp not made on
    /// the GPU
    #[wasm_bindgen(js_name = addPointCloud)]
    #[expect(
        clippy::too_many_arguments,
        reason = "the page's options, one value each, as wasm-facade passes them"
    )]
    pub fn add_point_cloud(
        &mut self,
        url: Option<String>,
        #[wasm_bindgen(unchecked_param_type = "PointCloudFiles | PointCloudFilesSource | undefined")] files: &JsValue,
        min_zoom: Option<f64>,
        #[wasm_bindgen(
            unchecked_param_type = "(wkt: string | undefined, code: number | undefined) => PointCloudOwnCrs | undefined"
        )]
        crs: js_sys::Function,
        geoid: Option<bool>,
        vertical_scale: Option<f64>,
        vertical_offset: Option<f64>,
        requests_per_second: Option<f64>,
    ) -> Result<u32, crate::host::Error> {
        use isard_layers::lidar::layer::{CELL_ZOOM, Opened, PointCloudCrs};

        let base = page_base().unwrap_or_default();
        let url = url.map(|url| isard_system::url::resolve(&base, &url));
        let opened = Opened::of(url, page_files_source(files, &base)?)?;
        let rate = requests_per_second.unwrap_or_else(|| opened.requests_per_second());
        let altitudes = PointCloudCrs {
            geoid,
            vertical_scale: vertical_scale.filter(|v| v.is_finite() && *v > 0.0),
            vertical_offset: vertical_offset.filter(|v| v.is_finite()),
        };
        let zoom = min_zoom.map_or(CELL_ZOOM, |zoom| zoom.clamp(0.0, 24.0) as u32);
        let shared = self.shared.clone();
        let file = match &opened {
            Opened::File(url) => Some(url.clone()),
            Opened::Files(_) => None,
        };
        let id = self.map.add_point_cloud(
            &shared.memory,
            file,
            (page_resolve(crs), altitudes),
            &self.redraw,
            Box::from,
        )?;

        if let Some(layer) = self.map.point_cloud_mut(id) {
            if let Opened::Files(source) = opened {
                layer.set_files(source, zoom);
            }
            layer.set_requests_per_second(rate);
        }

        Ok(id)
    }

    /// Counters of a point cloud layer, undefined if there is none with this id
    #[wasm_bindgen(js_name = pointCloudStats, unchecked_return_type = "PointCloudStats | undefined")]
    #[must_use]
    pub fn point_cloud_stats(&self, id: u32) -> JsValue {
        self.map.point_cloud(id).map_or(JsValue::UNDEFINED, |layer| {
            let stats = layer.stats();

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
        let Some(info) = self.map.point_cloud(id).and_then(Cloud::info) else {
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
    /// `set_point_cloud_files`). A file's CRS as `resolve` gives it (`own_or_built_in`: the one its WKT names, built in,
    /// unless the application gives its own), `crs` what it says of the altitudes over what the files say (the geoid,
    /// the vertical scale and offset). The files are read later: a bad file, or a CRS neither built in nor the
    /// application's, leaves it out
    ///
    /// # Errors
    ///
    /// The layer's palette and ramp could not be made on the GPU
    pub fn add_point_cloud(&mut self, url: Option<String>, crs: (Resolve, PointCloudCrs)) -> Result<u32, String> {
        let shared = self.shared.clone();

        self.map
            .add_point_cloud(&shared.memory, url, crs, &self.redraw, Box::from)
    }

    /// Where the point clouds' contents are downloaded and decoded from now on: threads running
    /// `isard_layers::lidar::task::download_and_decode` (the application's network). Without them a point cloud stays
    /// empty, said once
    pub fn set_point_cloud_tasks(&mut self, host: Box<dyn isard_system::Tasks>) {
        self.map.point_cloud_tasks.borrow_mut().set_host(host);
    }

    /// Counters of a point cloud layer, none if there is none with this id (`pointCloudStats`)
    #[must_use]
    pub fn point_cloud_stats(&self, id: u32) -> Option<PointCloudStats> {
        self.map.point_cloud(id).map(Cloud::stats)
    }

    /// What a point cloud says of itself (its first file open), none before a head is read (`pointCloudInfo`)
    #[must_use]
    pub fn point_cloud_info(&self, id: u32) -> Option<PointCloudInfo> {
        self.map.point_cloud(id).and_then(Cloud::info)
    }

    /// A point cloud cut in files, its files from now on (`setPointCloudFiles`): from `source`, the application's own
    /// asked for each cell of zoom `min_zoom` the view reaches; each file opened once its footprint counts on screen
    pub fn set_point_cloud_files(&mut self, id: u32, source: FilesSource, min_zoom: u32) {
        if let Some(layer) = self.map.point_cloud_mut(id) {
            layer.set_files(source, min_zoom);
        }
    }

    /// The URLs of a point cloud's files open, the first read first (`pointCloudFiles`)
    #[must_use]
    pub fn point_cloud_files(&self, id: u32) -> Vec<String> {
        self.map.point_cloud(id).map(Cloud::files).unwrap_or_default()
    }

    /// The style of a point cloud (`setPointCloudStyle`): the page's `PointCloudStyle`, its classes over the defaults
    /// (`isard_layers::lidar::style::CLASSIFICATIONS`), its ramp of the altitudes
    pub fn set_point_cloud_style(&mut self, id: u32, style: &isard_layers::lidar::style::PointCloudStyle) {
        let shared = self.shared.clone();

        if let Some(layer) = self.map.point_cloud_mut(id) {
            layer.set_style(&shared.memory, style);
        }
    }
}
