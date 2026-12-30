//! The map's quality for the SDK (`isard_graphic_engine::streaming::quality`): what a level draws, declared for
//! `bun run api`, which writes the SDK's (`generated/map/module.ts`); the level chosen and 'auto' are the map's
//! (`MapModel.setQuality`)

use isard_graphic_engine::streaming::quality::Quality;
use wasm_bindgen::prelude::*;

/// The level named `name` (`'high'`, `'medium'`, `'low'`); none for 'auto' or another name
#[must_use]
pub fn level(name: &str) -> Option<Quality> {
    match name {
        "high" => Some(Quality::High),
        "medium" => Some(Quality::Medium),
        "low" => Some(Quality::Low),
        _ => None,
    }
}

/// The name of `level`, as `Quality` is in the public API
#[must_use]
pub const fn name(level: Quality) -> &'static str {
    match level {
        Quality::High => "high",
        Quality::Medium => "medium",
        Quality::Low => "low",
    }
}

/// What the level `name` draws (`'high'` for another name), on a touch screen (`touch`: the workers and their decoded
/// tiles capped)
#[cfg_attr(isard_api, api(function, module = "map", internal, returns = "QualitySettings"))]
#[wasm_bindgen(js_name = qualitySettings)]
#[must_use]
pub fn quality_settings(name: &str, touch: bool) -> Vec<f64> {
    // A record crosses as the numbers of its fields: the facade makes the object
    let settings = level(name).unwrap_or(Quality::High).settings(touch);

    vec![
        settings.pixel_ratio,
        f64::from(u8::from(settings.shadows)),
        settings.error_scale,
        settings.reach,
        f64::from(settings.workers),
        settings.cached_megabytes,
    ]
}

/// What a level of the map's quality draws (`qualitySettings`)
#[cfg(isard_api)]
#[api(record, module = "map", internal)]
pub struct QualitySettings {
    /// The highest pixel ratio drawn
    pixel_ratio: f64,
    /// The sun casts its shadows (its light and the night stay without)
    shadows: bool,
    /// Multiplies the 3D Tiles' screen-space error
    error_scale: f64,
    /// How far toward the horizon the vector tiles go, in distances of the screen center
    reach: f64,
    /// The most workers cutting the vector tiles, and decoding the 3D Tiles
    workers: f64,
    /// The decoded vector tiles the workers keep, all of them together, in megabytes of their heaps
    cached_megabytes: f64,
}
