//! A cloud cut in files following the camera: the files over the view asked each time the camera stops (a VPC's,
//! `LiDAR HD`'s tiles', or the page's or the application's own, read by `isard_layers::lidar::files`), the nearest its
//! center kept (`isard_lidar::traversal::nearest`), none under its zoom. The browser's engine and the native one alike

use isard_layers::lidar::files::lidar_hd::{self, Tile};
use isard_layers::lidar::files::{self, PointCloudFile, vpc};
use lidar::traversal::nearest;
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
    /// The IGN's `LiDAR HD` over France, its tiles' vector tiles
    LidarHd,
    /// The page's or the application's own
    Own(OwnFiles),
}

/// Files found over a view (as they come)
type Found = std::pin::Pin<Box<dyn Future<Output = Result<Vec<PointCloudFile>, String>>>>;

/// The files found over the view of the last request, and its center
type Arrived = Rc<RefCell<Option<(Vec<PointCloudFile>, [f64; 2])>>>;

/// Vector tiles of `LiDAR HD`'s index kept read, the most recent
const KEPT_INDEX_TILES: usize = 32;

/// Vector tiles read and their files, the most recent last
type KeptTiles = Rc<RefCell<VecDeque<(Tile, Vec<PointCloudFile>)>>>;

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
    arrived: Arrived,
    /// The VPC's files, once read
    vpc: Rc<RefCell<Option<Vec<PointCloudFile>>>>,
    /// `LiDAR HD`'s vector tiles read, the most recent last (`LIDAR_HD_TILES_KEPT`)
    tiles: KeptTiles,
    /// The files open, the first opened first
    open: Vec<String>,
    /// The page's request in flight, aborted by the next
    #[cfg(target_arch = "wasm32")]
    controller: Option<web_sys::AbortController>,
    reader: Reader,
}

/// Reads a cloud's files: a VPC by the engine (JSON, `isard_layers::lidar::files::vpc`); a vector tile of `LiDAR HD`'s
/// tiles in a browser by the decoding workers (`loadLidarHdTile`, the point cloud module's
/// `isard_layers::lidar::files::lidar_hd`: the engine carries no vector tile decoder), natively by the same code
#[derive(Clone)]
struct Reader {
    #[cfg(target_arch = "wasm32")]
    loader: Option<wasm_bindgen::JsValue>,
}

impl Reader {
    /// The files of the VPC at `url` (a `data:` URL holds one; the others' files against it)
    async fn vpc(&self, url: &str) -> Result<Vec<PointCloudFile>, String> {
        #[cfg(target_arch = "wasm32")]
        let bytes = super::hierarchy::browser_fetch(isard_system::Request {
            priority: isard_system::Priority::Low,
            ..isard_system::Request::new(url)
        })
        .await?;
        #[cfg(not(target_arch = "wasm32"))]
        let bytes = crate::host::native::fetch_bytes(url, false, &crate::host::Abort::default()).await?;

        vpc::files(&bytes, (!url.starts_with("data:")).then_some(url))
    }

    /// The files of `LiDAR HD`'s vector tile `tile` (none where there is none: a 404)
    #[cfg(target_arch = "wasm32")]
    async fn lidar_hd_tile(&self, tile: Tile) -> Result<Vec<PointCloudFile>, String> {
        use crate::{js::get as js_get, render::layers::tiles3d::next_request};
        use wasm_bindgen::JsCast;

        let url = lidar_hd::index_tile_url(tile);
        let loader = self
            .loader
            .as_ref()
            .ok_or("LiDAR HD's tiles are read by the decoding workers")?;
        let load: js_sys::Function = js_get(loader, "loadLidarHdTile")
            .dyn_into()
            .map_err(|_| "the decoding workers do not read LiDAR HD's tiles")?;
        let (z, x, y) = tile;
        let promise: js_sys::Promise = load
            .call3(
                loader,
                &next_request().into(),
                &url.as_str().into(),
                &js_sys::Uint32Array::from(&[z, x, y][..]).into(),
            )
            .map_err(|e| format!("{e:?}"))?
            .dyn_into()
            .map_err(|_| "loadLidarHdTile gave no promise")?;
        let bytes = wasm_bindgen_futures::JsFuture::from(promise)
            .await
            .map_err(|e| format!("{url}: {e:?}"))?;

        Ok(files::from_bytes(&js_sys::Uint8Array::new(&bytes).to_vec()))
    }

