//! A cloud cut in files following the camera: the files over the view asked each time the camera stops (a VPC's,
//! LiDAR HD's tiles', or the page's or the application's own), the nearest its center kept (`isard_lidar::files`),
//! none under its zoom. The browser's engine and the native one alike

use lidar::files::{self, PointCloudFile, Tile};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

/// The page's own files over a view: `(bbox: [west, south, east, north], { center: [lon, lat], signal }) =>
/// Promise<{ url, bbox }[]>`, as `PointCloudOptions.files`
#[cfg(target_arch = "wasm32")]
pub type OwnFiles = js_sys::Function;

/// The application's own files over a view (west, south, east, north) about a center (longitude, latitude)
#[cfg(not(target_arch = "wasm32"))]
pub type OwnFiles =
    Rc<dyn Fn([f64; 4], [f64; 2]) -> crate::host::native::LocalFuture<Result<Vec<PointCloudFile>, String>>>;

/// Where a cloud's files come from
#[derive(Clone)]
pub enum FilesSource {
    /// A Virtual Point Cloud at a URL (a `data:` URL holds it), read once
    Vpc(String),
    /// The IGN's LiDAR HD over France, its tiles' vector tiles
    LidarHd,
    /// The page's or the application's own
    Own(OwnFiles),
}

/// What a cloud following the camera keeps
pub struct Follow {
    source: FilesSource,
    /// No file open under this zoom
    min_zoom: f64,
    /// Files open at most
    max_files: usize,
    /// The view last asked about (west, south, east, north, zoom)
    asked: Option<[f64; 5]>,
    /// The number of the last request: an answer to an older one is dropped
    generation: Rc<std::cell::Cell<u64>>,
    /// The files found over the view of the last request, and its center
    arrived: Rc<RefCell<Option<(Vec<PointCloudFile>, [f64; 2])>>>,
    /// The VPC's files, once read
    vpc: Rc<RefCell<Option<Vec<PointCloudFile>>>>,
    /// LiDAR HD's vector tiles read, the most recent last (`LIDAR_HD_TILES_KEPT`)
    tiles: Rc<RefCell<VecDeque<(Tile, Vec<PointCloudFile>)>>>,
    /// The files open, the first opened first
    open: Vec<String>,
    /// The page's request in flight, aborted by the next
    #[cfg(target_arch = "wasm32")]
    controller: Option<web_sys::AbortController>,
}

/// A whole file (a VPC, a vector tile)
async fn fetch(url: &str) -> Result<Vec<u8>, String> {
    #[cfg(target_arch = "wasm32")]
    return crate::render::layers::tiles3d::fetch::fetch_bytes(url, None, false, "low")
        .await
        .map_err(|e| format!("{url}: {e:?}"));
    #[cfg(not(target_arch = "wasm32"))]
    return crate::host::native::fetch_bytes(url, false, &crate::host::Abort::default())
        .await
        .map_err(|e| format!("{url}: {e}"));
}

impl Follow {
    /// Files from `source`, none open under `min_zoom`, `max_files` at most
    pub fn new(source: FilesSource, min_zoom: f64, max_files: usize) -> Self {
        Self {
            source,
            min_zoom,
            max_files: max_files.max(1),
            asked: None,
            generation: Rc::default(),
            arrived: Rc::default(),
            vpc: Rc::default(),
            tiles: Rc::default(),
            open: Vec::new(),
            #[cfg(target_arch = "wasm32")]
            controller: None,
        }
    }

    /// The files to open now that an answer arrived: the nearest its center, those open first; none before
    pub fn take(&mut self) -> Option<Vec<String>> {
        let (found, center) = self.arrived.borrow_mut().take()?;

        self.open = files::nearest(&found, center, &self.open, self.max_files);

        Some(self.open.clone())
    }

    /// The camera stopped over `view` (west, south, east, north) about `center` at `zoom`: the files over it asked
    /// when it is another view than the last asked; `redraw` once they arrive
    pub fn ask(&mut self, (view, center, zoom): ([f64; 4], [f64; 2], f64), redraw: &Rc<dyn Fn()>) {
        let key = [view[0], view[1], view[2], view[3], zoom];

        if self.asked == Some(key) {
            return;
        }
        self.asked = Some(key);

        let generation = self.generation.get().wrapping_add(1);

        self.generation.set(generation);
        if zoom < self.min_zoom {
            *self.arrived.borrow_mut() = Some((Vec::new(), center));
            redraw();

            return;
        }

        let found = self.found(view, center);
        let (arrived, latest, redraw) = (self.arrived.clone(), self.generation.clone(), redraw.clone());

        crate::host::spawn(async move {
            match found.await {
                // An answer to a view since left is dropped
                Ok(files) if latest.get() == generation => {
                    *arrived.borrow_mut() = Some((files, center));
                    redraw();
                }
                Ok(_) => {}
                Err(e) => crate::host::warn(&format!("isard: a point cloud's files: {e}")),
            }
        });
    }

