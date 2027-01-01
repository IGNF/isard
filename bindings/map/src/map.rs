//! The page's map (`isard_map::map::model::Model`): its layers in their drawing order, its clock and its sun, kept across the
//! page's engines. A layer keeps its place and its rank, the clock its time and the sun its setting while the engine
//! drawing them is made again (after a GPU loss, or from the placeholder the map starts on): nothing is replayed. The
//! page tells the engine the order after each change (`Engine.setLayerOrder`). The map's generated methods of time
//! (`generated/map.ts`) call this object; each change returns what it changed (`MapChange`), which the page then tells
//! (the `'time'` event, the layers following the time, the sun's light to the engine): a call back into the page from
//! here would find this object still borrowed.

use isard_graphic_engine::renderer::frame::LayerFrame;
use isard_graphic_engine::renderer::graph::Layering;
use isard_graphic_engine::streaming::quality::{Change, WatchedFrame};
use isard_map::camera::View;
use isard_map::ground::kept::KeptAltitudes;
use isard_map::map::layer::FrameScene;
use isard_map::map::layer::Layer;
use isard_map::map::layers::Rank;
use isard_map::map::model::Model;
use isard_map::map::update::FrameLoading;
use isard_map::time::clock::ClockOptions;
use isard_map::time::sun::{Sun, SunPosition};
use isard_system::web::values;
use js_sys::{Array, Date};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    /// The page's time (ms), the clock of its frames
    #[wasm_bindgen(js_namespace = performance)]
    fn now() -> f64;
}

/// A layer of the page's map: the page holds the layer itself, the map its place
struct Placed;

impl Layer for Placed {
    fn update(&mut self, _frame: &LayerFrame<'_, View, KeptAltitudes>, _loading: &FrameLoading<'_>) -> bool {
        false
    }

    fn lists<'a>(&'a self, _scene: &mut FrameScene<'a>, _layering: Layering) {}
}

/// What a change of the map changed: the bits of the number its methods of time and sun return
#[wasm_bindgen]
#[derive(Clone, Copy)]
pub enum MapChange {
    /// The time, or the clock's running
    Time = 1,
    /// The sun's light: the sun set, or following the clock's time
    Sun = 2,
}

const TIME: u8 = MapChange::Time as u8;
const SUN: u8 = MapChange::Sun as u8;

/// Where a layer stays as others are added after it (`MapModel.setRank`)
#[wasm_bindgen]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LayerRank {
    /// Under the layers kept on top: a layer added later goes over it
    Other = 0,
    /// Over the layers added after it, under the application's labels (a basemap's labels)
    KeptOnTop = 1,
    /// The application's labels, over all the others
    Labels = 2,
}

/// The page's map: its layers, each under the id it gets here (not the engine's, which changes with the engine), the
/// labels kept over the others; its clock; its sun. `free()` it with its map
#[wasm_bindgen]
pub struct MapModel(Model<Placed>);

#[wasm_bindgen]
impl MapModel {
    /// A map without layers nor sun, its clock stopped at `time` (a `Date`, ms since 1970, a date as text), now without
    /// one or for an invalid `Date`
    ///
    /// # Errors
    ///
    /// `time` is a text that is no date
    #[wasm_bindgen(constructor)]
    pub fn new(
        #[wasm_bindgen(unchecked_param_type = "Date | number | string | undefined")] time: &JsValue,
    ) -> Result<Self, JsError> {
        Ok(Self(Model::new(date(time, "time")?.unwrap_or_else(Date::now))))
    }

    // ── Layers

    /// Adds a layer under the layers kept on top and the labels; its id
    pub fn add(&mut self) -> u32 {
        self.0.layers.add(Placed)
    }

    /// Removes layer `id`
    pub fn remove(&mut self, id: u32) {
        self.0.layers.remove(id);
    }

    /// Where layer `id` stays as others are added after it
    #[wasm_bindgen(js_name = setRank)]
    pub fn set_rank(&mut self, id: u32, rank: LayerRank) {
        self.0.layers.set_rank(id, rank_of(rank));
    }

    /// Moves layer `id` under layer `before`, or on top of all without it (over the labels too)
    #[wasm_bindgen(js_name = moveLayer)]
    pub fn move_layer(&mut self, id: u32, before: Option<u32>) {
        self.0.layers.move_layer(id, before);
    }

    /// Moves layer `id` under all the others (a basemap, a hillshade)
    #[wasm_bindgen(js_name = moveToBottom)]
    pub fn move_to_bottom(&mut self, id: u32) {
        self.0.layers.move_to_bottom(id);
    }

    /// Whether layer `id` is drawn over all the others: a layer added there is where the engine put it, the order
    /// unchanged
    #[wasm_bindgen(js_name = isOnTop)]
    #[must_use]
    pub fn is_on_top(&self, id: u32) -> bool {
        self.0.layers.last().is_some_and(|(top, _)| *top == id)
    }

