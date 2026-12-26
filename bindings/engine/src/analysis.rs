//! The page's calls of the visibility analyses (`isard_analysis::visibility`): the clipping volume, the lines of sight,
//! the viewshed.
//! The engine's state and what a frame draws of them are `isard_layers::layered_map`'s, the same on Metal; here the page's objects
//! read, and the lines measured by this backend's probes.

use crate::engine::Engine;
#[cfg(target_arch = "wasm32")]
use isard_analysis::visibility::clip::ClipVolume;
use isard_analysis::visibility::clip::PlacedVolume;
#[cfg(target_arch = "wasm32")]
use isard_analysis::visibility::sight::{self, LineOfSightEnds};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

impl Engine {
    /// Shows what can be seen from points from now on (`Map::set_viewshed`: one observer or a list of them, as JSON),
    /// None taking the viewshed off; the page's `setViewshed`, an application's, a test's
    ///
    /// # Errors
    ///
    /// When `json` is not observers: the viewshed is left as it was
    pub fn show_viewshed(&mut self, json: Option<&str>) -> Result<(), String> {
        self.map_view.layered.set_viewshed(json)?;
        (self.map_view.redraw)();

        Ok(())
    }

    /// Cuts the 3D layers by a volume already placed (an application's, a test's), None: the layers whole again
    pub fn clip_by(&mut self, volume: Option<PlacedVolume>) {
        self.map_view.layered.clip_volume = volume;
        (self.map_view.redraw)();
    }
}

/// The page's object as JSON, read by serde; what JSON cannot hold (a function, a cycle) reads as an empty object
#[cfg(target_arch = "wasm32")]
fn json_of(value: &JsValue) -> String {
    js_sys::JSON::stringify(value).map_or_else(|_| "{}".to_owned(), String::from)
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
            self.map_view.layered.set_clip_volume(None);
        } else {
            self.map_view
                .layered
                .set_clip_volume(Some(&ClipVolume::from_json(&json_of(volume))?));
        }
        (self.map_view.redraw)();

        Ok(())
    }

    /// Shows what can be seen from points: one observer (`ViewshedOptions`) or a list of them; undefined or an empty
    /// list takes the viewshed off. An observer without its position as `[longitude, latitude]` throws, the viewshed
    /// left as it was
    ///
    /// # Errors
    ///
    /// When `observers` are not observers (`Settings::from_json`)
    #[wasm_bindgen(js_name = setViewshed)]
    pub fn set_viewshed(&mut self, observers: &JsValue) -> Result<(), crate::host::Error> {
        if observers.is_undefined() || observers.is_null() {
            self.show_viewshed(None)?;
        } else {
            self.show_viewshed(Some(&json_of(observers)))?;
        }

        Ok(())
    }

    /// Whether a point sees another, between the page's `ends` (`LineOfSightEnds`): what the line measured
    /// (`LineOfSightResult`: the first surface in the way placed along it, the relief's profile under it), undefined
    /// until measured (a frame asked for meanwhile). Only what the last frame loaded stands in the way
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the object is not a line's ends
    #[wasm_bindgen(js_name = lineOfSight)]
    pub fn line_of_sight(&mut self, ends: &JsValue) -> Result<JsValue, crate::host::Error> {
        let ends = LineOfSightEnds::from_json(&json_of(ends))?.numbers()?;
        let Some(measure) = self.measure_sight(ends) else {
            return Ok(JsValue::UNDEFINED);
        };
        let result = sight::result(ends, &measure, |lon, lat| {
            self.map_view.layered.map.elevation_at(lon, lat)
        });
        let json = serde_json::to_string(&result).map_err(|e| format!("line of sight: {e}"))?;

        js_sys::JSON::parse(&json)
    }

    /// Draws the page's lines of sight (a list of `LineOfSightOptions`), an empty list taking the drawn lines off
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when an object is not a line of sight, or a color is not a CSS color
    #[wasm_bindgen(js_name = setSightLines)]
    pub fn set_sight_lines(&mut self, lines: &JsValue) -> Result<(), crate::host::Error> {
        self.map_view.layered.set_sight_lines(&json_of(lines))?;
        (self.map_view.redraw)();

        Ok(())
    }
}
