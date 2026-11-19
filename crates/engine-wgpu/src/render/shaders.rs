//! Every WGSL module the engine makes: each a `Shader`, its source assembled here (`Shader::source`), made by `module`
//! alone. A new module is a new variant, which the tests below validate (with naga, as WebGPU and the WebGL2
//! fallback take them), without a GPU.

use crate::render::layers::features::{self, lines, volumes};
use crate::render::layers::{extrusions, ground, network, raster, shader, vectors};
use crate::render::passes::{backdrop::sky, effects};
use crate::render::shared::{draped, overlay, table, view};
use isard_core::style::Layout;

/// A WGSL module of the engine
#[cfg_attr(
    all(not(target_arch = "wasm32"), not(test)),
    expect(
        dead_code,
        reason = "the layers loaded by the page's workers, in WebAssembly only (validated by the tests)"
    )
)]
pub enum Shader<'a> {
    /// The frame's stencil cleared (`render::stencil_clear`)
    StencilClear,
    /// The ground: a stack of raster layers over the relief (`raster::pass`)
    RasterCompose,
    /// A raster layer's mask cut into its pool (`raster::mask`)
    RasterMask,
    /// The globe under the tiles and its polar caps
    Globe,
    /// The space and the atmosphere behind the map (`backdrop::sky`)
    Space,
    Atmosphere,
    /// A page's effect over the frame: its WGSL (`fn effect`)
    Effect(&'a str),
    /// The feature layers: lines, circles, fills, volumes, extrusions
    Lines,
    Circles,
    Fills,
    Volumes,
    Extrusions,
    /// A vector tiles layer's sublayers, and its ground's points and fill pixels
    VectorFills,
    VectorLines,
    VectorCircles,
    VectorBlocks,
    VectorPixels,
    VectorGround,
    /// A network, and its halo as a heat map
    Network,
    Heat,
    Flow,
    Symbols,
    /// A page's ground layer: its inputs' declarations (`inputs::Inputs::wgsl`), the body's circumference (metres),
    /// its WGSL
    Ground {
        inputs: &'a str,
        circumference: f64,
        code: &'a str,
    },
    /// A page's shader layer: its vertex's struct, its inputs' declarations, its WGSL
    PageGeometry {
        vertex: &'a str,
        inputs: &'a str,
        code: &'a str,
    },
    /// The sun's shadows and the night (`engine::scene`)
    Scene,
    /// A pass over the screen of the analyses (`viewshed`, `sights`): the viewshed's comparison, tint and outline
    ViewshedCompare,
    ViewshedTint,
    Outline,
    /// The images in the scene: quads, projectors, a panorama
    Quads,
    Projectors,
    Panorama,
    /// The camera's depth copied a pixel in a step (`picking::surface`)
    DepthCopy,
    /// The layers loaded by the page's workers and the immersive sessions, built in WebAssembly only: 3D Tiles
    /// (`projected`: their splats projected by compute), their splats laid over, models, points and their Eye-Dome
    /// Lighting, custom layers and their picking, an eye laid into an immersive session's layer, mipmaps
    Tiles3d {
        projected: bool,
    },
    SplatsCompose,
    Models,
    Points,
    Edl,
    Custom,
    CustomPick,
    XrEye,
    Mips,
}

