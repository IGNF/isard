//! The flow layer on wgpu: its page API (`FlowLayer` of `fields/flow.api.ts`, generated from `isard_layers::fields::api`).
//! The layer itself is `isard_layers::fields::layer` (its fields at their times, its particles and trails in
//! `isard_graphic_engine`), drawn from its list by `render::draw`, stepped in each frame while it plays (`render`).

use crate::engine::Engine;
use crate::layer::{Frame, Layer};
#[cfg(target_arch = "wasm32")]
use isard_data::grids::Grid;
use isard_engine::layer::SceneLayer;
use isard_graphic_engine::renderer::draw::{DrawList, Resources};
#[cfg(target_arch = "wasm32")]
use isard_layers::fields::image::{self, ImageFields};
use isard_layers::fields::layer::FlowLayer;
use isard_layers::fields::street_wind::StreetWindLayer;
#[cfg(target_arch = "wasm32")]
use isard_layers::fields::layer::FlowStyle;
#[cfg(target_arch = "wasm32")]
use isard_layers::fields::wind::{self, FlowField, TimedField, WindComponents};
#[cfg(target_arch = "wasm32")]
use js_sys::{Array, Float32Array, Object, Reflect};
use wasm_bindgen::prelude::*;

impl Layer for FlowLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        SceneLayer::prepare(self, &frame.scene())
    }

    fn draws(&self) -> Option<(&DrawList, &dyn Resources)> {
        Some(SceneLayer::list(self))
    }

    fn scene_draws(&self) -> Option<(&DrawList, &dyn Resources)> {
        Some(SceneLayer::list(self))
    }

    fn scene_stages(&self) -> Vec<(&DrawList, &dyn Resources)> {
        SceneLayer::stages(self)
    }
}

impl Engine {
    /// The flow layers' step in this frame at `now` (ms, the host's clock), those that play, the street wind layers'
    /// squares following the view first; another frame asked while one plays or a square changed
    pub(crate) fn advance_flows(&mut self, now: f64) {
        let camera = &self.map.nav.camera;
        let mut again = false;

        for (_, slot) in self.map.layers.iter_mut() {
            let isard_engine::map::Slot::Layer(layer) = slot else {
                continue;
            };
            let layer: &mut dyn std::any::Any = layer.as_mut();
            let flow = if layer.is::<StreetWindLayer>() {
                let Some(street) = layer.downcast_mut::<StreetWindLayer>() else {
                    continue;
                };

                match street.follow(&mut self.street_wind_tasks, camera, now) {
                    Ok(changed) => again |= changed,
                    Err(error) => crate::host::warn(&format!("isard: {error}")),
                }
                &mut street.flow
            } else if let Some(flow) = layer.downcast_mut::<FlowLayer>() {
                flow
            } else {
                continue;
            };

            again |= flow.advance(&self.shared.memory, now, camera);
        }
        if again {
            (self.redraw)();
        }
    }

    /// The flow layers that follow the map's clock shown at its `time`
    pub(crate) fn flows_at_map_time(&mut self, time: f64) {
        for (_, slot) in self.map.layers.iter_mut() {
            let isard_engine::map::Slot::Layer(layer) = slot else {
                continue;
            };
            let layer: &mut dyn std::any::Any = layer.as_mut();

            if let Some(flow) = layer.downcast_mut::<FlowLayer>() {
                flow.set_map_time(time);
            }
        }
    }

    /// The flow layer `id`, or the street wind layer `id`'s (the native application's)
    pub fn flow_mut(&mut self, id: u32) -> Option<&mut FlowLayer> {
        let Some((_, isard_engine::map::Slot::Layer(layer))) = self.map.layers.iter_mut().find(|(i, _)| *i == id)
        else {
            return None;
        };
        let layer: &mut dyn std::any::Any = layer.as_mut();

        if layer.is::<StreetWindLayer>() {
            return layer.downcast_mut::<StreetWindLayer>().map(|street| &mut street.flow);
        }
        layer.downcast_mut::<FlowLayer>()
    }

    /// The flow layer `id`, redrawn after `change`
    fn change_flow(&mut self, id: u32, change: impl FnOnce(&mut FlowLayer)) {
        if let Some(layer) = self.flow_mut(id) {
            change(layer);
            (self.redraw)();
        }
    }
}