    /// The ids in drawing order, bottom first
    #[must_use]
    pub fn ids(&self) -> Vec<u32> {
        self.0.layers.ids().collect()
    }

    // ── Time

    /// Sets the time (a `Date`, ms since 1970, a date as text), held within the clock's range when it has one; an
    /// invalid `Date` or a number that is not finite ignored
    ///
    /// # Errors
    ///
    /// `time` is a text that is no date
    #[wasm_bindgen(js_name = setTime)]
    pub fn set_time(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Date | number | string")] time: &JsValue,
    ) -> Result<u8, JsError> {
        let Some(time) = date(time, "time")? else {
            return Ok(0);
        };

        self.0.clock.set(time);

        Ok(self.time_changed())
    }

    /// The time, as a `Date`
    #[must_use]
    pub fn time(&self) -> Date {
        Date::new(&self.0.clock.time().into())
    }

    /// The time in ms since 1970: what the layers following it read
    #[wasm_bindgen(js_name = timeMs)]
    #[must_use]
    pub fn time_ms(&self) -> f64 {
        self.0.clock.time()
    }

    /// The clock runs
    #[must_use]
    pub fn playing(&self) -> bool {
        self.0.clock.playing()
    }

    /// Runs the clock from its time (from its range's start when past it), the options given (`ClockOptions`) kept
    ///
    /// # Errors
    ///
    /// A text that is not a date in its range or its steps: the clock left as it was
    pub fn play(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "object | undefined")] options: &JsValue,
    ) -> Result<u8, JsError> {
        self.0.clock.configure(clock_options(options)?);

        Ok(if self.0.clock.play(now()) {
            self.time_changed()
        } else {
            0
        })
    }

    /// Stops the clock where it is
    pub fn pause(&mut self) -> u8 {
        if self.0.clock.pause() { self.time_changed() } else { 0 }
    }

    /// How the clock runs: `{ speed, range, loop, steps, hold }`, its range and steps as `Date`s
    #[wasm_bindgen(
        unchecked_return_type = "{ speed: number; range: [Date, Date] | undefined; loop: boolean; steps: Date[]; hold: number }"
    )]
    #[must_use]
    pub fn clock(&self) -> JsValue {
        let clock = &self.0.clock;
        let dates = |times: &[f64]| times.iter().map(|&t| Date::new(&t.into())).collect::<Array>();
        let range = clock.range().map_or(JsValue::UNDEFINED, |range| dates(&range).into());

        values::object(&[
            ("speed", clock.speed().into()),
            ("range", range),
            ("loop", clock.looping().into()),
            ("steps", dates(clock.steps()).into()),
            ("hold", clock.hold().into()),
        ])
    }

    /// Sets how the clock runs (`ClockOptions`) without starting or stopping it, its time held within its new range
    ///
    /// # Errors
    ///
    /// A text that is not a date in its range or its steps: the clock left as it was
    #[wasm_bindgen(js_name = setClock)]
    pub fn set_clock(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "object")] options: &JsValue,
    ) -> Result<u8, JsError> {
        self.0.clock.configure(clock_options(options)?);
        self.0.clock.set(self.0.clock.time());

        Ok(self.time_changed())
    }

    /// A frame the page draws at `now` (its ms) while the clock runs: the clock moved forward
    pub fn advance(&mut self, now: f64) -> u8 {
        if self.0.clock.advance(now) {
            self.time_changed()
        } else {
            0
        }
    }

    // ── Sun

    /// Sets the sun (`SunOptions`), undefined removes it
    ///
    /// # Errors
    ///
    /// Its `date` is a text that is no date
    #[wasm_bindgen(js_name = setSun)]
    pub fn set_sun(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "object | undefined")] options: &JsValue,
    ) -> Result<u8, JsError> {
        self.0.sun = sun(options)?;

        Ok(SUN)
    }

    /// The sun's light over `lon`, `lat` (degrees): its azimuth, altitude, shadows' opacity and night; without
    /// `shadows` (a low quality) none of its shadows. NaN, NaN, 0, 0 without a sun
    #[wasm_bindgen(js_name = sunLight)]
    #[must_use]
    pub fn sun_light(&self, lon: f64, lat: f64, shadows: bool) -> Vec<f64> {
        let Some(sun) = self.0.sun else {
            return vec![f64::NAN, f64::NAN, 0.0, 0.0];
        };
        let light = sun.light(self.0.clock.time(), Date::now(), lon, lat, shadows);

        vec![
            light.position.azimuth,
            light.position.altitude,
            light.shadows,
            light.night,
        ]
    }

    // ── Quality

    /// Chooses the map's quality, `'high'`, `'medium'`, `'low'` or `'auto'` (from high, less while the frames of the
    /// moves are slow): whether what is drawn changed
    #[wasm_bindgen(js_name = setQuality)]
    pub fn set_quality(&mut self, level: &str) -> bool {
        self.0.quality.set(crate::quality::level(level))
    }

    /// The level the map draws (`'high'`, `'medium'`, `'low'`)
    #[wasm_bindgen(unchecked_return_type = "'high' | 'medium' | 'low'")]
    #[must_use]
    pub fn quality(&self) -> String {
        crate::quality::name(self.0.quality.level()).to_owned()
    }

    /// The highest pixel ratio drawn now (`MapQuality::pixel_ratio`)
    #[wasm_bindgen(js_name = pixelRatio)]
    #[must_use]
    pub fn pixel_ratio(&self) -> f64 {
        self.0.quality.pixel_ratio()
    }

    /// A frame about to be drawn at `now` (ms), the map moving or not, `interval` the least between two frames (0 for
    /// none), `page_ms` the time the frame before took on the main thread, `device_ratio` the device's pixel ratio:
    /// what 'auto' changes from it on
    #[wasm_bindgen(js_name = qualityFrame, unchecked_return_type = "'pixels' | 'level' | undefined")]
    pub fn quality_frame(
        &mut self,
        now: f64,
        moving: bool,
        interval: f64,
        page_ms: f64,
        device_ratio: f64,
    ) -> Option<String> {
        let change = self.0.quality.frame(&WatchedFrame {
            now,
            moving,
            interval,
            page_ms,
            device_ratio,
        })?;

        Some(
            match change {
                Change::Pixels => "pixels",
                Change::Level => "level",
            }
            .to_owned(),
        )
    }

    /// The time (ms) the map stands still before it is drawn sharp again (`sharpen`); undefined when it is sharp
    #[wasm_bindgen(js_name = sharpenDelay)]
    #[must_use]
    pub fn sharpen_delay(&self) -> Option<f64> {
        self.0.quality.sharpen_delay()
    }

    /// The map stands still: drawn at the device's pixel ratio until it moves
    pub fn sharpen(&mut self) {
        self.0.quality.sharpen();
    }
}

