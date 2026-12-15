//! Where the files of a cloud cut in files come from (`isard_layers::lidar::source`): a Virtual Point Cloud's and a
//! cell's of `LiDAR HD`'s index are read by their tasks (`isard_layers::lidar::task`); the page's or the
//! application's own are asked of its function with the cell's box

use isard_layers::lidar::files::PointCloudFile;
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