#[wasm_bindgen]
impl Engine {
    /// A flow layer of `particles` particles (default 16384, rounded up to a multiple of 4096) with trails of `trail`
    /// positions (default 24), still and without fields (`setFlowFields`)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the trails need a table past the GPU's largest texture
    #[wasm_bindgen(js_name = addFlow)]
    pub fn add_flow(&mut self, particles: Option<usize>, trail: Option<usize>) -> Result<u32, crate::host::Error> {
        let layer = FlowLayer::new(&self.shared.memory, particles.unwrap_or(16384), trail.unwrap_or(24))?;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// A flow layer's fields: `{ time, field }` objects (a model's hours), or one field alone (`{ width, height, u, v,
    /// bounds }`)
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = setFlowFields)]
    pub fn set_flow_fields(&mut self, id: u32, fields: &JsValue) {
        let fields = if Reflect::has(fields, &"width".into()).unwrap_or(false) {
            vec![TimedField {
                time: 0.0,
                field: page_field(fields),
            }]
        } else {
            Array::from(fields).iter().map(|f| page_timed_field(&f)).collect()
        };

        self.change_flow(id, |layer| layer.set_fields(fields));
    }

    /// The time a flow layer's fields are mixed at (ms since 1970), unless it follows the map's clock
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = setFlowTime)]
    pub fn set_flow_time(&mut self, id: u32, time: &JsValue) {
        let time = time_of(time);

        if time.is_finite() {
            self.change_flow(id, |layer| layer.set_time(time));
        }
    }

    /// Whether a flow layer's fields are mixed at the map's time (`setMapTime`) rather than its own
    #[wasm_bindgen(js_name = setFlowClock)]
    pub fn set_flow_clock(&mut self, id: u32, clock: bool) {
        let time = self.map.time;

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
    /// Throws (to JavaScript) when it is not such an object
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = setFlowStyle)]
    pub fn set_flow_style(&mut self, id: u32, style: &JsValue) -> Result<(), crate::host::Error> {
        let json = js_sys::JSON::stringify(style).map_or_else(|_| "{}".into(), String::from);
        let style = FlowStyle::from_json(&json)?;

        self.change_flow(id, |layer| layer.set_style(&style));

        Ok(())
    }

    /// Moves a flow layer's particles by `seconds` at once, in the current view (a still image after so many steps);
    /// whether they moved (none in view, or no field: the map is not drawn again)
    #[wasm_bindgen(js_name = stepFlow)]
    pub fn step_flow(&mut self, id: u32, seconds: f64) -> bool {
        let (camera, shared) = (self.map.nav.camera.clone(), self.shared.clone());
        let moved = self
            .flow_mut(id)
            .is_some_and(|layer| layer.step(&shared.memory, seconds, &camera));

        if moved {
            (self.redraw)();
        }

        moved
    }

    /// A flow layer's velocity as weights of two fields on one grid, `{ east, north }` (the flows of a wind of 1 m/s
    /// towards the east and the north), in place of its fields at times
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = setFlowBasis)]
    pub fn set_flow_basis(&mut self, id: u32, basis: &JsValue) {
        if !basis.is_object() {
            return;
        }

        let (east, north) = (page_field(&get(basis, "east")), page_field(&get(basis, "north")));

        self.change_flow(id, |layer| layer.set_basis(east, north));
    }

    /// A flow layer's velocity as `weights[0]` times its basis' first field plus `weights[1]` times its second (a wind
    /// of so many m/s towards the east and the north): nothing sent but two numbers
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = setFlowWeights)]
    pub fn set_flow_weights(&mut self, id: u32, weights: &JsValue) {
        let weights = Float64Vec::of(weights);

        self.change_flow(id, |layer| layer.set_weights(weights.at(0), weights.at(1)));
    }

    /// The fields of a flow layer from grids (`readGrids`): their east and north components paired by time and level,
    /// sorted by time (`WindComponents`)
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = windFields)]
    pub fn wind_fields(&self, grids: &JsValue, which: &JsValue) -> Array {
        let grids: Vec<Grid> = Array::from(grids).iter().map(|g| page_grid(&g)).collect();
        let level = get(which, "level");
        let which = WindComponents {
            u: get(which, "u").as_string(),
            v: get(which, "v").as_string(),
            level: level.is_object().then(|| {
                (
                    get(&level, "kind").as_string().unwrap_or_default(),
                    number(&level, "value"),
                )
            }),
        };

        wind::wind_fields(&grids, &which)
            .iter()
            .map(timed_field_to_page)
            .collect()
    }

    /// The wind at a place and a time (east and north, m/s) from fields (`windFields`); undefined outside them
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = windAt, unchecked_return_type = "[u: number, v: number] | undefined")]
    pub fn wind_at(&self, fields: &JsValue, time: &JsValue, lon_lat: &JsValue) -> JsValue {
        let ([lon, lat], time) = ([0, 1].map(|i| Float64Vec::of(lon_lat).at(i)), time_of(time));
        let mut fields: Vec<TimedField> = Array::from(fields).iter().map(|f| page_timed_field(&f)).collect();

        fields.sort_by(|a, b| a.time.total_cmp(&b.time));
        wind::wind_at(&fields, time, lon, lat)
            .map_or(JsValue::UNDEFINED, |[u, v]| Array::of2(&u.into(), &v.into()).into())
    }

    /// The fields of an image's RGBA pixels (`width` wide), as `fields` (`ImageFields`) says
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = flowFieldsFromPixels)]
    pub fn flow_fields_from_pixels(&self, rgba: &[u8], width: usize, fields: &JsValue) -> Array {
        let bounds = Float64Vec::of(&get(fields, "bounds"));
        let (u, v) = (Float64Vec::of(&get(fields, "u")), Float64Vec::of(&get(fields, "v")));
        let count = get(fields, "count").as_f64().map(|c| c as usize);
        let fields = ImageFields {
            bounds: [bounds.at(0), bounds.at(1), bounds.at(2), bounds.at(3)],
            u: [u.at(0), u.at(1)],
            v: [v.at(0), v.at(1)],
            count,
        };

        image::fields_from_pixels(rgba, width, &fields)
            .iter()
            .map(field_to_page)
            .collect()
    }
}

