//! Every WGSL module a backend makes: each a `Shader`, its source assembled here (`Shader::source`) from the `.wgsl`
//! files beside this module and the snippets below. One source for every backend: wgpu takes the WGSL as it is, Metal
//! its translation by naga (`isard-rhi`). A new module is a new variant, which `tests/shaders.rs` validates (with naga,
//! as WebGPU takes them) and translates to Metal, without a GPU.
//!
//! Technique level: it knows no map (a page's WGSL and the values a module needs, a field of view, a body's
//! circumference, are given), and no backend; the tables' WGSL is the GPU memory's (`isard_rhi::memory::TABLE_WGSL`).

pub mod inputs;
pub mod reflected;

use isard_rhi::memory::TABLE_WGSL;

/// Texels per feature in the styles' table of a fill layer's module (`features.wgsl`'s `STYLE_TEXELS`): its color
pub const FILL_TEXELS: usize = 1;
/// The same of a line layer's: its color and width
pub const LINE_TEXELS: usize = 3;
/// The same of an extrusion layer's: its color, height and base height
pub const EXTRUSION_TEXELS: usize = 5;
/// The same of a circle or a volume layer's: its colors, radius and stroke width
pub const CIRCLE_TEXELS: usize = 6;

/// The side of the sun's shadow map (texels), which `scene.wgsl` samples. One map for the whole view, a single pass of
/// the scene; Cesium cuts it in four cascades, four passes, for finer shadows near the eye
/// (<https://github.com/CesiumGS/cesium/blob/1.135/packages/engine/Source/Scene/ShadowMap.js#L71>)
pub const SHADOW_MAP: u32 = 2048;

/// The scale of a network's heat map to the canvas, which `network.wgsl` reads it back at
pub const HEAT_SCALE: f64 = 0.25;

/// From Web Mercator's last latitude (85.05°) to the pole (radians): what a polar cap covers
pub const CAP: f32 = 0.086_374_1;