impl Shader<'_> {
    /// Its name, the module's label
    #[must_use]
    pub fn label(&self) -> &'static str {
        match self {
            Self::StencilClear => "stencil clear",
            Self::RasterCompose => "raster",
            Self::RasterMask => "raster mask",
            Self::Globe => "globe",
            Self::Space => "space",
            Self::Atmosphere => "atmosphere",
            Self::Effect(_) => "effect",
            Self::Lines => "lines",
            Self::Circles => "circles",
            Self::Fills => "fills",
            Self::Volumes => "volumes",
            Self::Extrusions => "extrusions",
            Self::VectorFills => "vector fills",
            Self::VectorLines => "vector lines",
            Self::VectorCircles => "vector circles",
            Self::VectorBlocks => "vector blocks",
            Self::VectorPixels => "vector fill pixels",
            Self::VectorGround => "vector ground points",
            Self::Network => "network",
            Self::Heat => "network heat",
            Self::Flow => "flow",
            Self::Symbols => "symbols",
            Self::Ground { .. } => "ground layer",
            Self::PageGeometry { .. } => "shader layer",
            Self::Scene => "scene",
            Self::ViewshedCompare => "viewshed compare",
            Self::ViewshedTint => "viewshed tint",
            Self::Outline => "outline",
            Self::Quads => "quads",
            Self::Projectors => "projectors",
            Self::Panorama => "panorama",
            Self::DepthCopy => "depth copy",
            Self::Tiles3d { .. } => "3d tiles",
            Self::SplatsCompose => "3d tiles splats laid over",
            Self::Models => "models",
            Self::Points => "points",
            Self::Edl => "points edl",
            Self::Custom => "custom layer",
            Self::CustomPick => "custom layer picking",
            Self::XrEye => "xr eye",
            Self::Mips => "mips",
        }
    }

    /// Its WGSL
    #[must_use]
    #[expect(clippy::too_many_lines, reason = "every module of the engine, one after the other")]
    pub fn source(&self) -> String {
        let (common, view) = (view::COMMON, view::WGSL);

        match self {
            Self::StencilClear => STENCIL_CLEAR.to_owned(),
            Self::RasterCompose => format!(
                "{view}\n{}\n{}",
                raster::VERTEX,
                include_str!("layers/raster/compose.wgsl")
            ),
            Self::RasterMask => RASTER_MASK.to_owned(),
            Self::Globe => concat!(
                include_str!("passes/backdrop/globe.wgsl"),
                include_str!("passes/backdrop/caps.wgsl")
            )
            .to_owned(),
            Self::Space => format!("{common}\n{}\n{}", sky::SCREEN, sky::SPACE),
            Self::Atmosphere => format!(
                "{common}\n{}\nconst FOV: f32 = {:?};\nconst HALF_FOV: f32 = {:?};\n{}",
                sky::SCREEN,
                isard_core::view::camera::FOV,
                isard_core::view::camera::FOV / 2.0,
                sky::ATMOSPHERE
            ),
            Self::Effect(code) => format!("{view}{}{code}", effects::EFFECT_PRELUDE),
            Self::Lines => format!(
                "{view}\n{}\n{}\n{}{}",
                overlay::wgsl(),
                features::wgsl(Layout::LINE),
                lines::DECLARATIONS,
                lines::WGSL
            ),
            Self::Circles => format!(
                "{view}\n{}\n{}\n{}",
                overlay::wgsl(),
                features::wgsl(Layout::CIRCLE),
                include_str!("layers/features/circles.wgsl")
            ),
            Self::Fills => format!(
                "{view}\n{}\n{}",
                features::wgsl(Layout::FILL),
                include_str!("layers/features/fills.wgsl")
            ),
            Self::Volumes => format!(
                "{view}\n{}\n{}\n{}{}",
                overlay::wgsl(),
                features::wgsl(Layout::CIRCLE),
                volumes::DECLARATIONS,
                volumes::WGSL
            ),
            Self::Extrusions => format!(
                "{common}\n{view}\n{}\n{}\n{}{}",
                overlay::wgsl(),
                features::wgsl(Layout::EXTRUSION),
                extrusions::LINKED,
                include_str!("layers/extrusions.wgsl")
            ),
            Self::VectorFills => vector(include_str!("layers/vectors/fills.wgsl")),
            Self::VectorLines => vector(&format!(
                "{}{}{}",
                vectors::LINE_DECLARATIONS,
                lines::WGSL,
                include_str!("layers/vectors/lines.wgsl")
            )),
            Self::VectorCircles => vector(include_str!("layers/features/circles.wgsl")),
            // The blocks colored by their own values
            Self::VectorBlocks => vector(&format!(
                "@group(3) @binding(1) var icon_atlas: texture_2d<f32>;\n\
                 fn block_value(f: u32, own: f32) -> f32 {{ return own; }}\n\
                 fn block_landmark(f: u32) -> f32 {{ return style_texel(f, 5u).z; }}\n\
                 fn block_pattern_texel(t: vec2<i32>) -> vec4<f32> {{ return textureLoad(icon_atlas, t, 0); }}\n{}",
                include_str!("layers/extrusions.wgsl")
            )),
            Self::VectorPixels => vector(include_str!("layers/vectors/pixels.wgsl")),
            Self::VectorGround => format!("{view}\n{}", include_str!("layers/vectors/ground.wgsl")),
            Self::Network => format!(
                "{view}\n{}\n{}\nconst HEAT_SCALE: f32 = {:?};\n{}",
                overlay::wgsl(),
                table::WGSL,
                network::HEAT_SCALE as f32,
                include_str!("layers/network/network.wgsl"),
            ),
            Self::Heat => format!("{common}\n{}", include_str!("layers/network/heat.wgsl")),
            Self::Flow => format!(
                "{view}\n{}\n{}\n{}",
                overlay::wgsl(),
                table::WGSL,
                include_str!("layers/flow.wgsl")
            ),
            Self::Symbols => format!(
                "{view}\n{}\n{}{}",
                overlay::wgsl(),
                table::WGSL,
                include_str!("layers/symbols.wgsl")
            ),
            Self::Ground {
                inputs,
                circumference,
                code,
            } => format!(
                "{view}\n{}\n{}{inputs}const ISARD_CIRCUMFERENCE: f32 = {circumference:.3};\n\n{code}\n{}",
                raster::VERTEX,
                ground::ISARD_STRUCT,
                ground::MAIN
            ),
            Self::PageGeometry { vertex, inputs, code } => {
                format!("{view}\n{vertex}{}{inputs}\n{code}\n", shader::ISARD)
            }
            Self::Scene => format!(
                "const MAP: f32 = {}.0;\n{common}\n{}",
                crate::engine::SHADOW_MAP,
                include_str!("../engine/scene.wgsl")
            ),
            Self::ViewshedCompare => screen(include_str!("../engine/analysis/viewshed/compare.wgsl")),
            Self::ViewshedTint => screen(include_str!("../engine/analysis/viewshed/tint.wgsl")),
            Self::Outline => screen(include_str!("../engine/analysis/viewshed/outline.wgsl")),
            Self::Quads => format!("{view}\n{}", include_str!("../engine/media/quads.wgsl")),
            Self::Projectors => screen(include_str!("../engine/media/projectors.wgsl")),
            Self::Panorama => format!(
                "const CAMERAS: i32 = {};\n{common}\n{}",
                isard_core::imagery::panorama::CAMERAS,
                include_str!("../engine/media/panorama.wgsl")
            ),
            Self::DepthCopy => DEPTH_COPY.to_owned(),
            Self::Tiles3d { projected } => format!(
                "{common}\n{view}\n{}\n{}\n{}\n{}",
                table::WGSL,
                include_str!("layers/tiles3d/tiles3d.wgsl"),
                draped::wgsl("drape_page", "drape_pool", "linear"),
                // Never in the WebGL2 fallback, without compute: its module leaves these out
                if *projected && !cfg!(feature = "webgl") {
                    concat!(
                        include_str!("layers/tiles3d/splats.wgsl"),
                        "\n",
                        include_str!("layers/tiles3d/sort.wgsl")
                    )
                } else {
                    ""
                }
            ),
            Self::SplatsCompose => format!("{common}\n{}", include_str!("layers/tiles3d/compose.wgsl")),
            Self::Models => format!("{view}\n{}\n{}", overlay::wgsl(), include_str!("layers/models.wgsl")),
            Self::Points => format!("{view}\n{}", include_str!("layers/points/points.wgsl")),
            Self::Edl => format!("{common}\n{}", include_str!("layers/points/edl.wgsl")),
            Self::Custom => format!("{common}\n{}", include_str!("layers/custom.wgsl")),
            Self::CustomPick => format!("{common}\n{view}{}", include_str!("layers/custom_pick.wgsl")),
            Self::XrEye => format!("{common}\n{}", include_str!("../engine/xr.wgsl")),
            Self::Mips => include_str!("shared/mips.wgsl").to_owned(),
        }
    }
}

