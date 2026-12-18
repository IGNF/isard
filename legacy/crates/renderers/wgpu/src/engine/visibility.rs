//! The page's calls of the visibility analyses (`isard_analysis::visibility`): the clipping volume. The engine's state
//! and what a frame draws of them are `isard_engine`'s, the same on Metal; here only the page's objects read.

use crate::engine::Engine;
#[cfg(target_arch = "wasm32")]
use isard_analysis::visibility::clip::ClipVolume;
use isard_analysis::visibility::clip::PlacedVolume;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

impl Engine {
    /// Cuts the 3D layers by a volume already placed (an application's, a test's), None: the layers whole again
    pub fn clip_by(&mut self, volume: Option<PlacedVolume>) {
        self.map.clip_volume = volume;
        (self.redraw)();
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
    /// Cuts the 3D layers by a volume, the page's object (`ClipVolume`: a box, a cylinder or a prism on a polygon);
    /// undefined: the layers whole again
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the object is not a clipping volume (no `shape`, a size missing)
    #[wasm_bindgen(js_name = setClipVolume)]
    pub fn set_clip_volume(&mut self, volume: &JsValue) -> Result<(), crate::host::Error> {
        if volume.is_undefined() {
            self.map.set_clip_volume(None);
        } else {
            let json = js_sys::JSON::stringify(volume).map_or_else(|_| "{}".to_owned(), String::from);

            self.map.set_clip_volume(Some(&ClipVolume::from_json(&json)?));
        }
        (self.redraw)();

        Ok(())
    }
}