/// A WGSL module
#[derive(Debug, PartialEq)]
pub enum Shader<'a> {
    /// The frame's stencil cleared
    StencilClear,
    /// The ground: the page of each tile over the relief
    RasterCompose,
    /// A raster layer's mask cut into its pool
    RasterMask,
    /// A raster layer drawn into a composed page of the ground
    ComposePage,
    /// The globe under the tiles and its polar caps
    Globe,
    /// The space behind the globe
    Space,
    /// The sky and the fog over the plane
    Atmosphere {
        /// The camera's vertical field of view (radians)
        field_of_view: f64,
    },
    /// A page's effect over the frame: its WGSL (`fn effect`)
    Effect(&'a str),
    /// A line layer
    Lines,
    /// A circle layer
    Circles,
    /// A fill layer
    Fills,
    /// A volume layer
    Volumes,
    /// An extrusion layer
    Extrusions,
    /// A vector tiles layer's fills
    VectorFills,
    /// A vector tiles layer's lines
    VectorLines,
    /// A vector tiles layer's circles
    VectorCircles,
    /// A vector tiles layer's blocks
    VectorBlocks,
    /// A network
    Network,
    /// A network's halo as a heat map
    Heat,
    /// A flow layer
    Flow,
    /// The symbols: icons and labels
    Symbols,
    /// A page's ground layer
    Ground {
        /// Its inputs' declarations
        inputs: &'a str,
        /// The body's circumference (metres)
        circumference: f64,
        /// Its WGSL
        code: &'a str,
    },
    /// A page's shader layer
    PageGeometry {
        /// Its vertex's struct
        vertex: &'a str,
        /// Its inputs' declarations
        inputs: &'a str,
        /// Its WGSL
        code: &'a str,
    },
    /// The sun's shadows and the night
    Scene,
    /// A viewshed's comparison over the screen
    ViewshedCompare,
    /// A viewshed's tint, a filter over the frame (the hook `filter_color`)
    ViewshedTint,
    /// A viewshed's coverage volume, a filter over the frame (the hook `filter_color`)
    ViewshedVolume,
    /// The outline of a viewshed or of the sights over the screen
    Outline,
    /// Images in the scene
    Quads,
    /// Projected images
    Projectors,
    /// A panorama
    Panorama {
        /// Its cameras at most (`renderer::projections::panorama::CAMERAS`)
        cameras: usize,
    },
    /// The camera's depth copied a pixel in a step
    DepthCopy,
    /// A 3D Tiles layer
    Tiles3d {
        /// With its splats' sort and projection by compute (`splats.wgsl`, `sort.wgsl`); without, its meshes' and
        /// points' module
        projected: bool,
    },
    /// A 3D Tiles layer's splats laid over the frame
    SplatsCompose,
    /// A model layer
    Models,
    /// A point cloud
    Points,
    /// A point cloud's Eye-Dome Lighting
    Edl,
    /// A custom layer's image laid over the frame
    Custom,
    /// A custom layer's picking
    CustomPick,
    /// An eye laid into an immersive session's layer
    XrEye,
    /// A raster tile of another grid drawn into its pool's slot from the mosaic of its source images
    RasterReprojection,
    /// A material an application described, its module already whole (`custom::intern`)
    Interned(&'a str),
}

impl Shader<'_> {
    /// Its name, the module's label
    #[must_use]
    pub fn label(&self) -> &'static str {
        match self {
            Self::StencilClear => "stencil clear",
            Self::Interned(_) => "custom material",
            Self::RasterCompose => "raster",
            Self::RasterMask => "raster mask",
            Self::ComposePage => "compose page",
            Self::Globe => "globe",
            Self::Space => "space",
            Self::Atmosphere { .. } => "atmosphere",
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
            Self::Network => "network",
            Self::Heat => "network heat",
            Self::Flow => "flow",
            Self::Symbols => "symbols",
            Self::Ground { .. } => "ground layer",
            Self::PageGeometry { .. } => "shader layer",
            Self::Scene => "scene",
            Self::ViewshedCompare => "viewshed compare",
            Self::ViewshedTint => "viewshed tint",
            Self::ViewshedVolume => "viewshed volume",
            Self::Outline => "outline",
            Self::Quads => "quads",
            Self::Projectors => "projectors",
            Self::Panorama { .. } => "panorama",
            Self::DepthCopy => "depth copy",
            Self::RasterReprojection => "raster reprojection",
            Self::Tiles3d { .. } => "3d tiles",
            Self::SplatsCompose => "3d tiles splats laid over",
            Self::Models => "models",
            Self::Points => "points",
            Self::Edl => "points edl",
            Self::Custom => "custom layer",
            Self::CustomPick => "custom layer picking",
            Self::XrEye => "xr eye",
        }
    }

    /// Whether the code an application gives this module (an effect's, a ground or a shader layer's) can follow the
    /// engine's
    ///
    /// # Errors
    ///
    /// It declares a name the engine's part, or its own inputs, declares before it: that name, for the application to
    /// change it
    pub fn check_names(&self) -> Result<(), String> {
        let (before, code) = match self {
            Self::Effect(code) => (Shader::Effect("").source(), code),
            Self::Ground {
                inputs,
                circumference,
                code,
            } => {
                let without = Shader::Ground {
                    inputs,
                    circumference: *circumference,
                    code: "",
                };

                (without.source(), code)
            }
            Self::PageGeometry { vertex, inputs, code } => {
                let without = Shader::PageGeometry {
                    vertex,
                    inputs,
                    code: "",
                };

                (without.source(), code)
            }
            _ => return Ok(()),
        };
        let taken: std::collections::BTreeSet<&str> = inputs::declared_names(&before).collect();

        match inputs::declared_names(code).find(|name| taken.contains(name)) {
            Some(name) => Err(format!(
                "the WGSL declares `{name}`, a name the engine or one of the inputs declares before it: give it another"
            )),
            None => Ok(()),
        }
    }

    /// Its WGSL
    #[must_use]
    #[expect(clippy::too_many_lines, reason = "every module, one after the other")]
    pub fn source(&self) -> String {
        let (common, view) = (COMMON, VIEW);

        match self {
            Self::StencilClear => isard_rhi::pipeline::STENCIL_CLEAR.to_owned(),
            Self::RasterCompose => format!(
                "{view}\n{RASTER_VERTEX}\n{RASTER_SHOWN}\n{}",
                include_str!("shaders/layers/raster/compose.wgsl")
            ),
            Self::RasterMask => RASTER_MASK.to_owned(),
            Self::ComposePage => format!(
                "{RASTER_SHOWN}\n{}",
                include_str!("shaders/layers/raster/compose_page.wgsl")
            ),
            Self::Globe => format!(
                "const CAP: f32 = {CAP:?};\n{}{}",
                include_str!("shaders/passes/backdrop/globe.wgsl"),
                include_str!("shaders/passes/backdrop/caps.wgsl")
            ),
            Self::Space => format!(
                "{common}\n{SKY_SCREEN}\n{}",
                include_str!("shaders/passes/backdrop/space.wgsl")
            ),
            Self::Atmosphere { field_of_view } => format!(
                "{common}\n{SKY_SCREEN}\nconst FOV: f32 = {:?};\nconst HALF_FOV: f32 = {:?};\n{}",
                field_of_view,
                field_of_view / 2.0,
                include_str!("shaders/passes/backdrop/atmosphere.wgsl")
            ),
            Self::Effect(code) => format!("{view}{EFFECT_PRELUDE}{code}"),
            Self::Lines => format!(
                "{view}\n{}\n{}\n{LINE_DECLARATIONS}{LINES}",
                overlay(),
                features(LINE_TEXELS)
            ),
            Self::Circles => format!(
                "{view}\n{}\n{}\n{}",
                overlay(),
                features(CIRCLE_TEXELS),
                include_str!("shaders/layers/features/circles.wgsl")
            ),
            Self::Fills => format!(
                "{view}\n{}\n{}",
                features(FILL_TEXELS),
                include_str!("shaders/layers/features/fills.wgsl")
            ),
            Self::Volumes => format!(
                "{view}\n{}\n{}\n{VOLUME_DECLARATIONS}{}",
                overlay(),
                features(CIRCLE_TEXELS),
                include_str!("shaders/layers/features/volumes.wgsl")
            ),
            Self::Extrusions => format!(
                "{common}\n{view}\n{}\n{}\n{WINDOWS}\n{LINKED}{EXTRUSIONS}",
                overlay(),
                features(EXTRUSION_TEXELS)
            ),
            Self::VectorFills => vector(include_str!("shaders/layers/vectors/fills.wgsl")),
            Self::VectorLines => vector(&format!(
                "{VECTOR_LINE_DECLARATIONS}{LINES}{}",
                include_str!("shaders/layers/vectors/lines.wgsl")
            )),
            Self::VectorCircles => vector(include_str!("shaders/layers/features/circles.wgsl")),
            // The blocks colored by their own values
            Self::VectorBlocks => vector(&format!(
                "@group(3) @binding(1) var icon_atlas: texture_2d<f32>;\n\
                 fn block_value(f: u32, own: f32) -> f32 {{ return own; }}\n\
                 fn block_landmark(f: u32) -> f32 {{ return style_texel(f, 5u).z; }}\n\
                 fn block_pattern_texel(t: vec2<i32>) -> vec4<f32> {{ return textureLoad(icon_atlas, t, 0); }}\n\
                 {WINDOWS}\n{EXTRUSIONS}"
            )),
            Self::Network => format!(
                "{view}\n{}\n{TABLE_WGSL}\nconst HEAT_SCALE: f32 = {:?};\n{}",
                overlay(),
                HEAT_SCALE as f32,
                include_str!("shaders/layers/network/network.wgsl"),
            ),
            Self::Heat => format!("{common}\n{}", include_str!("shaders/layers/network/heat.wgsl")),
            Self::Flow => format!(
                "{view}\n{}\n{TABLE_WGSL}\n{}",
                overlay(),
                include_str!("shaders/layers/flow.wgsl")
            ),
            Self::Symbols => format!(
                "{view}\n{}\n{TABLE_WGSL}{}",
                overlay(),
                include_str!("shaders/layers/symbols.wgsl")
            ),
            Self::Ground {
                inputs,
                circumference,
                code,
            } => format!(
                "{view}\n{RASTER_VERTEX}\n{GROUND_ISARD}{inputs}const ISARD_CIRCUMFERENCE: f32 = {circumference:.3};\n\n\
                 {code}\n{GROUND_MAIN}"
            ),
            Self::Interned(source) => (*source).to_owned(),
            Self::PageGeometry { vertex, inputs, code } => {
                format!("{view}\n{vertex}{SHADER_ISARD}{inputs}\n{code}\n")
            }
            Self::Scene => format!(
                "const MAP: f32 = {SHADOW_MAP}.0;\n{common}\n{DEPTH}\n{SURFACE}\n{}",
                include_str!("shaders/scene.wgsl")
            ),
            Self::ViewshedCompare => screen(&format!(
                "{SURFACE}\n{SEEN}\n{}",
                include_str!("shaders/analysis/viewshed/compare.wgsl")
            )),
            Self::ViewshedTint => filter(&format!(
                "{}\n{}",
                include_str!("shaders/analysis/viewshed/accumulation.wgsl"),
                include_str!("shaders/analysis/viewshed/tint.wgsl")
            )),
            Self::ViewshedVolume => filter(&format!(
                "{}\n{}",
                include_str!("shaders/analysis/viewshed/accumulation.wgsl"),
                include_str!("shaders/analysis/viewshed/volume.wgsl")
            )),
            Self::Outline => screen(include_str!("shaders/analysis/viewshed/outline.wgsl")),
            Self::Quads => format!("{view}\n{}", include_str!("shaders/media/quads.wgsl")),
            Self::Projectors => screen(&format!(
                "{SURFACE}\n{SEEN}\n{}",
                include_str!("shaders/media/projectors.wgsl")
            )),
            Self::Panorama { cameras } => format!(
                "const CAMERAS: i32 = {cameras};\n{common}\n{DEPTH}\n{}",
                include_str!("shaders/media/panorama.wgsl")
            ),
            Self::DepthCopy => DEPTH_COPY.to_owned(),
            Self::RasterReprojection => RASTER_REPROJECTION.to_owned(),
            Self::Tiles3d { projected } => format!(
                "{common}\n{view}\n{TABLE_WGSL}\n{WINDOWS}\n{}\n{}\n{}",
                include_str!("shaders/layers/tiles3d/tiles3d.wgsl"),
                draped("drape_page", "drape_pool", "linear"),
                if *projected {
                    concat!(
                        include_str!("shaders/layers/tiles3d/splats.wgsl"),
                        "\n",
                        include_str!("shaders/layers/tiles3d/sort.wgsl")
                    )
                } else {
                    ""
                }
            ),
            Self::SplatsCompose => format!("{common}\n{}", include_str!("shaders/layers/tiles3d/compose.wgsl")),
            Self::Models => format!("{view}\n{}\n{}", overlay(), include_str!("shaders/layers/models.wgsl")),
            Self::Points => format!("{view}\n{}", include_str!("shaders/layers/points/points.wgsl")),
            Self::Edl => format!("{common}\n{DEPTH}\n{}", include_str!("shaders/layers/points/edl.wgsl")),
            Self::Custom => format!("{common}\n{DEPTH}\n{}", include_str!("shaders/layers/custom.wgsl")),
            Self::CustomPick => format!("{common}\n{view}{}", include_str!("shaders/layers/custom_pick.wgsl")),
            Self::XrEye => format!("{common}\n{}", include_str!("shaders/xr.wgsl")),
        }
    }
}

