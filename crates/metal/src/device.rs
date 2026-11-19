//! The system's Metal device, and the modules' MSL compiled on it into libraries.

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{MTLCompileOptions, MTLCreateSystemDefaultDevice, MTLDevice, MTLLanguageVersion, MTLLibrary};

// Without CoreGraphics linked, `MTLCreateSystemDefaultDevice` finds no device in a process with no window (a test, a
// command line): the framework registers the GPUs
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {}

/// A Metal device
pub struct Device {
    device: Retained<ProtocolObject<dyn MTLDevice>>,
}

impl Device {
    /// The system's default device, none on a machine without Metal
    #[must_use]
    pub fn new() -> Option<Self> {
        MTLCreateSystemDefaultDevice().map(|device| Self { device })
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
        self.device
            .newLibraryWithSource_options_error(&NSString::from_str(msl), Some(&options))
            .map_err(|e| e.localizedDescription().to_string())
    }
}
