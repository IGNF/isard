//! The files of a cloud cut in files, read for a node of its tree (`isard_layers::lidar::source`): a Virtual Point
//! Cloud's at once (`isard_layers::lidar::files::vpc`), a cell's of `LiDAR HD`'s index (its vector tile) or of the
//! page's or the application's own (its function called with the cell's box). The browser's engine and the native one
//! alike

use isard_layers::lidar::files::PointCloudFile;
use isard_layers::lidar::files::lidar_hd::{self, Tile};
use isard_layers::lidar::source::Files;

/// The page's own files of a cell: `(bbox: [west, south, east, north], { signal }) => Promise<{ url, bbox }[]>`, as
/// `PointCloudOptions.files`
#[cfg(target_arch = "wasm32")]
pub type OwnFiles = js_sys::Function;

/// The application's own files of a cell (west, south, east, north, degrees)
#[cfg(not(target_arch = "wasm32"))]
pub type OwnFiles =
    std::rc::Rc<dyn Fn([f64; 4]) -> crate::host::native::LocalFuture<Result<Vec<PointCloudFile>, String>>>;

/// Where a cloud's files come from
#[derive(Clone)]
pub enum FilesSource {
    /// A Virtual Point Cloud at a URL (a `data:` URL holds it), read once
    Vpc(String),
    /// The IGN's `LiDAR HD` over France, its index's vector tiles
    LidarHd,
    /// The page's or the application's own
    Own(OwnFiles),
}

impl FilesSource {
    /// The tree's files (`Files`) and the function giving them, the page's own asked for each cell of `zoom`
    #[must_use]
    pub fn split(self, zoom: u32) -> (Files, Option<OwnFiles>) {
        match self {
            Self::Vpc(url) => (Files::Vpc(url), None),
            Self::LidarHd => (Files::LidarHd, None),
            Self::Own(own) => (Files::Asked { zoom }, Some(own)),
        }
    }
}

/// The files of the VPC at `url` (a `data:` URL holds one; the others' files against it)
pub(super) async fn vpc(url: String) -> Result<Vec<PointCloudFile>, String> {
    #[cfg(target_arch = "wasm32")]
    let bytes = super::hierarchy::browser_fetch(isard_system::Request {
        priority: isard_system::Priority::Low,
        ..isard_system::Request::new(&url)
    })
    .await?;
    #[cfg(not(target_arch = "wasm32"))]
    let bytes = crate::host::native::fetch_bytes(&url, false, &crate::host::Abort::default()).await?;

    isard_layers::lidar::files::vpc::files(&bytes, (!url.starts_with("data:")).then_some(&url))
}

/// Starts reading the files of `LiDAR HD`'s vector tile `tile` (none where there is none: a 404) by the decoding
/// workers (`loadLidarHdTile`, the point cloud module's `isard_layers::lidar::files::lidar_hd`: the engine carries no
/// vector tile decoder)
#[cfg(target_arch = "wasm32")]
pub(super) fn lidar_hd_tile(
    loader: &wasm_bindgen::JsValue,
    tile: Tile,
) -> Result<impl Future<Output = Result<Vec<PointCloudFile>, String>> + use<>, String> {
    use crate::{js::get as js_get, render::layers::tiles3d::next_request};
    use wasm_bindgen::JsCast;

    let url = lidar_hd::index_tile_url(tile);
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

    Ok(async move {
        let bytes = wasm_bindgen_futures::JsFuture::from(promise)
            .await
            .map_err(|e| format!("{url}: {e:?}"))?;

        Ok(isard_layers::lidar::files::from_bytes(
            &js_sys::Uint8Array::new(&bytes).to_vec(),
        ))
    })
}

/// The files of `LiDAR HD`'s vector tile `tile` (none where there is none: a 404)
#[cfg(not(target_arch = "wasm32"))]
pub(super) async fn lidar_hd_tile(tile: Tile, abort: crate::host::Abort) -> Result<Vec<PointCloudFile>, String> {
    let url = lidar_hd::index_tile_url(tile);

    match crate::host::native::fetch_bytes(&url, false, &abort).await {
        Ok(bytes) => lidar_hd::read_index_tile(&bytes, tile),
        Err(e) if e.ends_with("status 404") => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// Starts asking the page's function for its files over a cell's box (`bbox`: west, south, east, north), with a
/// signal that stops it: the request's controller and the files to come
#[cfg(target_arch = "wasm32")]
pub(super) fn own(
    own: &OwnFiles,
    bbox: [f64; 4],
) -> (
    Option<web_sys::AbortController>,
    impl Future<Output = Result<Vec<PointCloudFile>, String>> + use<>,
) {
    use wasm_bindgen::JsCast;

    let controller = web_sys::AbortController::new().ok();
    let options = js_sys::Object::new();

    if let Some(controller) = &controller {
        let _ = js_sys::Reflect::set(&options, &"signal".into(), &controller.signal().into());
    }

    let called = own.call2(
        &wasm_bindgen::JsValue::NULL,
        &js_sys::Array::of4(&bbox[0].into(), &bbox[1].into(), &bbox[2].into(), &bbox[3].into()).into(),
        &options.into(),
    );

    (controller, async move {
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
