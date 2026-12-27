//! isard's engine on `wgpu`: in WebAssembly, through WebGPU. The CPU
//! crates shared (`isard-map`: the camera, the tiles). What it asks of its host (the clock, the requests,
//! the decoded images) goes through `isard_layers::xyz::host` and `isard_system::platform`: the browser's in WebAssembly, the native one
//! elsewhere (`host`).

// Natively the crate is only compiled for its tests and the lints: the page alone makes the engine
#![cfg_attr(
    not(target_arch = "wasm32"),
    expect(
        dead_code,
        reason = "what makes the engine is called from the page's exports, on wasm32 only: the lint of that target tells what is really unused"
    )
)]

mod analysis;
mod camera;
mod cartography;
mod city;
mod custom;
mod data;
pub(crate) mod engine;
mod geodesy;
pub mod host;
mod imagery;
#[cfg(target_arch = "wasm32")]
mod js;
mod layer;
mod lidar;
mod networks;
mod relief;
mod report;
mod settings;
mod weather;
#[cfg(target_arch = "wasm32")]
mod xr;

pub use engine::{Engine, PickAnswer};