impl MapModel {
    /// The time or the clock's running changed: the sun too when it follows the clock
    fn time_changed(&self) -> u8 {
        if self.0.sun_follows_clock() { TIME | SUN } else { TIME }
    }
}

/// The map's rank of a rank the page gives
fn rank_of(rank: LayerRank) -> Rank {
    match rank {
        LayerRank::Other => Rank::Other,
        LayerRank::KeptOnTop => Rank::KeptOnTop,
        LayerRank::Labels => Rank::Labels,
    }
}

/// The time `option` gives (`values::milliseconds`), None without one; an error naming the option for a text that is no
/// date
fn date(value: &JsValue, option: &str) -> Result<Option<f64>, JsError> {
    match (values::milliseconds(value), value.as_string()) {
        (None, Some(text)) => Err(JsError::new(&format!(
            "isard: {option}: \"{text}\" is not a date (a Date, milliseconds or \"2026-06-21T15:00:00Z\" expected)"
        ))),
        (time, _) => Ok(time),
    }
}

/// The times `option` gives in an array (`date`), None without one
fn times(value: &JsValue, option: &str) -> Result<Option<Vec<f64>>, JsError> {
    let Some(array) = value.dyn_ref::<Array>() else {
        return Ok(None);
    };

    array
        .iter()
        .filter_map(|time| date(&time, option).transpose())
        .collect::<Result<_, _>>()
        .map(Some)
}

/// The page's `ClockOptions`, each left as it is when not given
fn clock_options(options: &JsValue) -> Result<ClockOptions, JsError> {
    Ok(ClockOptions {
        speed: values::get(options, "speed").as_f64(),
        range: times(&values::get(options, "range"), "clock: range")?
            .and_then(|range| <[f64; 2]>::try_from(range).ok()),
        looping: values::get(options, "loop").as_bool(),
        steps: times(&values::get(options, "steps"), "clock: steps")?,
        hold: values::get(options, "hold").as_f64(),
    })
}

/// The page's `SunOptions`; none for undefined
fn sun(options: &JsValue) -> Result<Option<Sun>, JsError> {
    if !options.is_object() {
        return Ok(None);
    }

    let azimuth = values::get(options, "azimuth").as_f64();
    let altitude = values::get(options, "altitude").as_f64();

    Ok(Some(Sun {
        date: date(&values::get(options, "date"), "sun: date")?,
        clock: values::get(options, "clock").as_bool().unwrap_or(false),
        placed: azimuth
            .zip(altitude)
            .map(|(azimuth, altitude)| SunPosition { azimuth, altitude }),
        opacity: values::get(options, "opacity").as_f64(),
        night: values::get(options, "night").as_f64(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_rank_the_page_gives_is_the_maps_rank_of_the_same_name() {
        let ranks = [
            (LayerRank::Other, Rank::Other),
            (LayerRank::KeptOnTop, Rank::KeptOnTop),
            (LayerRank::Labels, Rank::Labels),
        ];

        for (given, rank) in ranks {
            assert_eq!(rank_of(given), rank);
        }
        // The page sends them as these numbers
        assert_eq!(ranks.map(|(given, _)| given as u8), [0, 1, 2]);
    }
}
