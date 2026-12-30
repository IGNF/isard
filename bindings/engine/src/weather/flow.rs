//! The flow layer on wgpu: its page API (`FlowLayer` of `generated/weather/flow.ts`, generated from
//! `isard_layers::fields::api`). The layer itself is `isard_layers::fields::layer` (its fields at their times, its
//! particles and trails in `isard_graphic_engine`), drawn from its list by the renderer, stepped in each frame while it
//! plays (`ViewHost::play`).

use crate::engine::Engine;
#[cfg(target_arch = "wasm32")]
use crate::js::{floats, get, list, milliseconds, number, numbers, object};
#[cfg(target_arch = "wasm32")]
use isard_data::grids::Grid;
#[cfg(target_arch = "wasm32")]
use isard_layers::fields::image::{self, ImageFields};
#[cfg(target_arch = "wasm32")]
use isard_layers::fields::layer::FlowStyle;
use isard_layers::fields::layer::{FlowLayer, PARTICLES, TRAIL};
use isard_layers::fields::street_wind::StreetWindLayer;
#[cfg(target_arch = "wasm32")]
use isard_layers::fields::wind::{self, FlowField, TimedField, WindComponents};
use isard_layers::layered_map::frame::ViewHost as _;
#[cfg(target_arch = "wasm32")]
use js_sys::{Array, Float32Array};
use wasm_bindgen::prelude::*;

impl Engine {
    /// The flow layers' step in this frame at `now` (ms, the host's clock), the street wind layers' squares following
    /// the view first (`isard_layers::fields::step`): another frame asked while one plays or a square changed, one at the time
    /// a square that failed is asked for again
    pub(crate) fn advance_flows(&mut self, now: f64) {
        let step = isard_layers::fields::step::advance(
            self.map_view
                .layered
                .map
                .layers
                .layers_as_any_mut()
                .map(|(_, layer)| layer),
            &mut self.map_view.layered.street_wind_tasks,
            (&*self.shared.memory, &self.map_view.layered.map.nav.camera, now),
        );

        for error in &step.errors {
            isard_system::platform::warn(&format!("isard: {error}"));
        }
        if let Some(at) = step.wake_at {
            self.wake_at(at);
        }
        if step.again {
            (self.map_view.redraw)();
        }
    }

    /// The flow layer `id`, or the street wind layer `id`'s
    pub fn flow_mut(&mut self, id: u32) -> Option<&mut FlowLayer> {
        let (_, layer) = self.map_view.layered.map.layers.iter_mut().find(|(i, _)| *i == id)?;
        let layer = layer.as_any_mut()?;

        if layer.is::<StreetWindLayer>() {
            return layer.downcast_mut::<StreetWindLayer>().map(|street| &mut street.flow);
        }
        layer.downcast_mut::<FlowLayer>()
    }

    /// The flow layer `id`, redrawn after `change`
    fn change_flow(&mut self, id: u32, change: impl FnOnce(&mut FlowLayer)) {
        if let Some(layer) = self.flow_mut(id) {
            change(layer);
            (self.map_view.redraw)();
        }
    }
}