/// WGSL several modules share (`common.wgsl`: the triangle over the screen, a hash, a pixel put back in the local
/// frame), put before them. Not in `VIEW`: the page's WGSL is put after `VIEW` (`addEffect`, `addGround`), its names
/// its own
const COMMON: &str = include_str!("shaders/shared/common.wgsl");

/// WGSL of the view (`ViewUniforms`, as the caller fills it) and `project_up`, put before a module's own (the page's
/// WGSL too: its helpers prefixed `isard_`, out of the page's names)
const VIEW: &str = concat!(
    include_str!("shaders/shared/depth.wgsl"),
    "\n",
    include_str!("shaders/shared/view.wgsl")
);

/// A scene's depth in a color, for the modules without `VIEW`
const DEPTH: &str = include_str!("shaders/shared/depth.wgsl");

/// The scene's surface on a pixel, after `COMMON` and `DEPTH` (the shadows, the viewsheds, the projectors)
const SURFACE: &str = include_str!("shaders/shared/surface.wgsl");

/// Whether an eye sees a point, from the depths drawn from it (the viewsheds, the projectors)
const SEEN: &str = include_str!("shaders/shared/seen.wgsl");

/// The windows of the walls without a photo (the blocks, the 3D Tiles), after `COMMON`
const WINDOWS: &str = include_str!("shaders/shared/windows.wgsl");

