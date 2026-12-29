//! The page's calls of the visibility analyses (`isard_analysis::visibility`): the clipping volume, the lines of sight,
//! the viewshed.
//! The engine's state and what a frame draws of them are `isard_layers::layered_map`'s, the same on Metal; here the page's objects
//! read, and the lines measured by this backend's probes.

use crate::engine::Engine;
#[cfg(target_arch = "wasm32")]
use crate::js::json_of;
#[cfg(target_arch = "wasm32")]
use isard_analysis::visibility::clip::ClipVolume;
use isard_analysis::visibility::clip::PlacedVolume;
#[cfg(target_arch = "wasm32")]
use isard_analysis::visibility::clip::handles::{Drag, Ground};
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

    /// The edges and the handles of the page's `volume` (`ClipVolume`) on the screen: how many edges, four numbers each
    /// (its ends), then three a handle (its place, 1 for the one that moves the volume, else 0); NaN out of sight
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the object is not a clipping volume
    #[wasm_bindgen(js_name = clipVolumeHandles)]
    pub fn clip_volume_handles(
        &self,
        #[wasm_bindgen(unchecked_param_type = "ClipVolume")] volume: &JsValue,
    ) -> Result<Vec<f64>, crate::host::Error> {
        let volume = ClipVolume::from_json(&json_of(volume))?;

        Ok(
            volume.handles_on_screen(self.ground_under(&volume), |lon, lat, height| {
                self.screen_point(lon, lat, Some(height))
            }),
        )
    }

    /// What dragging a handle of `volume` (its `index` among `clipVolumeHandles`') changes of it: the fields to put in
    /// place of its own; undefined for a drag that says nothing. `drag`: where the handle was pressed, where the pointer
    /// is (CSS pixels, x and y each), and the longitude and latitude of the ground pressed (NaN off the ground)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the object is not a clipping volume
    #[wasm_bindgen(js_name = dragClipVolume, unchecked_return_type = "Partial<ClipVolume> | undefined")]
    pub fn drag_clip_volume(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "ClipVolume")] volume: &JsValue,
        index: usize,
        drag: &[f64],
    ) -> Result<JsValue, crate::host::Error> {
        let volume = ClipVolume::from_json(&json_of(volume))?;
        let &[start_x, start_y, x, y, lon, lat] = drag else {
            return Ok(JsValue::UNDEFINED);
        };
        let under_pointer = self.ground_mercator(x, y).map(isard_geodesy::crs::lon_lat);
        let grabbed = glam::DVec2::new(lon, lat);
        let drag = Drag {
            start: glam::DVec2::new(start_x, start_y),
            now: glam::DVec2::new(x, y),
            ground: under_pointer.filter(|_| grabbed.is_finite()).map(|now| (grabbed, now)),
        };
        let changed = volume.dragged(index, drag, self.ground_under(&volume), |lon, lat, height| {
            self.screen_point(lon, lat, Some(height))
        });
        let Some(changed) = changed else {
            return Ok(JsValue::UNDEFINED);
        };
        let json = serde_json::to_string(&changed).map_err(|e| format!("clip volume: {e}"))?;

        Ok(js_sys::JSON::parse(&json)?)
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
        // The view it was measured in: the last frame's
        let Some(view) = &self.map_view.layered.map.nav.drawn else {
            return Ok(JsValue::UNDEFINED);
        };
        let result = sight::result(&measure, view, |lon, lat| {
            self.map_view.layered.map.elevation_at(lon, lat)
        });
        let json = serde_json::to_string(&result).map_err(|e| format!("line of sight: {e}"))?;

        Ok(js_sys::JSON::parse(&json)?)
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

#[cfg(target_arch = "wasm32")]
impl Engine {
    /// The body and the relief under a clipping volume
    fn ground_under(&self, volume: &ClipVolume) -> Ground {
        let center = volume.center();
        let map = &self.map_view.layered.map;

        Ground {
            radius: map.nav.camera.body.radius,
            relief: map.elevation_at(center.x, center.y).unwrap_or(0.0),
            sea: map.sea_level(center.x, center.y),
        }
    }
}