#[wasm_bindgen]
impl Engine {
    /// A flow layer of `particles` particles (default `PARTICLES`, rounded up to a multiple of 4096) with trails of `trail`
    /// positions (default `TRAIL`), still and without fields (`setFlowFields`)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the trails need a table past the GPU's largest texture
    #[wasm_bindgen(js_name = addFlow)]
    pub fn add_flow(&mut self, particles: Option<usize>, trail: Option<usize>) -> Result<u32, crate::host::Error> {
        let layer = FlowLayer::new(
            &*self.shared.memory,
            particles.unwrap_or(PARTICLES),
            trail.unwrap_or(TRAIL),
        )?;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// A flow layer's fields: `{ time, field }` objects (a model's hours), or one field alone (`{ width, height, u, v,
    /// bounds }`)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `fields` is neither
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = setFlowFields)]
    pub fn set_flow_fields(&mut self, id: u32, fields: &JsValue) -> Result<(), crate::host::Error> {
        let fields = if get(fields, "width").is_undefined() {
            list(fields, "fields")?
                .iter()
                .map(|f| page_timed_field(&f))
                .collect::<Result<_, _>>()?
        } else {
            vec![TimedField {
                time: 0.0,
                field: page_field(fields)?,
            }]
        };

        self.change_flow(id, |layer| layer.set_fields(fields));

        Ok(())
    }

    /// The time a flow layer's fields are mixed at (ms since 1970, or a `Date`); undefined: its first field's
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = setFlowTime)]
    pub fn set_flow_time(&mut self, id: u32, time: &JsValue) {
        let time = Some(time_of(time)).filter(|time| time.is_finite());

        self.change_flow(id, |layer| layer.set_time(time));
    }

    /// Whether a flow layer's fields are mixed at the map's time (`setMapTime`) rather than its own
    #[wasm_bindgen(js_name = setFlowClock)]
    pub fn set_flow_clock(&mut self, id: u32, clock: bool) {
        let time = self.map_view.layered.map.time;

        self.change_flow(id, |layer| {
            layer.clock = clock;
            layer.set_map_time(time);
        });
    }

    /// Whether a flow layer's particles move, a step each frame
    #[wasm_bindgen(js_name = setFlowPlaying)]
    pub fn set_flow_playing(&mut self, id: u32, playing: bool) {
        self.change_flow(id, |layer| layer.set_playing(playing));
    }

    /// The look of a flow layer's trails (`FlowStyle`)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when it is not such an object, or one of its colors is not a CSS color
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = setFlowStyle)]
    pub fn set_flow_style(&mut self, id: u32, style: &JsValue) -> Result<(), crate::host::Error> {
        let style = FlowStyle::from_json(&crate::js::json_of(style))?;

        let mut styled = Ok(());

        self.change_flow(id, |layer| styled = layer.set_style(&style));

        styled.map_err(crate::host::Error::from)
    }

    /// Moves a flow layer's particles by `seconds` at once, in the current view (a still image after so many steps);
    /// whether they moved (none in view, or no field: the map is not drawn again)
    #[wasm_bindgen(js_name = stepFlow)]
    pub fn step_flow(&mut self, id: u32, seconds: f64) -> bool {
        let (camera, shared) = (self.map_view.layered.map.nav.camera.clone(), self.shared.clone());
        let moved = self
            .flow_mut(id)
            .is_some_and(|layer| layer.step(&*shared.memory, seconds, &camera));

        if moved {
            (self.map_view.redraw)();
        }

        moved
    }

    /// A flow layer's velocity as weights of two fields on one grid, `{ east, north }` (the flows of a wind of 1 m/s
    /// towards the east and the north), in place of its fields at times; undefined: left as they are
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when one of the two is not a field
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = setFlowBasis)]
    pub fn set_flow_basis(&mut self, id: u32, basis: &JsValue) -> Result<(), crate::host::Error> {
        if !basis.is_object() {
            return Ok(());
        }

        let (east, north) = (page_field(&get(basis, "east"))?, page_field(&get(basis, "north"))?);

        self.change_flow(id, |layer| layer.set_basis(east, north));

        Ok(())
    }

    /// A flow layer's velocity as `weights[0]` times its basis' first field plus `weights[1]` times its second (a wind
    /// of so many m/s towards the east and the north): nothing sent but two numbers; undefined: left as they are
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `weights` are not two numbers
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = setFlowWeights)]
    pub fn set_flow_weights(&mut self, id: u32, weights: &JsValue) -> Result<(), crate::host::Error> {
        if weights.is_undefined() {
            return Ok(());
        }

        let [east, north] = numbers(weights, "weights")?;

        self.change_flow(id, |layer| layer.set_weights(east, north));

        Ok(())
    }

    /// The fields of a flow layer from grids (`readGrids`): their east and north components paired by time, level,
    /// ensemble member and place, sorted by time (`WindComponents`)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `grids` is not a list of grids, or an east component has several north ones, none with
    /// its name
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = windFields)]
    pub fn wind_fields(&self, grids: &JsValue, which: &JsValue) -> Result<Array, crate::host::Error> {
        let grids: Vec<Grid> = list(grids, "grids")?
            .iter()
            .map(|g| page_grid(&g))
            .collect::<Result<_, _>>()?;
        let which = WindComponents {
            u: get(which, "u").as_string(),
            v: get(which, "v").as_string(),
            level: page_level(&get(which, "level")),
            member: get(which, "member").as_f64().map(|member| member as i32),
        };

        Ok(wind::wind_fields(&grids, &which)?
            .iter()
            .map(timed_field_to_page)
            .collect())
    }

    /// The wind at a place and a time (east and north, m/s) from fields (`windFields`); undefined outside them. Only the
    /// fields of the hours around the time are read
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `fields` is not a list of fields, `time` neither a `Date` nor a number, or `lon_lat`
    /// not two numbers
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = windAt, unchecked_return_type = "[u: number, v: number] | undefined")]
    pub fn wind_at(&self, fields: &JsValue, time: &JsValue, lon_lat: &JsValue) -> Result<JsValue, crate::host::Error> {
        let [lon, lat] = numbers(lon_lat, "lonLat")?;
        let time = milliseconds(time).ok_or("time: a Date or a number of milliseconds expected")?;
        let mut fields: Vec<(f64, JsValue)> = list(fields, "fields")?
            .iter()
            .map(|field| (time_of(&get(&field, "time")), field))
            .collect();

        fields.sort_by(|a, b| a.0.total_cmp(&b.0));

        let times: Vec<f64> = fields.iter().map(|&(time, _)| time).collect();
        let (before, after) = isard_map::time::steps::around(&times, time);
        let around = before
            .into_iter()
            .chain(after)
            .map(|i| page_timed_field(&fields[i].1))
            .collect::<Result<Vec<TimedField>, _>>()?;

        Ok(wind::wind_at(&around, time, lon, lat).map_or(JsValue::UNDEFINED, |[u, v]| crate::js::pair(u, v)))
    }

    /// The fields of an image's RGBA pixels (`width` wide), as `fields` (`ImageFields`) says
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `fields` lacks its box or the range of a component
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = flowFieldsFromPixels)]
    pub fn flow_fields_from_pixels(
        &self,
        rgba: &[u8],
        width: usize,
        fields: &JsValue,
    ) -> Result<Array, crate::host::Error> {
        let fields = ImageFields {
            bounds: numbers(&get(fields, "bounds"), "bounds")?,
            u: numbers(&get(fields, "u"), "u")?,
            v: numbers(&get(fields, "v"), "v")?,
            count: number(fields, "count").map(|c| c as usize),
        };

        Ok(image::fields_from_pixels(rgba, width, &fields)
            .iter()
            .map(field_to_page)
            .collect())
    }
}

