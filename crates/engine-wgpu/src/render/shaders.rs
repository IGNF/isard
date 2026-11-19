//! Every WGSL module the engine makes: each a `Shader`, its source assembled here (`Shader::source`), made by `module`
//! alone. A new module is a new variant, which the tests validate (`shaders/tests.rs`: naga, as WebGPU and the WebGL2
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

#[cfg(test)]
mod tests;
