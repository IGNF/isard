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
use isard_analysis::visibility::viewshed::{Reach, relief_tiles};
use isard_map::camera::View;
use isard_map::camera::tiles::TileId;
use isard_rhi::memory::Object;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

impl Engine {
    /// Whether a viewshed is set: the camera's depth of the solid scene is then drawn
    pub(in crate::engine) fn wants_viewshed(&self) -> bool {
        self.map.viewshed.wanted()
    }

    /// The relief round the viewshed's observers, the projectors throwing an image and along the lines of sight drawn
    /// (`relief_tiles`): its mesh's tiles and the elevation tiles they take their heights from, empty without them or
    /// relief
    pub(in crate::engine) fn observed_relief(&self, view: &View) -> (Vec<TileId>, Vec<TileId>) {
        let Some((terrain, _)) = &self.map.map.terrain else {
            return (Vec::new(), Vec::new());
        };
        let projectors = self.projector_observers().map(Reach::from);
        let sights = self.map.sights.reaches();

        // Without observers nor lines, none
        relief_tiles(
            self.map.viewshed.reaches().chain(projectors).chain(sights),
            view.body.circumference(),
            terrain.options.max_z,
        )
    }

    /// The viewshed's frame seen from `view` on a canvas of `size` device pixels (`Map::viewshed`), reading
    /// `camera_depth` (the camera's depth of the solid scene), and the views of its cubes' faces written in their
    /// groups; nothing without a viewshed
    pub(in crate::engine) fn prepare_viewshed(&mut self, view: &View, size: (u32, u32), camera_depth: Option<Object>) {
        if !self.wants_viewshed() {
            return;
        }

        // The relief under each observer as drawn there, measured first: the probes need the whole engine
        let observers: Vec<_> = self.map.viewshed.reaches().map(|reach| reach.from).collect();
        let grounds: Vec<f64> = observers
            .iter()
            .map(|position| self.relief_drawn(position.x, position.y))
            .collect();
        // Asked for the observers in their order
        let mut grounds = grounds.into_iter();
        let exaggeration = self.map.map.terrain.as_ref().map(|(_, e)| f64::from(*e));

        self.map.viewshed.prepare(
            &self.shared.memory,
            (view, size, self.pixel_ratio as f32),
            camera_depth,
            (|_, _| grounds.next().unwrap_or(0.0), exaggeration),
        );

        let faces = self.map.viewshed.observer_depths();

        while self.viewshed_views.len() < faces.len() {
            self.viewshed_views
                .push(self.view_binding.separate_group(&self.shared.memory));
        }
        // The scene as it stands, seen off the camera (`NO_CLIP`)
        for ((face, _), group) in faces.iter().zip(&self.viewshed_views) {
            crate::render::shared::view::write_as(
                &self.gpu.queue,
                &group.buffer,
                face,
                (0, true),
                &crate::render::shared::view::NO_CLIP,
            );
        }
    }

    /// Shows what can be seen from points from now on (`Map::set_viewshed`: one observer or a list of them, as JSON),
    /// None taking the viewshed off; the page's `setViewshed`, an application's, a test's
    ///
    /// # Errors
    ///
    /// When `json` is not observers: the viewshed is left as it was
    pub fn show_viewshed(&mut self, json: Option<&str>) -> Result<(), String> {
        self.map.set_viewshed(json)?;
        (self.redraw)();

        Ok(())
    }

    /// Cuts the 3D layers by a volume already placed (an application's, a test's), None: the layers whole again
    pub fn clip_by(&mut self, volume: Option<PlacedVolume>) {
        self.map.clip_volume = volume;
        (self.redraw)();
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
            self.map.set_clip_volume(None);
        } else {
            self.map
                .set_clip_volume(Some(&ClipVolume::from_json(&json_of(volume))?));
        }
        (self.redraw)();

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
        let result = sight::result(ends, &measure, |lon, lat| self.map.map.elevation_at(lon, lat));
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
        self.map.set_sight_lines(&json_of(lines))?;
        (self.redraw)();

        Ok(())
    }
}
