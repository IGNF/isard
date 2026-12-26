//! `isard-native`: isard's map in a native window, drawn by the engine (`isard-bindings-engine`) on Metal, Vulkan or DirectX 12
//! through wgpu, without a browser or WebGPU. Its requests and decoding run in-process, through the engine's native
//! host ports (`isard_layers::xyz::native`); see the README for what it shows and what is not native yet.

#[cfg(not(target_arch = "wasm32"))]
mod app;

fn main() {
    // A desktop application: built for the browser (the workspace's wasm32 checks), it does nothing
    #[cfg(not(target_arch = "wasm32"))]
    app::main();
}