/// How a raster layer's tile shows: its fade over its stand-in, its saturation
const RASTER_SHOWN: &str = include_str!("shaders/layers/raster/shown.wgsl");

/// The ground's vertex over the relief, which a page's ground layer draws with too
const RASTER_VERTEX: &str = include_str!("shaders/layers/raster/vertex.wgsl");

/// The triangle over the screen of the space and the atmosphere
const SKY_SCREEN: &str = include_str!("shaders/passes/backdrop/screen.wgsl");

/// What comes before a page's effect
const EFFECT_PRELUDE: &str = include_str!("shaders/passes/effects.wgsl");

/// The extrusions' shaders, after `block_value`, `block_landmark` and `block_pattern_texel` (`LINKED`, or the vector
/// tiles' own)
const EXTRUSIONS: &str = include_str!("shaders/layers/extrusions.wgsl");

/// The line shaders, after the declarations of `line` and `line_table` (`LINE_DECLARATIONS`): also the vector tiles'
/// lines
const LINES: &str = include_str!("shaders/layers/features/lines.wgsl");

/// A line layer's declarations: its uniforms (dashes, then the parts of a piece, the caps, 1 in a page of the ground,
/// whether the heights are above the sea) and the table of its lines (feature and length of each)
const LINE_DECLARATIONS: &str = "
struct Line {
  dash: vec4<f32>,
  params: vec4<f32>,
}

