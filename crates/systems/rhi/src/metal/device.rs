//! The system's Metal device, and the modules' MSL compiled on it into libraries.

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{
    MTLCommandQueue, MTLCompileOptions, MTLCreateSystemDefaultDevice, MTLDevice, MTLLanguageVersion, MTLLibrary,
};

// Without CoreGraphics linked, `MTLCreateSystemDefaultDevice` finds no device in a process with no window (a test, a
// command line): the framework registers the GPUs
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {}

/// A Metal device (a clone names the same device)
#[derive(Clone)]
pub struct Device {
    device: Retained<ProtocolObject<dyn MTLDevice>>,
}

impl Device {
    /// The system's default device, none on a machine without Metal
    #[must_use]
    pub fn new() -> Option<Self> {
        MTLCreateSystemDefaultDevice().map(|device| Self { device })
    }

    /// The device itself
    #[must_use]
    pub fn metal(&self) -> &Retained<ProtocolObject<dyn MTLDevice>> {
        &self.device
    }

    /// A queue of its: the frames' commands, and the copies before them (`memory::Memory::flush`)
    ///
    /// # Panics
    ///
    /// When Metal makes no queue (out of memory)
    #[must_use]
    pub fn queue(&self) -> Retained<ProtocolObject<dyn MTLCommandQueue>> {
        self.device.newCommandQueue().expect("a command queue")
    }

    /// Its name (the GPU's)
    #[must_use]
    pub fn name(&self) -> String {
        self.device.name().to_string()
    }

    /// A module's MSL compiled (`shaders::translate`)
    ///
    /// # Errors
    ///
    /// What the Metal compiler says of it
    pub fn library(&self, msl: &str) -> Result<Retained<ProtocolObject<dyn MTLLibrary>>, String> {
        let options = MTLCompileOptions::new();

        options.setLanguageVersion(MTLLanguageVersion::Version2_4);
        // As wgpu compiles them: the positions worked out alike in every pipeline drawing the same vertices
        options.setPreserveInvariance(true);
        // The math mode is Metal's default, which may regroup operations: a compiler taking `(offset - hi) - lo` for
        // `offset - (hi + lo)` would lose the low part of the positions (`plane_of` in `shared/overlay.wgsl`), which the
        // engine's `tests/shader_values.rs` reads on the system's GPU, through wgpu
        self.device
            .newLibraryWithSource_options_error(&NSString::from_str(msl), Some(&options))
            .map_err(|e| e.localizedDescription().to_string())
    }
}