/// A property of a page's object (undefined if none)
#[cfg(target_arch = "wasm32")]
fn get(object: &JsValue, key: &str) -> JsValue {
    Reflect::get(object, &key.into()).unwrap_or(JsValue::UNDEFINED)
}

/// A number property of a page's object (a `Date` as its milliseconds), not a number if none
#[cfg(target_arch = "wasm32")]
fn number(object: &JsValue, key: &str) -> f64 {
    time_of(&get(object, key))
}

/// A number, or a `Date` as its milliseconds; not a number for anything else
#[cfg(target_arch = "wasm32")]
fn time_of(value: &JsValue) -> f64 {
    value
        .dyn_ref::<js_sys::Date>()
        .map_or_else(|| value.as_f64().unwrap_or(f64::NAN), js_sys::Date::get_time)
}

/// The numbers of a page's array
#[cfg(target_arch = "wasm32")]
struct Float64Vec(Vec<f64>);

#[cfg(target_arch = "wasm32")]
impl Float64Vec {
    fn of(value: &JsValue) -> Self {
        Self(
            Array::from(value)
                .iter()
                .map(|x| x.as_f64().unwrap_or(f64::NAN))
                .collect(),
        )
    }

    fn at(&self, i: usize) -> f64 {
        self.0.get(i).copied().unwrap_or(f64::NAN)
    }
}

/// The floats of a page's `Float32Array` or array of numbers
#[cfg(target_arch = "wasm32")]
fn floats(value: &JsValue) -> Vec<f32> {
    value
        .dyn_ref::<Float32Array>()
        .map_or_else(|| Float32Array::new(value).to_vec(), Float32Array::to_vec)
}

/// A page's field (`FlowField`)
#[cfg(target_arch = "wasm32")]
fn page_field(field: &JsValue) -> FlowField {
    let bounds = Float64Vec::of(&get(field, "bounds"));

    FlowField {
        width: number(field, "width") as usize,
        height: number(field, "height") as usize,
        u: floats(&get(field, "u")),
        v: floats(&get(field, "v")),
        bounds: [bounds.at(0), bounds.at(1), bounds.at(2), bounds.at(3)],
    }
}

/// A page's field at a time (`TimedField`)
#[cfg(target_arch = "wasm32")]
fn page_timed_field(timed: &JsValue) -> TimedField {
    TimedField {
        time: number(timed, "time"),
        field: page_field(&get(timed, "field")),
    }
}

/// A page's grid (`Grid`, as `readGrids` gives it)
#[cfg(target_arch = "wasm32")]
fn page_grid(grid: &JsValue) -> Grid {
    let bounds = Float64Vec::of(&get(grid, "bounds"));
    let level = get(grid, "level");
    let time = number(grid, "time");

    Grid {
        name: get(grid, "name").as_string().unwrap_or_default(),
        standard_name: get(grid, "standardName").as_string(),
        units: get(grid, "units").as_string(),
        level: level.is_object().then(|| {
            (
                get(&level, "kind").as_string().unwrap_or_default(),
                number(&level, "value"),
            )
        }),
        time: time.is_finite().then_some(time),
        width: number(grid, "width") as usize,
        height: number(grid, "height") as usize,
        bounds: [bounds.at(0), bounds.at(1), bounds.at(2), bounds.at(3)],
        values: floats(&get(grid, "values")),
    }
}

/// A field as the page reads it
#[cfg(target_arch = "wasm32")]
fn field_to_page(field: &FlowField) -> JsValue {
    let object = Object::new();
    let set = |key: &str, value: JsValue| {
        let _ = Reflect::set(&object, &key.into(), &value);
    };

    set("width", (field.width as f64).into());
    set("height", (field.height as f64).into());
    set("u", Float32Array::from(field.u.as_slice()).into());
    set("v", Float32Array::from(field.v.as_slice()).into());
    set(
        "bounds",
        field.bounds.iter().map(|&b| JsValue::from(b)).collect::<Array>().into(),
    );

    object.into()
}

/// A field at a time as the page reads it
#[cfg(target_arch = "wasm32")]
fn timed_field_to_page(timed: &TimedField) -> JsValue {
    let object = Object::new();

    let _ = Reflect::set(&object, &"time".into(), &timed.time.into());
    let _ = Reflect::set(&object, &"field".into(), &field_to_page(&timed.field));

    object.into()
}