@group(3) @binding(0) var<uniform> line: Line;
@group(3) @binding(1) var line_table: texture_2d<f32>;
";

/// The declarations of the vector tiles' lines (`LINES` after them): a sublayer's uniforms (as a line layer's, then
/// the joins, the miter limit and the translation along the ground, the icon atlas's size), the line table of a tile,
/// the icon atlas
const VECTOR_LINE_DECLARATIONS: &str = "
struct Line {
  dash: vec4<f32>,
  params: vec4<f32>,
  joins: vec4<f32>,
  atlas: vec4<f32>,
}

@group(3) @binding(0) var<uniform> line: Line;
@group(3) @binding(1) var icon_atlas: texture_2d<f32>;
@group(2) @binding(6) var line_table: texture_2d<f32>;
";

/// The volumes' heights: per feature its floor and ceiling (metres), and what each is
/// counted from (0 the ground, 1 the sea, 2 the ellipsoid)
const VOLUME_DECLARATIONS: &str = "@group(3) @binding(1) var volume_heights: texture_2d<f32>;\n";

/// The value a block is colored by (`extrusions.wgsl`'s `block_value`): with a linked network (`blocks.params.y`), the
/// quickest way from its two nodes (their values, plus the costs from them: the batch's anchors), none past the highest
/// value shown; else its own
const LINKED: &str = "
@group(3) @binding(1) var network_values: texture_2d<f32>;
@group(3) @binding(2) var block_anchors: texture_2d<f32>;

fn node_value(i: f32) -> f32 {
  let t = textureLoad(network_values, table_texel(u32(i)), 0).r;
  return select(1e30, t, t >= 0.0 && t < 1e29);
}

