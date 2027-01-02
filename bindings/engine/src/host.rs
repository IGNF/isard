//! The host the engine is built for: the browser's in WebAssembly (`cartography::raster::browser::Browser`), isard's
//! own natively (`isard_layers::xyz::native::Native`), and what its exports take and return of it. The clock, the
//! tasks and the console are `isard_system::platform`'s.

use isard_layers::xyz::host::RasterHost;

/// The host the crate is built for
#[cfg(not(target_arch = "wasm32"))]
pub type Platform = isard_layers::xyz::native::Native;
/// The host the crate is built for
#[cfg(target_arch = "wasm32")]
pub type Platform = crate::cartography::raster::browser::Browser;

/// A decoded image of the host
pub type Image = <Platform as RasterHost>::Image;
/// An image as an export takes it from the application: the page's `ImageBitmap` in a browser, the host's natively
#[cfg(target_arch = "wasm32")]
pub type GivenImage = web_sys::ImageBitmap;
/// An image as an export takes it from the application: the page's `ImageBitmap` in a browser, the host's natively
#[cfg(not(target_arch = "wasm32"))]
pub type GivenImage = Image;
/// The abort of a host's request
pub type Abort = <Platform as RasterHost>::Abort;
/// The tiles an application draws itself
pub type TileLoader = <Platform as RasterHost>::TileLoader;
/// A raster's grid as the application gives it (`addRaster`'s `grid`)
pub type SourceGrid = <Platform as RasterHost>::SourceGrid;

/// An export's error: a JavaScript `Error` in a browser, thrown to the page; a message natively
#[cfg(target_arch = "wasm32")]
pub struct Error(wasm_bindgen::JsValue);
/// An export's error: the message alone, there being no page to throw to
#[cfg(not(target_arch = "wasm32"))]
pub type Error = String;

/// A message as an `Error` of its own, said to be isard's: a text thrown as it is has no `message` nor stack
#[cfg(target_arch = "wasm32")]
impl From<&str> for Error {
    fn from(message: &str) -> Self {
        let message = message.strip_prefix("isard: ").unwrap_or(message);

        Self(wasm_bindgen::JsError::new(&format!("isard: {message}")).into())
    }
}

#[cfg(target_arch = "wasm32")]
impl From<String> for Error {
    fn from(message: String) -> Self {
        Self::from(message.as_str())
    }
}

/// What the browser threw, thrown on
#[cfg(target_arch = "wasm32")]
impl From<wasm_bindgen::JsValue> for Error {
    fn from(thrown: wasm_bindgen::JsValue) -> Self {
        Self(thrown)
    }
}

#[cfg(target_arch = "wasm32")]
impl From<Error> for wasm_bindgen::JsValue {
    fn from(error: Error) -> Self {
        error.0
    }
}