    /// The files of `LiDAR HD`'s vector tile `tile` (none where there is none: a 404)
    #[cfg(not(target_arch = "wasm32"))]
    async fn lidar_hd_tile(&self, tile: Tile) -> Result<Vec<PointCloudFile>, String> {
        let url = lidar_hd::index_tile_url(tile);

        match crate::host::native::fetch_bytes(&url, false, &crate::host::Abort::default()).await {
            Ok(bytes) => lidar_hd::read_index_tile(&bytes, tile),
            Err(e) if e.ends_with("status 404") => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }
}

impl Follow {
    /// Files from `source`, none open under `min_zoom`, `max_files` at most; `loader` the decoding workers, which read
    /// them in a browser
    pub fn new(
        source: FilesSource,
        (min_zoom, max_files): (f64, usize),
        #[cfg(target_arch = "wasm32")] loader: Option<wasm_bindgen::JsValue>,
    ) -> Self {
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
            reader: Reader {
                #[cfg(target_arch = "wasm32")]
                loader,
            },
        }
    }

    /// The files to open now that an answer arrived: the nearest its center, those open first; none before
    pub fn take(&mut self) -> Option<Vec<String>> {
        let (found, center) = self.arrived.borrow_mut().take()?;

        self.open = nearest(&found, center, &self.open, self.max_files);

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
    fn found(&mut self, view: [f64; 4], center: [f64; 2]) -> Found {
        match &self.source {
            FilesSource::Vpc(url) => {
                let (url, kept, reader) = (url.clone(), self.vpc.clone(), self.reader.clone());

                Box::pin(async move {
                    // Its borrow ended before the files read are kept
                    let cached = kept.borrow().clone();
                    let all = if let Some(all) = cached {
                        all
                    } else {
                        let all = reader.vpc(&url).await?;

                        kept.borrow_mut().replace(all.clone());
                        all
                    };

                    Ok(all
                        .into_iter()
                        .filter(|file| files::overlaps(file.bbox, view))
                        .collect())
                })
            }
            FilesSource::LidarHd => {
                let (tiles, reader) = (self.tiles.clone(), self.reader.clone());

                Box::pin(async move {
                    let Some((near, wanted)) = lidar_hd::near_center(view, center) else {
                        return Ok(Vec::new());
                    };
                    let mut parts = Vec::new();

                    for tile in wanted {
                        parts.extend(lidar_hd_tile(&tiles, &reader, tile).await?);
                    }

                    Ok(lidar_hd::files_near(parts, near))
                })
            }
            FilesSource::Own(own) => {
                let own = own.clone();

                self.own(&own, view, center)
            }
        }
    }

    /// The page's files over the view: its function called with a signal the next request aborts
    #[cfg(target_arch = "wasm32")]
    fn own(&mut self, own: &OwnFiles, view: [f64; 4], center: [f64; 2]) -> Found {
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
    #[expect(clippy::unused_self, reason = "the page's keeps its request to abort it")]
    fn own(&mut self, own: &OwnFiles, view: [f64; 4], center: [f64; 2]) -> Found {
        own(view, center)
    }
}

/// A vector tile of `LiDAR HD`'s tiles: from those kept (the most recent last) or read
async fn lidar_hd_tile(kept: &KeptTiles, reader: &Reader, tile: Tile) -> Result<Vec<PointCloudFile>, String> {
    let found = {
        let mut kept = kept.borrow_mut();
        let at = kept.iter().position(|(t, _)| *t == tile);

        at.and_then(|i| kept.remove(i))
    };

    let files = match found {
        Some((_, files)) => files,
        None => reader.lidar_hd_tile(tile).await?,
    };
    let mut kept = kept.borrow_mut();

    kept.push_back((tile, files.clone()));
    while kept.len() > KEPT_INDEX_TILES {
        kept.pop_front();
    }

    Ok(files)
}
