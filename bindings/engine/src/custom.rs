//! What the page draws itself: its own WebGPU drawing laid over the frame (`page_layers`: custom and canvas layers), its
//! geometry drawn with its own WGSL through the engine's pipelines (`shader`), its WGSL over the ground's tiles
//! (`ground`)

use isard_rhi::memory::ArrayFormat;

pub mod ground;
#[cfg(target_arch = "wasm32")]
pub mod page_layers;
pub mod shader;

/// The format of the texels the page gives for texture `name`, by the format's name
fn texel_format(name: &str, format: &str) -> Result<ArrayFormat, String> {
    ArrayFormat::named(format).ok_or_else(|| {
        let names: Vec<&str> = ArrayFormat::NAMED.iter().map(|(name, _)| *name).collect();

        format!("texture {name}: unknown format {format:?} ({})", names.join(", "))
    })
}