/// A page's time in ms since 1970, not a number for what is not one: such a field sorts after the others
#[cfg(target_arch = "wasm32")]
fn time_of(value: &JsValue) -> f64 {
    milliseconds(value).unwrap_or(f64::NAN)
}

/// A count a page's object gives (a grid's `width`), 0 if none
#[cfg(target_arch = "wasm32")]
fn count(object: &JsValue, key: &str) -> usize {
    number(object, key).unwrap_or(0.0) as usize
}

/// A page's level (`{ kind, value }`), none for undefined
#[cfg(target_arch = "wasm32")]
fn page_level(level: &JsValue) -> Option<(String, f64)> {
    level.is_object().then(|| {
        (
            get(level, "kind").as_string().unwrap_or_default(),
            number(level, "value").unwrap_or(f64::NAN),
        )
    })
}

/// A page's field (`FlowField`), an error for what is not one
#[cfg(target_arch = "wasm32")]
fn page_field(field: &JsValue) -> Result<FlowField, String> {
    Ok(FlowField {
        width: count(field, "width"),
        height: count(field, "height"),
        u: floats(&get(field, "u"), "a field's u")?,
        v: floats(&get(field, "v"), "a field's v")?,
        bounds: numbers(&get(field, "bounds"), "a field's bounds")?,
    })
}

/// A page's field at a time (`TimedField`), an error for what is not one
#[cfg(target_arch = "wasm32")]
fn page_timed_field(timed: &JsValue) -> Result<TimedField, String> {
    Ok(TimedField {
        time: time_of(&get(timed, "time")),
        field: page_field(&get(timed, "field"))?,
    })
}

/// A page's grid (`Grid`, as `readGrids` gives it), an error for what is not one
#[cfg(target_arch = "wasm32")]
fn page_grid(grid: &JsValue) -> Result<Grid, String> {
    Ok(Grid {
        name: get(grid, "name").as_string().unwrap_or_default(),
        standard_name: get(grid, "standardName").as_string(),
        units: get(grid, "units").as_string(),
        level: page_level(&get(grid, "level")),
        member: get(grid, "member").as_f64().map(|member| member as i32),
        time: milliseconds(&get(grid, "time")),
        width: count(grid, "width"),
        height: count(grid, "height"),
        bounds: numbers(&get(grid, "bounds"), "a grid's bounds")?,
        values: floats(&get(grid, "values"), "a grid's values")?,
    })
}

/// A field as the page reads it
#[cfg(target_arch = "wasm32")]
fn field_to_page(field: &FlowField) -> JsValue {
    object(&[
        ("width", (field.width as f64).into()),
        ("height", (field.height as f64).into()),
        ("u", Float32Array::from(field.u.as_slice()).into()),
        ("v", Float32Array::from(field.v.as_slice()).into()),
        (
            "bounds",
            field.bounds.iter().map(|&b| JsValue::from(b)).collect::<Array>().into(),
        ),
    ])
}

/// A field at a time as the page reads it
#[cfg(target_arch = "wasm32")]
fn timed_field_to_page(timed: &TimedField) -> JsValue {
    object(&[("time", timed.time.into()), ("field", field_to_page(&timed.field))])
}
