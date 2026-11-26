//! The WGSL modules on wgpu: each made by `module` alone, from the core's sources (`isard_core::draw::shaders`). The
//! tests below validate every one (with naga, as WebGPU takes them), without a GPU.

pub use isard_core::draw::shaders::Shader;

/// The module of a shader
pub fn module(device: &wgpu::Device, shader: &Shader) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(shader.label()),
        source: wgpu::ShaderSource::Wgsl(shader.source().into()),
    })
}

/// Every WGSL module of the engine parsed and validated by naga, the version wgpu uses, as WebGPU takes it. The modules
/// taking a page's WGSL (effects, ground and shader layers) with a page's code of the examples' kind.
#[cfg(test)]
mod tests {
    use super::Shader;
    use crate::render::shared::inputs::{UniformLayout, declarations};
    use naga::valid::{ValidationFlags, Validator};

    /// A page's effect (`addEffect`): the scene darkened far from the camera
    const EFFECT: &str = "fn effect(p: vec2<f32>, uv: vec2<f32>) -> vec4<f32> {
  let c = color(uv);
  return vec4<f32>(c.rgb * select(1.0, fx.values[0].x, distance_at(vec2<i32>(p)) > 1000.0), c.a);
}";

    /// A page's ground layer (`addGround`): rings round a cursor, read in a texture
    const GROUND: &str = "fn ground(offset: vec2f) -> vec4f {
  let d = length((offset - u.cursor) * ISARD_CIRCUMFERENCE);
  let t = textureSample(rings, isard_linear, fract(offset * 1000.0));
  return vec4f(t.rgb, fract(d / 500.0));
}";

    /// A page's shader layer (`addShaderLayer`): columns of the `shader-layer` example
    const SHADER_LAYER: &str = "struct Out {
  @builtin(position) position: vec4f,
  @location(0) height: f32,
  @location(1) @interpolate(flat) column: u32,
}

@vertex
fn vertex(v: Vertex) -> Out {
  return Out(isard_clip(vec3f(v.corner.xy * u.radius, v.corner.z * v.height)), v.height, v.instance_index);
}