fn block_landmark(f: u32) -> f32 {
  return 0.0;
}

fn block_pattern_texel(texel: vec2<i32>) -> vec4<f32> {
  return vec4<f32>(0.0);
}

fn block_value(f: u32, own: f32) -> f32 {
  if (blocks.params.y < 0.5) {
    return own;
  }
  let a = textureLoad(block_anchors, table_texel(f), 0);
  let v = min(node_value(a.x) + a.z, node_value(a.y) + a.w);
  return select(v, 1e30, v > blocks.params.z);
}
";

/// A page's ground layer: the engine's uniforms (`isard`), before the page's inputs and code
const GROUND_ISARD: &str = "struct Isard {
  anchor_offset: vec2<f32>,
  zoom: f32,
  pixel_ratio: f32,
  bounds: vec4<f32>,
  fog: vec4<f32>,
  range: vec4<f32>,
}
@group(2) @binding(0) var<uniform> isard: Isard;
";

/// What follows a page's ground layer's code: the fragment shader, its bounds and fog
const GROUND_MAIN: &str = r"
// Mercator offset of this pixel from the layer's anchor, on the copy of the world its bounds start on: drawn on the
// copy nearest the camera's center, a layer across the antimeridian vanished once the center crossed it
fn isard_offset(plane: vec2<f32>) -> vec2<f32> {
  var offset = isard.anchor_offset + plane / view.up.w;
  offset.x -= floor(offset.x - isard.bounds.x);
  return offset;
}

@fragment
fn isard_fragment(in: Out) -> @location(0) vec4<f32> {
  let offset = isard_offset(in.plane);
  var c = ground(offset);
  if (any(offset < isard.bounds.xy) || any(offset > isard.bounds.zw) || c.a <= 0.0) {
    discard;
  }
  if (isard.range.y > 0.0) {
    c = vec4<f32>(mix(c.rgb, isard.fog.rgb * c.a, smoothstep(isard.range.x, isard.range.y, in.distance)), c.a);
  }
  return c;
}
";

/// What comes before a page's shader layer's code, after the view's WGSL and `Vertex`
const SHADER_ISARD: &str = "struct Isard {
  local: mat4x4<f32>,
  size: vec2<f32>,
  time: f32,
  pixel_ratio: f32,
  zoom: f32,
}
@group(1) @binding(0) var<uniform> isard: Isard;

// Clip position in the view drawn of a point of the frame at the anchor (metres east, north, up)
fn isard_clip(p: vec3<f32>) -> vec4<f32> {
  return view.matrix * (isard.local * vec4<f32>(p, 1.0));
}

// The color drawn, or in the picking pass the color of the layer's feature `feature` (a hit's `index`)
fn isard_color(color: vec4<f32>, feature: u32) -> vec4<f32> {
  if (picking()) {
    return pick_color(feature);
  }

  return color;
}
";

/// A mask's rings drawn into the stencil, then the pool's slot cleared where it says
const RASTER_MASK: &str = "
@vertex fn ring(@location(0) p: vec2<f32>) -> @builtin(position) vec4<f32> {
  return vec4<f32>(p, 0.0, 1.0);
}
@vertex fn cover(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
  return vec4<f32>(f32((i << 1u) & 2u) * 2.0 - 1.0, f32(i & 2u) * 2.0 - 1.0, 0.0, 1.0);
}
@fragment fn transparent() -> @location(0) vec4<f32> { return vec4<f32>(0.0); }";

/// A raster tile of another grid drawn from the mosaic of its source images (`isard_layers::xyz::reprojection::Plan`):
/// each point of its mesh at its place in the slot (clip space) and in the mosaic (`at`, pixels). Each pixel blends the
/// four mosaic pixels around its place by their distance and their alpha (premultiplied), those outside the mosaic left
/// out: the mosaic's edge fades over half a pixel, and a transparent pixel lends no color to its neighbours
const RASTER_REPROJECTION: &str = r"
@group(0) @binding(1) var mosaic: texture_2d<f32>;