/// A vector tiles layer's sublayer: the features' table of `Layout::VECTOR`, then `own`
fn vector(own: &str) -> String {
    format!(
        "{}\n{}\n{}\n{}\n{own}",
        view::COMMON,
        view::WGSL,
        overlay::wgsl(),
        features::wgsl(vectors::LAYOUT)
    )
}

/// A pass over the screen of the analyses and the projectors (after `viewshed/screen.wgsl`)
fn screen(own: &str) -> String {
    format!(
        "{}\n{}\n{own}",
        view::COMMON,
        include_str!("../engine/analysis/viewshed/screen.wgsl")
    )
}

/// The module of a shader
pub fn module(device: &wgpu::Device, shader: &Shader) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(shader.label()),
        source: wgpu::ShaderSource::Wgsl(shader.source().into()),
    })
}

/// Clears the stencil: a triangle over the target, its color left as it is
const STENCIL_CLEAR: &str = "@vertex fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
  return vec4<f32>(f32((i << 1u) & 2u) * 2.0 - 1.0, f32(i & 2u) * 2.0 - 1.0, 0.0, 1.0);
}
@fragment fn fragment() -> @location(0) vec4<f32> { return vec4<f32>(0.0); }";

/// A mask's rings drawn into the stencil, then the pool's slot cleared where it says
const RASTER_MASK: &str = "
@vertex fn ring(@location(0) p: vec2<f32>) -> @builtin(position) vec4<f32> {
  return vec4<f32>(p, 0.0, 1.0);
}
@vertex fn cover(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
  return vec4<f32>(f32((i << 1u) & 2u) * 2.0 - 1.0, f32(i & 2u) * 2.0 - 1.0, 0.0, 1.0);
}
@fragment fn transparent() -> @location(0) vec4<f32> { return vec4<f32>(0.0); }";

