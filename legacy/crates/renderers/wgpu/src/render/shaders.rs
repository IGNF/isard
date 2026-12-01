//! The WGSL modules on wgpu: each made by `module` alone, from the engine's sources (`isard_graphic_engine::shaders`),
//! where every one is validated as WebGPU takes it.

use isard_graphic_engine::shaders::Shader;

/// The module of a shader
pub fn module(device: &wgpu::Device, shader: &Shader) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(shader.label()),
        source: wgpu::ShaderSource::Wgsl(shader.source().into()),
    })
}

/// The modules of this crate all made by `module`: every WGSL module is a `Shader`, validated as WebGPU takes it and
/// translated to Metal (`crates/technique/graphic-engine/tests/shaders.rs`)
#[cfg(test)]
mod tests {
    /// The sources of the crate (`src/`) making a module of their own, past `shaders::module`
    fn modules_made_elsewhere(dir: &std::path::Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .expect("the crate's sources")
            .filter_map(Result::ok)
            .flat_map(|entry| {
                let path = entry.path();

                if path.is_dir() {
                    modules_made_elsewhere(&path)
                } else if path.extension().is_some_and(|e| e == "rs")
                    && !path.ends_with("render/shaders.rs")
                    && std::fs::read_to_string(&path).is_ok_and(|s| s.contains(concat!("create_shader", "_module")))
                {
                    vec![path.display().to_string()]
                } else {
                    Vec::new()
                }
            })
            .collect()
    }

    #[test]
    fn every_module_is_made_here() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");

        assert_eq!(
            modules_made_elsewhere(&src),
            Vec::<String>::new(),
            "a module made past `shaders::module`"
        );
    }
}