@fragment
fn fragment(in: Out) -> @location(0) vec4f {
  return isard_color(vec4f(vec3f(in.height / u.tallest), 1.0), in.column);
}";

    /// The vertex of that shader layer, as `ShaderLayer::vertex_struct` declares its attributes
    const SHADER_VERTEX: &str = "struct Vertex {
  @location(0) corner: vec3<f32>,
  @location(1) height: f32,
  @builtin(vertex_index) vertex_index: u32,
  @builtin(instance_index) instance_index: u32,
}
";

    /// The number of a module (`Shader`'s variants, in their order): a new variant fails this match until it is given
    /// here and in `every`
    fn number(shader: &Shader) -> usize {
        match shader {
            Shader::StencilClear => 0,
            Shader::RasterCompose => 1,
            Shader::RasterMask => 2,
            Shader::Globe => 3,
            Shader::Space => 4,
            Shader::Atmosphere => 5,
            Shader::Effect(_) => 6,
            Shader::Lines => 7,
            Shader::Circles => 8,
            Shader::Fills => 9,
            Shader::Volumes => 10,
            Shader::Extrusions => 11,
            Shader::VectorFills => 12,
            Shader::VectorLines => 13,
            Shader::VectorCircles => 14,
            Shader::VectorBlocks => 15,
            Shader::VectorPixels => 16,
            Shader::VectorGround => 17,
            Shader::Network => 18,
            Shader::Heat => 19,
            Shader::Flow => 20,
            Shader::Symbols => 21,
            Shader::Ground { .. } => 22,
            Shader::PageGeometry { .. } => 23,
            Shader::Scene => 24,
            Shader::ViewshedCompare => 25,
            Shader::ViewshedTint => 26,
            Shader::Outline => 27,
            Shader::Quads => 28,
            Shader::Projectors => 29,
            Shader::Panorama { .. } => 30,
            Shader::DepthCopy => 31,
            Shader::Tiles3d { .. } => 32,
            Shader::SplatsCompose => 33,
            Shader::Models => 34,
            Shader::Points => 35,
            Shader::Edl => 36,
            Shader::Custom => 37,
            Shader::CustomPick => 38,
            Shader::XrEye => 39,
            Shader::Mips => 40,
            Shader::Interned(_) => 41,
        }
    }

    /// The modules `number` knows
    const MODULES: usize = 42;

    /// The shader layer's module whole, as a custom material interns it (`isard_core::draw::custom`)
    fn interned(inputs: &str) -> &'static str {
        Box::leak(
            Shader::PageGeometry {
                vertex: SHADER_VERTEX,
                inputs,
                code: SHADER_LAYER,
            }
            .source()
            .into_boxed_str(),
        )
    }

    /// Every module, those taking a page's WGSL with the page's code above
    fn every(inputs: &str) -> Vec<Shader<'_>> {
        vec![
            Shader::StencilClear,
            Shader::RasterCompose,
            Shader::RasterMask,
            Shader::Globe,
            Shader::Space,
            Shader::Atmosphere,
            Shader::Effect(EFFECT),
            Shader::Lines,
            Shader::Circles,
            Shader::Fills,
            Shader::Volumes,
            Shader::Extrusions,
            Shader::VectorFills,
            Shader::VectorLines,
            Shader::VectorCircles,
            Shader::VectorBlocks,
            Shader::VectorPixels,
            Shader::VectorGround,
            Shader::Network,
            Shader::Heat,
            Shader::Flow,
            Shader::Symbols,
            Shader::Ground {
                inputs,
                circumference: 40_075_016.686,
                code: GROUND,
            },
            Shader::PageGeometry {
                vertex: SHADER_VERTEX,
                inputs,
                code: SHADER_LAYER,
            },
            Shader::Scene,
            Shader::ViewshedCompare,
            Shader::ViewshedTint,
            Shader::Outline,
            Shader::Quads,
            Shader::Projectors,
            Shader::Panorama {
                cameras: isard_core::imagery::panorama::CAMERAS,
            },
            Shader::DepthCopy,
            // The splats' sort and projection by compute, and the meshes' and points' module without them
            Shader::Tiles3d { projected: true },
            Shader::Tiles3d { projected: false },
            Shader::SplatsCompose,
            Shader::Models,
            Shader::Points,
            Shader::Edl,
            Shader::Custom,
            Shader::CustomPick,
            Shader::XrEye,
            Shader::Mips,
            // A custom material's module: the shader layer's, whole
            Shader::Interned(interned(inputs)),
        ]
    }

    /// A module parsed and validated with the capabilities wgpu gives a WebGPU device (every downlevel flag; the engine
    /// asks for no shader feature)
    fn validated(shader: &Shader) -> Result<(), String> {
        let source = shader.source();
        let module = naga::front::wgsl::parse_str(&source).map_err(|e| e.emit_to_string(&source))?;
        let capabilities =
            wgpu_naga_bridge::features_to_naga_capabilities(wgpu::Features::empty(), wgpu::DownlevelFlags::all());

        Validator::new(ValidationFlags::all(), capabilities)
            .validate(&module)
            .map(drop)
            .map_err(|e| e.emit_to_string(&source))
    }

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

    #[test]
    fn every_module_is_listed() {
        let numbers: std::collections::BTreeSet<usize> = every("").iter().map(number).collect();

        assert_eq!(numbers.len(), MODULES, "a module missing from `every`");
    }

    #[test]
    fn every_module_validates() {
        let layout = UniformLayout::new(&[
            ("cursor".to_owned(), "vec2f".to_owned()),
            ("radius".to_owned(), "f32".to_owned()),
            ("tallest".to_owned(), "f32".to_owned()),
        ])
        .expect("a uniform layout");
        let inputs = declarations(&layout, "@group(2) @binding(4) var rings: texture_2d<f32>;\n", 2);
        let failures: Vec<String> = every(&inputs)
            .iter()
            .filter_map(|shader| validated(shader).err().map(|e| format!("{}: {e}", shader.label())))
            .collect();

        assert!(failures.is_empty(), "{}", failures.join("\n\n"));
    }
}
