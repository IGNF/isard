//! The `isard-native` command: the application is the library's

fn main() {
    // A desktop application: built for the browser (the workspace's wasm32 checks), it does nothing
    #[cfg(not(target_arch = "wasm32"))]
    isard_native::main();
}