struct Placed {
  @builtin(position) position: vec4<f32>,
  @location(0) at: vec2<f32>,
}

@vertex
fn vertex(@location(0) corner: vec2<f32>, @location(1) at: vec2<f32>) -> Placed {
  return Placed(vec4<f32>(corner, 0.0, 1.0), at);
}

@fragment
fn fragment(@location(0) at: vec2<f32>) -> @location(0) vec4<f32> {
  let size = vec2<i32>(textureDimensions(mosaic));
  // Pixel centers at half pixels: the four around `at`, and how far along from the first
  let centered = at - 0.5;
  let first = vec2<i32>(floor(centered));
  let along = centered - floor(centered);
  var sum = vec4<f32>(0.0);

  for (var corner = 0; corner < 4; corner++) {
    let step = vec2<i32>(corner & 1, corner >> 1);
    let texel = first + step;

    if (any(texel < vec2<i32>(0)) || any(texel >= size)) {
      continue;
    }

    let color = textureLoad(mosaic, texel, 0);
    let weight = mix(1.0 - along, along, vec2<f32>(step));
    let alpha = weight.x * weight.y * color.a;

    sum += vec4<f32>(color.rgb * alpha, alpha);
  }

  if (sum.a <= 0.0) {
    return vec4<f32>(0.0);
  }

  return vec4<f32>(sum.rgb / sum.a, sum.a);
}
";

/// One pixel of the camera's depth in `STEP` (`step` device pixels), at its middle
const DEPTH_COPY: &str = r"
@group(0) @binding(0) var<uniform> step: vec4<u32>;
@group(0) @binding(1) var depth: texture_2d<f32>;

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

/// WGSL of the feature styles of `texels` texels per feature (after `VIEW`): `table_texel`, `feature_visible`,
/// `feature_color` (the second color only if the layout keeps it), `feature_size` (sizes 0 and 1, as given),
/// `ramp_color`, `style_texel`, `layer_opacity`, `zoom` and `pixel_ratio`
fn features(texels: usize) -> String {
    format!(
        "const STYLE_TEXELS: u32 = {texels}u;\n{TABLE_WGSL}{}",
        include_str!("shaders/layers/features/features.wgsl")
    )
}

/// WGSL of the overlays, after `VIEW`: `anchor`, `plane_of`, `plane_of_parts`, `behind_globe`, `altitude`, `HIDDEN`,
/// the raster draped (`raster_cells`, `raster_drape`)
fn overlay() -> String {
    format!(
        "{}\n{}",
        include_str!("shaders/shared/overlay.wgsl"),
        draped("raster_page", "raster_pool", "raster_sampler")
    )
}

/// WGSL of `draped_color`, reading the module's bindings `page` (the page table), `pool` (the raster's tiles) and
/// `sampler`
fn draped(page: &str, pool: &str, sampler: &str) -> String {
    include_str!("shaders/shared/draped.wgsl")
        .replace("DRAPED_PAGE", page)
        .replace("DRAPED_POOL", pool)
        .replace("DRAPED_SAMPLER", sampler)
}

/// A vector tiles layer's sublayer: the features' table of `crate::renderer::FEATURE_TEXELS`, then `own`
fn vector(own: &str) -> String {
    format!(
        "{COMMON}\n{VIEW}\n{}\n{}\n{own}",
        overlay(),
        features(crate::renderer::FEATURE_TEXELS)
    )
}

/// A filter over the frame: `hook` fills `filter_color` (its fixed signature in `shaders/shared/filter.wgsl`) and
/// declares what it reads; the module draws a triangle over the screen with the color the hook gives each pixel
fn filter(hook: &str) -> String {
    screen(&format!("{hook}\n{}", include_str!("shaders/shared/filter.wgsl")))
}

/// A pass over the screen of the analyses and the projectors (after `viewshed/screen.wgsl`)
fn screen(own: &str) -> String {
    format!(
        "{COMMON}\n{DEPTH}\n{}\n{own}",
        include_str!("shaders/analysis/viewshed/screen.wgsl")
    )
}