/// One pixel of the camera's depth in `STEP` (`step` device pixels), at its middle
const DEPTH_COPY: &str = r"
@group(0) @binding(0) var depth: texture_2d<f32>;
@group(0) @binding(1) var<uniform> step: vec4<u32>;

@vertex
fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
  let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
  return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fragment(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
  let size = vec2<i32>(textureDimensions(depth)) - 1;
  let at = vec2<i32>(position.xy) * i32(step.x) + i32(step.x / 2u);
  return textureLoad(depth, min(at, size), 0);
}
";

/// Every WGSL module of the engine parsed and validated by naga, the version wgpu uses, as WebGPU takes it; then each
/// entry point of the modules the WebGL2 fallback draws translated to GLSL ES 3.0, as wgpu's GL backend does. The
/// modules taking a page's WGSL (effects, ground and shader layers) with a page's code of the examples' kind.
#[cfg(test)]
mod tests {
    use super::Shader;
    use crate::render::shared::inputs::{UniformLayout, declarations};
    use naga::back::glsl;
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
            Shader::Panorama => 30,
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
        }
    }

    /// The downlevel flags wgpu's GL backend gives any device (`wgpu-hal`'s `gles::adapter`)
    const FALLBACK: wgpu::DownlevelFlags = wgpu::DownlevelFlags::NON_POWER_OF_TWO_MIPMAPPED_TEXTURES
        .union(wgpu::DownlevelFlags::COMPARISON_SAMPLERS)
        .union(wgpu::DownlevelFlags::SHADER_F16_IN_F32);

    /// The modules `number` knows
    const MODULES: usize = 41;

    /// Every module, those taking a page's WGSL with the page's code above, and whether the WebGL2 fallback draws it
    fn every(inputs: &str) -> Vec<(Shader<'_>, bool)> {
        vec![
            (Shader::StencilClear, true),
            (Shader::RasterCompose, true),
            (Shader::RasterMask, true),
            (Shader::Globe, true),
            (Shader::Space, true),
            (Shader::Atmosphere, true),
            (Shader::Effect(EFFECT), true),
            (Shader::Lines, true),
            (Shader::Circles, true),
            (Shader::Fills, true),
            (Shader::Volumes, true),
            (Shader::Extrusions, true),
            (Shader::VectorFills, true),
            (Shader::VectorLines, true),
            (Shader::VectorCircles, true),
            (Shader::VectorBlocks, true),
            (Shader::VectorPixels, true),
            (Shader::VectorGround, true),
            (Shader::Network, true),
            (Shader::Heat, true),
            (Shader::Flow, true),
            (Shader::Symbols, true),
            (
                Shader::Ground {
                    inputs,
                    circumference: 40_075_016.686,
                    code: GROUND,
                },
                true,
            ),
            (
                Shader::PageGeometry {
                    vertex: SHADER_VERTEX,
                    inputs,
                    code: SHADER_LAYER,
                },
                true,
            ),
            (Shader::Scene, true),
            (Shader::ViewshedCompare, true),
            (Shader::ViewshedTint, true),
            (Shader::Outline, true),
            (Shader::Quads, true),
            (Shader::Projectors, true),
            (Shader::Panorama, true),
            (Shader::DepthCopy, true),
            // The splats projected by compute: WebGPU only (`splats::PROJECTED`)
            (Shader::Tiles3d { projected: true }, false),
            (Shader::Tiles3d { projected: false }, true),
            (Shader::SplatsCompose, false),
            (Shader::Models, true),
            (Shader::Points, true),
            (Shader::Edl, true),
            // The custom layers and their picking: WebGPU only (the page's own WebGL laid over on the fallback)
            (Shader::Custom, false),
            (Shader::CustomPick, false),
            (Shader::XrEye, true),
            (Shader::Mips, true),
        ]
    }

    /// A module parsed and validated with the capabilities wgpu gives a device of `downlevel` (the engine asks for no
    /// shader feature)
    fn validated(
        shader: &Shader,
        downlevel: wgpu::DownlevelFlags,
    ) -> Result<(naga::Module, naga::valid::ModuleInfo), String> {
        let source = shader.source();
        let module = naga::front::wgsl::parse_str(&source).map_err(|e| e.emit_to_string(&source))?;
        let capabilities = wgpu_naga_bridge::features_to_naga_capabilities(wgpu::Features::empty(), downlevel);
        let info = Validator::new(ValidationFlags::all(), capabilities)
            .validate(&module)
            .map_err(|e| e.emit_to_string(&source))?;

        Ok((module, info))
    }

    /// Each vertex and fragment entry point of a module translated to GLSL ES 3.0 for WebGL2, as wgpu's GL backend does
    /// (its overrides given their values first)
    fn translated(module: &naga::Module, info: &naga::valid::ModuleInfo) -> Result<(), String> {
        let options = glsl::Options {
            version: glsl::Version::Embedded {
                version: 300,
                is_webgl: true,
            },
            ..glsl::Options::default()
        };

        module
            .entry_points
            .iter()
            .filter(|entry| matches!(entry.stage, naga::ShaderStage::Vertex | naga::ShaderStage::Fragment))
            .try_for_each(|entry| {
                let (module, info) = naga::back::pipeline_constants::process_overrides(
                    module,
                    info,
                    Some((entry.stage, &entry.name)),
                    &naga::back::PipelineConstants::default(),
                )
                .map_err(|e| format!("{}: {e}", entry.name))?;
                let pipeline = glsl::PipelineOptions {
                    shader_stage: entry.stage,
                    entry_point: entry.name.clone(),
                    multiview: None,
                };
                let mut out = String::new();

                glsl::Writer::new(
                    &mut out,
                    &module,
                    &info,
                    &options,
                    &pipeline,
                    naga::proc::BoundsCheckPolicies::default(),
                )
                .and_then(|mut writer| writer.write().map(drop))
                .map_err(|e| format!("{}: {e}", entry.name))
            })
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
        let numbers: std::collections::BTreeSet<usize> = every("").iter().map(|(shader, _)| number(shader)).collect();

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
            .filter_map(|(shader, fallback)| {
                // WebGPU has every downlevel flag, the fallback those of wgpu's GL backend
                let checked = validated(shader, wgpu::DownlevelFlags::all()).and_then(|_| {
                    if *fallback {
                        validated(shader, FALLBACK)
                            .and_then(|(module, info)| translated(&module, &info))
                            .map_err(|e| format!("WebGL2: {e}"))
                    } else {
                        Ok(())
                    }
                });

                checked.err().map(|e| format!("{}: {e}", shader.label()))
            })
            .collect();

        assert!(failures.is_empty(), "{}", failures.join("\n\n"));
    }
}
