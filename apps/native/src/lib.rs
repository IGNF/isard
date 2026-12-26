//! `isard-native`: isard's map in a native window or drawn without one, on wgpu (Metal, Vulkan or DirectX 12) or on
//! Metal without it, no browser and no WebAssembly. Its requests and decoding run in-process, through the native host of
//! the layers (`isard_layers::xyz::native`); see the README for what it shows and what is not native yet.
//!
//! The application is a library so that the picture tests draw through its own map (`NativeMap`).

#[cfg(not(target_arch = "wasm32"))]
mod app;

#[cfg(not(target_arch = "wasm32"))]
pub use app::{
    backend::NativeBackend,
    main,
    native_map::{NativeMap, PickAnswer},
    network::{Shared, Wake},
    open::add_vectors,
    vectors::SharedStyle,
};