    /// The files over `view` near `center`, from the source
    fn found(
        &mut self,
        view: [f64; 4],
        center: [f64; 2],
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Vec<PointCloudFile>, String>>>> {
        match &self.source {
            FilesSource::Vpc(url) => {
                let (url, kept) = (url.clone(), self.vpc.clone());

                Box::pin(async move {
                    let all = match kept.borrow().clone() {
                        Some(all) => all,
                        None => {
                            let base = (!url.starts_with("data:")).then_some(url.as_str());
                            let all = files::vpc(&fetch(&url).await?, base)?;

                            kept.borrow_mut().replace(all.clone());
                            all
                        }
                    };

                    Ok(all
                        .into_iter()
                        .filter(|file| files::overlaps(file.bbox, view))
                        .collect())
                })
            }
            FilesSource::LidarHd => {
                let tiles = self.tiles.clone();

                Box::pin(async move {
                    let Some((near, wanted)) = files::lidar_hd_near(view, center) else {
                        return Ok(Vec::new());
                    };
                    let mut parts = Vec::new();

                    for tile in wanted {
                        parts.extend(lidar_hd_tile(&tiles, tile).await?);
                    }

                    Ok(files::lidar_hd_files(parts, near))
                })
            }
            FilesSource::Own(own) => self.own(own.clone(), view, center),
        }
    }

    /// The page's files over the view: its function called with a signal the next request aborts
    #[cfg(target_arch = "wasm32")]
    fn own(
        &mut self,
        own: OwnFiles,
        view: [f64; 4],
        center: [f64; 2],
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Vec<PointCloudFile>, String>>>> {
        use wasm_bindgen::JsCast;

        if let Some(controller) = self.controller.take() {
            controller.abort();
        }

        let controller = web_sys::AbortController::new().ok();
        let options = js_sys::Object::new();
        let _ = js_sys::Reflect::set(
            &options,
            &"center".into(),
            &js_sys::Float64Array::from(&center[..]).into(),
        );
        if let Some(controller) = &controller {
            let _ = js_sys::Reflect::set(&options, &"signal".into(), &controller.signal().into());
        }
        self.controller = controller;

        let called = own.call2(
            &wasm_bindgen::JsValue::NULL,
            &js_sys::Array::of4(&view[0].into(), &view[1].into(), &view[2].into(), &view[3].into()).into(),
            &options.into(),
        );

        Box::pin(async move {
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
        })
    }

    /// The application's files over the view
    #[cfg(not(target_arch = "wasm32"))]
    #[allow(clippy::unused_self, reason = "the page's keeps its request to abort it")]
    fn own(
        &mut self,
        own: OwnFiles,
        view: [f64; 4],
        center: [f64; 2],
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Vec<PointCloudFile>, String>>>> {
        own(view, center)
    }
}

/// A vector tile of LiDAR HD's tiles: from those kept (the most recent last) or fetched (none where there is none: a
/// 404)
async fn lidar_hd_tile(
    kept: &Rc<RefCell<VecDeque<(Tile, Vec<PointCloudFile>)>>>,
    tile: Tile,
) -> Result<Vec<PointCloudFile>, String> {
    let found = {
        let mut kept = kept.borrow_mut();
        let at = kept.iter().position(|(t, _)| *t == tile);

        at.and_then(|i| kept.remove(i))
    };

    let files = match found {
        Some((_, files)) => files,
        None => match fetch(&files::lidar_hd_tile_url(tile)).await {
            Ok(bytes) => files::lidar_hd_tile(&bytes, tile)?,
            Err(e) if e.contains("404") => Vec::new(),
            Err(e) => return Err(e),
        },
    };
    let mut kept = kept.borrow_mut();

    kept.push_back((tile, files.clone()));
    while kept.len() > files::LIDAR_HD_TILES_KEPT {
        kept.pop_front();
    }

    Ok(files)
}
