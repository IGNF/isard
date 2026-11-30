//! A material by its interface, as every backend draws it (#538): its vertices' layout, and in each pass the steps it
//! is drawn in (the module's entry points, the depth test and write, the stencil, the colors written and how they
//! blend). Its groups are `draw::Bindings`, its WGSL `draw::shaders`. A backend makes its pipelines from this alone;
//! one bringing its own shaders keeps the same interface.

use crate::draw::gpu::TargetFormat;
use crate::draw::shaders::Shader;
use crate::draw::{Blocks, Material, Pass};
use crate::mesh::points::Point;
use crate::raster::{INSTANCE, STACK};
use isard_graphic_engine::scene::shapes::Vertex;

/// The format of a vertex attribute
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// One f32
    Float32,
    /// Two f32
    Float32x2,
    /// Three f32
    Float32x3,
    /// Four f32
    Float32x4,
    /// One u32
    Uint32,
    /// Four u16
    Uint16x4,
    /// Four u16 read as 0 to 1
    Unorm16x4,
    /// Two u32 (a 3D tile's quantized position)
    Uint32x2,
    /// Two u16 read as 0 to 1 (its quantized texture coordinates)
    Unorm16x2,
    /// Four u8 read as 0 to 1 (a point's color)
    Unorm8x4,
    /// Two u16 (a point's intensity and returns, a 3D tile's point's normal)
    Uint16x2,
    /// Two half floats (a projected splat's axes)
    Float16x2,
}

impl Format {
    /// Its bytes
    #[must_use]
    pub const fn bytes(self) -> u32 {
        match self {
            Self::Float32 | Self::Uint32 | Self::Unorm16x2 | Self::Unorm8x4 | Self::Uint16x2 | Self::Float16x2 => 4,
            Self::Float32x2 | Self::Uint16x4 | Self::Unorm16x4 | Self::Uint32x2 => 8,
            Self::Float32x3 => 12,
            Self::Float32x4 => 16,
        }
    }
}

/// A vertex attribute: its `@location`, its format, its offset in the vertex (bytes)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attribute {
    /// Its `@location(n)`
    pub location: u32,
    /// Its format
    pub format: Format,
    /// Its offset in the vertex (bytes)
    pub offset: u32,
}

/// What a step of a vertex buffer is
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rate {
    /// A vertex: the mesh's triangles, through its indices
    Vertex,
    /// An instance: each drawn as the same vertices (`draw::Span::vertices`, or a mesh's at the buffer before),
    /// told apart by their number alone
    Instance,
}

/// How the vertices make triangles
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Topology {
    /// Three at a time
    Triangles,
    /// A strip: each vertex past the second makes one with the two before it
    Strip,
    /// Segments, two vertices each (a custom material's)
    Lines,
    /// A line through the vertices in turn (a custom material's)
    LineStrip,
    /// A point a vertex (a custom material's)
    Points,
}

/// Which way a triangle's corners turn on screen when it faces the camera
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Winding {
    /// Counterclockwise (most meshes)
    Counterclockwise,
    /// Clockwise (the ground's grid)
    Clockwise,
}

/// A vertex buffer of a material: bound at its index among the material's
#[derive(Clone, Copy, Debug)]
pub struct VertexBuffer {
    /// Bytes from a step to the next
    pub stride: u32,
    /// Its attributes
    pub attributes: &'static [Attribute],
    /// What a step is
    pub rate: Rate,
}

/// The vertices of a material: its buffers, and how they make triangles
#[derive(Clone, Copy, Debug)]
pub struct Vertices {
    /// Its buffers, in turn: one, or a mesh then its instances (the ground's grid and tiles)
    pub buffers: &'static [VertexBuffer],
    /// How they make triangles
    pub topology: Topology,
    /// The winding of the faces turned to the camera
    pub front: Winding,
    /// The faces turned away left out (the ground's far side on the globe)
    pub cull: bool,
}

/// The depth test of a step
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compare {
    /// None: drawn over everything (a fill on flat ground, the colors of a shadow volume)
    Always,
    /// Nearer: a shadow volume's faces counted where they are behind the ground (`Stencil::Count`)
    Less,
    /// Nearer or as near: the faces hiding one another
    LessEqual,
    /// Exactly where the depth was drawn: a translucent material's colors after its depth, the lights on the faces
    Equal,
    /// Farther: a box's faces turned away behind the ground (a vector layer's pixels' colors over the relief)
    Greater,
}

/// A model's vertex buffers (`Material::Models`): its vertices and instances, and its vertices' features, or their skin
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModelVertices {
    /// Neither
    Plain,
    /// Their features
    Featured,
    /// Their skin, which holds their feature (a model with animations)
    Skinned,
}

/// The part of a model's draws a draw is (`Material::Models`): what the camera can show in the frame, the same lit at
/// night, all of them in the picking pass, what the camera or the sun can show in a scene's depth
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModelPart {
    /// In the frame
    Seen,
    /// Their glow at night
    Lit,
    /// Picked: every instance, its index the instance's
    All,
    /// In a scene's depth
    Shadow,
}

/// How a step's colors meet what is drawn
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blend {
    /// Written as they are (the picking pass's numbers, a depth packed in a color)
    Replace,
    /// Over what is drawn by their alpha, the target's alpha kept growing (`src·a + dst·(1 − a)`, alpha
    /// `src + dst·(1 − a)`)
    Alpha,
    /// Added (`src + dst`), the target's alpha kept: the lights at night
    Add,
    /// Added, alpha too (`src + dst`, both): a network's heat map, its weights summed
    Sum,
    /// Premultiplied by their alpha, over what is drawn (`src + dst·(1 − a)`, both): the ground's stack, composited
    /// by its shader
    Premultiplied,
    /// Multiplied into what is drawn, its alpha kept (`src·dst`, alpha `dst`): the shadows and the night
    Multiply,
    /// Its alpha written, the target's colors kept (color `dst`, alpha `src`): a raster mask clearing a tile's texels,
    /// their colors left for the filtering at the cut
    Transparent,
}

/// What a step does with the stencil
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stencil {
    /// Nothing
    None,
    /// A shadow volume's faces counted where they lie behind the ground, from a clear stencil (the backend clears it
    /// before the run): the back faces add one, the front ones take one away, both wrapping. What is under the ground
    /// inside the volume ends not zero
    Count,
    /// Drawn where the count is not zero, the count cleared on the way: each pixel colored once, the stencil left
    /// clear
    Counted,
    /// The finest level of a layer of tiles drawn at each pixel (the 3D Tiles): drawn where the draw's reference
    /// (`Draw::reference`: 255 for the selected tiles, a stand-in parent's depth + 1) is at least what the stencil
    /// holds, which it then holds; the stencil cleared before the layer, its values left after it
    Level,
    /// Over the finest level drawn (`Level`'s test), leaving the stencil as it is: a 3D tile's points
    Leveled,
    /// Each pixel drawn once in the run: drawn where the stencil is not the run's reference, which it then holds (the
    /// backend gives each run of such a step a reference of its own): a translucent line's joins and pieces blended
    /// once
    Once,
    /// The draw's reference (`Draw::reference`) written where it is drawn: a vector tile's box's faces in front of the
    /// ground marking its pixels
    Mark,
    /// Drawn where the stencil holds the draw's reference, left as it is: the pixels a tile's box marked
    Marked,
    /// A raster mask's polygon's rings inverting the stencil's low bit (`MASK_COUNT`: even-odd, its holes)
    MaskCount,
    /// Its box marking the high bit (`MASK_KEPT`, the draw's reference) where the low one is set, clearing it: the
    /// polygons joined in the high bit
    MaskJoin,
    /// Drawn where the high bit equals the draw's reference (`MASK_KEPT` outside the polygons, 0 inside), left as it
    /// is: the texels the mask leaves out
    MaskCleared,
}

/// A step a material is drawn in: its pipeline's interface
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    /// The module's vertex entry point
    pub vertex: &'static str,
    /// Its fragment entry point
    pub fragment: &'static str,
    /// The depth written
    pub depth_write: bool,
    /// The depth test
    pub compare: Compare,
    /// The stencil
    pub stencil: Stencil,
    /// The colors written (none: the depth alone)
    pub colors: bool,
    /// How they blend
    pub blend: Blend,
}

/// The blocks' vertex (`city::extrusion::Block`, its size checked where both are known: `isard-scene`): offset,
/// centroid, feature, level, shade, along, roof
const BLOCK_ATTRIBUTES: [Attribute; 7] = [
    Attribute {
        location: 0,
        format: Format::Float32x2,
        offset: 0,
    },
    Attribute {
        location: 1,
        format: Format::Float32x2,
        offset: 8,
    },
    Attribute {
        location: 2,
        format: Format::Uint32,
        offset: 16,
    },
    Attribute {
        location: 3,
        format: Format::Float32,
        offset: 20,
    },
    Attribute {
        location: 4,
        format: Format::Float32,
        offset: 24,
    },
    Attribute {
        location: 5,
        format: Format::Float32,
        offset: 28,
    },
    Attribute {
        location: 6,
        format: Format::Float32x2,
        offset: 32,
    },
];

/// A step of the blocks' (`vertex`, then `fragment`)
const fn block(fragment: &'static str, depth_write: bool, compare: Compare, colors: bool, blend: Blend) -> Step {
    Step {
        vertex: "vertex",
        fragment,
        depth_write,
        compare,
        stencil: Stencil::None,
        colors,
        blend,
    }
}

const SOLID: [Step; 1] = [block("fragment", true, Compare::LessEqual, true, Blend::Alpha)];
/// Their depth, colors not written, then their colors only where that depth is: each pixel its nearest face only
const TRANSLUCENT: [Step; 2] = [
    block("fragment", true, Compare::LessEqual, false, Blend::Alpha),
    block("fragment", false, Compare::Equal, true, Blend::Alpha),
];
const PICK: [Step; 1] = [block("fragment_pick", true, Compare::LessEqual, true, Blend::Replace)];
/// Their depth packed in a color, into a scene's depth (the sun's map, the camera's)
const DEPTH: [Step; 1] = [block(
    "fragment_clip_depth",
    true,
    Compare::LessEqual,
    true,
    Blend::Replace,
)];
/// The lit windows, added on the faces drawn
const LIGHTS: [Step; 1] = [block("fragment_lights", false, Compare::Equal, true, Blend::Add)];

/// A vector tile's fill vertex (`mesh::shapes::Vertex`): position, what it leaves, feature, level
const FILL_ATTRIBUTES: [Attribute; 4] = [
    Attribute {
        location: 0,
        format: Format::Float32x2,
        offset: 0,
    },
    Attribute {
        location: 1,
        format: Format::Float32x2,
        offset: 8,
    },
    Attribute {
        location: 2,
        format: Format::Uint32,
        offset: 16,
    },
    Attribute {
        location: 3,
        format: Format::Float32,
        offset: 20,
    },
];

/// A vector tile's line piece's bytes (`cartography::vector_tiles::TilePiece`, its size checked where both are known:
/// the vector layer's)
pub const PIECE_BYTES: u32 = 36;

/// A vector tile's line piece: its ends, its widths, its feature, its bends
const PIECE_ATTRIBUTES: [Attribute; 4] = [
    Attribute {
        location: 0,
        format: Format::Float32x4,
        offset: 0,
    },
    Attribute {
        location: 1,
        format: Format::Float32x2,
        offset: 16,
    },
    Attribute {
        location: 2,
        format: Format::Uint32,
        offset: 24,
    },
    Attribute {
        location: 3,
        format: Format::Float32x2,
        offset: 28,
    },
];

/// A vector tile's circle (`mesh::points::Point`): its offset, what the offset leaves, its feature
const POINT_ATTRIBUTES: [Attribute; 3] = [
    Attribute {
        location: 0,
        format: Format::Float32x2,
        offset: 0,
    },
    Attribute {
        location: 2,
        format: Format::Float32x2,
        offset: 8,
    },
    Attribute {
        location: 1,
        format: Format::Uint32,
        offset: 16,
    },
];

/// A step over the frame's colors, its depth not written (`fragment` after `vertex`)
const fn over(
    (vertex, fragment): (&'static str, &'static str),
    compare: Compare,
    stencil: Stencil,
    blend: Blend,
) -> Step {
    Step {
        vertex,
        fragment,
        depth_write: false,
        compare,
        stencil,
        colors: true,
        blend,
    }
}

/// On flat ground: the triangles as they are, over everything drawn
const FLAT_FILLS: [Step; 1] = [over(
    ("vertex", "fragment"),
    Compare::Always,
    Stencil::None,
    Blend::Alpha,
)];
/// Over the relief, a shadow volume: its prisms' faces counted behind the ground, then the ground colored where the
/// count says, once per pixel
const VOLUME_FILLS: [Step; 2] = [
    Step {
        colors: false,
        ..over(("vertex", "fragment"), Compare::Less, Stencil::Count, Blend::Alpha)
    },
    over(("vertex", "fragment"), Compare::Always, Stencil::Counted, Blend::Alpha),
];
/// A fill layer's shadow volume, each pixel's feature read where it lies over the relief (`fragment_varied`: the
/// features of colors of their own, the last polygon drawn on top)
const VOLUME_FILLS_VARIED: [Step; 2] = [
    VOLUME_FILLS[0],
    over(
        ("vertex", "fragment_varied"),
        Compare::Always,
        Stencil::Counted,
        Blend::Alpha,
    ),
];
/// A fill layer's features' ids, the effects read (the picking's pass): flat, and over the relief the shadow volume's
/// count then each pixel's feature
const FILL_IDS: [Step; 1] = [over(
    ("vertex", "fragment_ids"),
    Compare::Always,
    Stencil::None,
    Blend::Replace,
)];
const VOLUME_FILL_IDS: [Step; 2] = [
    Step {
        colors: false,
        ..over(
            ("vertex", "fragment_ids"),
            Compare::Less,
            Stencil::Count,
            Blend::Replace,
        )
    },
    over(
        ("vertex", "fragment_ids_varied"),
        Compare::Always,
        Stencil::Counted,
        Blend::Replace,
    ),
];
/// A volume layer's prisms, translucent, hidden by what stands before them and hiding nothing; picked the same
const VOLUMES: [Step; 1] = [over(
    ("vertex", "fragment"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Alpha,
)];
const PICK_VOLUMES: [Step; 1] = [over(
    ("vertex", "fragment_pick"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Replace,
)];
/// A network's pieces: its lines, hidden by the hills, picked the same; its halo drawn directly, wide, before them
const NETWORK: [Step; 1] = [over(
    ("vertex", "fragment"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Alpha,
)];
const PICK_NETWORK: [Step; 1] = [over(
    ("vertex", "fragment_pick"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Replace,
)];
const NETWORK_HALO: [Step; 1] = [over(
    ("vertex", "fragment_halo"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Alpha,
)];
/// A symbol layer's quad (`cartography::symbols::Quad`): its label, its rect, its atlas rect, its scale, its angle
const QUAD_ATTRIBUTES: [Attribute; 5] = [
    Attribute {
        location: 0,
        format: Format::Uint32,
        offset: 0,
    },
    Attribute {
        location: 1,
        format: Format::Float32x4,
        offset: 4,
    },
    Attribute {
        location: 2,
        format: Format::Float32x4,
        offset: 20,
    },
    Attribute {
        location: 3,
        format: Format::Float32,
        offset: 36,
    },
    Attribute {
        location: 4,
        format: Format::Float32,
        offset: 40,
    },
];

/// A symbol layer's quads, an instance each
const QUAD_BUFFER: [VertexBuffer; 1] = [VertexBuffer {
    stride: 44,
    attributes: &QUAD_ATTRIBUTES,
    rate: Rate::Instance,
}];

/// A symbol layer's glyphs and icons, facing the screen: over everything, or tested against the depth (the hills,
/// the buildings in front)
const SYMBOLS: [Step; 1] = [over(
    ("vertex", "fragment"),
    Compare::Always,
    Stencil::None,
    Blend::Alpha,
)];
const TESTED_SYMBOLS: [Step; 1] = [over(
    ("vertex", "fragment"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Alpha,
)];
/// A model's vertex (`tiles3d::vertices`: x, y, z, u, v)
const MODEL_VERTEX: [Attribute; 2] = [
    Attribute {
        location: 0,
        format: Format::Float32x3,
        offset: 0,
    },
    Attribute {
        location: 1,
        format: Format::Float32x2,
        offset: 12,
    },
];

/// A model's instance (`isard_core::city::models::INSTANCE_FLOATS`): its offset and altitude, the columns of its model
/// matrix, its offset's low part, its latitude's and longitude's cosine and sine
const MODEL_INSTANCE: [Attribute; 7] = [
    Attribute {
        location: 3,
        format: Format::Float32x3,
        offset: 0,
    },
    Attribute {
        location: 4,
        format: Format::Float32x3,
        offset: 12,
    },
    Attribute {
        location: 5,
        format: Format::Float32x3,
        offset: 24,
    },
    Attribute {
        location: 6,
        format: Format::Float32x3,
        offset: 36,
    },
    Attribute {
        location: 7,
        format: Format::Float32x3,
        offset: 48,
    },
    Attribute {
        location: 8,
        format: Format::Float32x2,
        offset: 60,
    },
    Attribute {
        location: 9,
        format: Format::Float32x4,
        offset: 68,
    },
];

/// A model's vertices, then its instances; and its vertices' features, or their skin (`tiles3d::vertices::skin`: their
/// palette entries, weights, feature)
const MODEL_PLAIN: [VertexBuffer; 2] = [
    VertexBuffer {
        stride: 20,
        attributes: &MODEL_VERTEX,
        rate: Rate::Vertex,
    },
    VertexBuffer {
        stride: 84,
        attributes: &MODEL_INSTANCE,
        rate: Rate::Instance,
    },
];
const MODEL_FEATURED: [VertexBuffer; 3] = [
    MODEL_PLAIN[0],
    MODEL_PLAIN[1],
    VertexBuffer {
        stride: 4,
        attributes: &[Attribute {
            location: 2,
            format: Format::Float32,
            offset: 0,
        }],
        rate: Rate::Vertex,
    },
];
const MODEL_SKINNED: [VertexBuffer; 3] = [
    MODEL_PLAIN[0],
    MODEL_PLAIN[1],
    VertexBuffer {
        stride: 20,
        attributes: &[
            Attribute {
                location: 10,
                format: Format::Uint16x4,
                offset: 0,
            },
            Attribute {
                location: 11,
                format: Format::Unorm16x4,
                offset: 8,
            },
            Attribute {
                location: 2,
                format: Format::Float32,
                offset: 16,
            },
        ],
        rate: Rate::Vertex,
    },
];

/// A model's steps from its vertex entry point: opaque (its depth written), glass (tested only: it hides nothing
/// behind it nor fights between its two faces), its glow at night (added on the faces drawn), the picking pass's, its
/// depth in a scene's depth
struct ModelSteps {
    opaque: [Step; 1],
    glass: [Step; 1],
    lights: [Step; 1],
    pick: [Step; 1],
    depth: [Step; 1],
}

impl ModelSteps {
    const fn of(vertex: &'static str) -> Self {
        Self {
            opaque: [model_step((vertex, "fragment"), true, Compare::LessEqual, Blend::Alpha)],
            glass: [model_step(
                (vertex, "fragment"),
                false,
                Compare::LessEqual,
                Blend::Alpha,
            )],
            lights: [model_step(
                (vertex, "fragment_lights"),
                false,
                Compare::Equal,
                Blend::Add,
            )],
            pick: [model_step(
                (vertex, "fragment_pick"),
                true,
                Compare::LessEqual,
                Blend::Replace,
            )],
            depth: [model_step(
                (vertex, "fragment_clip_depth"),
                true,
                Compare::LessEqual,
                Blend::Replace,
            )],
        }
    }
}

/// A model's step: `vertex` then `fragment`, its depth written or not, tested by `compare`, its colors blended so
const fn model_step(
    (vertex, fragment): (&'static str, &'static str),
    depth_write: bool,
    compare: Compare,
    blend: Blend,
) -> Step {
    Step {
        vertex,
        fragment,
        depth_write,
        compare,
        stencil: Stencil::None,
        colors: true,
        blend,
    }
}

const PLAIN_MODEL: ModelSteps = ModelSteps::of("vertex_plain");
const FEATURED_MODEL: ModelSteps = ModelSteps::of("vertex");
const SKINNED_MODEL: ModelSteps = ModelSteps::of("vertex_skinned");

/// A 3D tile's quantized vertex (`tiles3d::vertices::QUANTIZED_STRIDE`): its position in the tile's box, its texture
/// coordinates in their range
const TILE_VERTEX: [Attribute; 2] = [
    Attribute {
        location: 0,
        format: Format::Uint32x2,
        offset: 0,
    },
    Attribute {
        location: 1,
        format: Format::Unorm16x2,
        offset: 8,
    },
];

/// A 3D tile's vertices, and their features
const TILE_PLAIN: [VertexBuffer; 1] = [VertexBuffer {
    stride: 12,
    attributes: &TILE_VERTEX,
    rate: Rate::Vertex,
}];
const TILE_FEATURED: [VertexBuffer; 2] = [
    TILE_PLAIN[0],
    VertexBuffer {
        stride: 4,
        attributes: &[Attribute {
            location: 2,
            format: Format::Float32,
            offset: 0,
        }],
        rate: Rate::Vertex,
    },
];

/// A point of a point cloud or of a 3D tile (`lidar::points::STRIDE`): its position, its color and class, its intensity
/// and returns (a 3D tile's: its normal, and whether it has one), an instance each
const POINTS: [VertexBuffer; 1] = [VertexBuffer {
    stride: 20,
    attributes: &[
        Attribute {
            location: 0,
            format: Format::Float32x3,
            offset: 0,
        },
        Attribute {
            location: 1,
            format: Format::Unorm8x4,
            offset: 12,
        },
        Attribute {
            location: 2,
            format: Format::Uint16x2,
            offset: 16,
        },
    ],
    rate: Rate::Instance,
}];

/// A 3D tile's splats projected for the frame (`splats.wgsl`'s `project`: 32 bytes a splat, back to front): its
/// center (clip), its axes (device pixels, two half floats each), its color and opacity, its extent; an instance each
const SPLATS: [VertexBuffer; 1] = [VertexBuffer {
    stride: 32,
    attributes: &[
        Attribute {
            location: 0,
            format: Format::Float32x4,
            offset: 0,
        },
        Attribute {
            location: 1,
            format: Format::Float16x2,
            offset: 16,
        },
        Attribute {
            location: 2,
            format: Format::Float16x2,
            offset: 20,
        },
        Attribute {
            location: 3,
            format: Format::Unorm8x4,
            offset: 24,
        },
        Attribute {
            location: 4,
            format: Format::Float32,
            offset: 28,
        },
    ],
    rate: Rate::Instance,
}];

/// A 3D tile's splats over the finest level drawn (`Stencil::Leveled`): blended back to front (premultiplied), the
/// depth tested, not written
const SPLAT_STEPS: [Step; 1] = [Step {
    vertex: "vertex_projected",
    fragment: "fragment_splat",
    depth_write: false,
    compare: Compare::LessEqual,
    stencil: Stencil::Leveled,
    colors: true,
    blend: Blend::Premultiplied,
}];

/// A fill layer's feature under each pixel (`Material::FillFeatures`): over the screen, each pixel's number written
const FILL_FEATURES: [Step; 1] = [Step {
    vertex: "vertex_screen",
    fragment: "fragment_pixel_feature",
    depth_write: false,
    compare: Compare::Always,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Replace,
}];

/// A network's lines added into its heat map (`Material::NetworkHeat`), thin, as weights
const NETWORK_HEAT: [Step; 1] = [Step {
    vertex: "vertex",
    fragment: "fragment_heat",
    depth_write: false,
    compare: Compare::Always,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Sum,
}];
/// Its heat map blurred into its other target (`Material::HeatBlur`), over the screen
const HEAT_BLUR: [Step; 1] = [Step {
    vertex: "vertex",
    fragment: "fragment_blur",
    depth_write: false,
    compare: Compare::Always,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Replace,
}];
/// The camera's depth copied (`Material::DepthCopy`): its pixels as they are
const DEPTH_COPY: [Step; 1] = [Step {
    vertex: "vertex",
    fragment: "fragment",
    depth_write: false,
    compare: Compare::Always,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Replace,
}];
/// Its heat map laid over the frame (`Material::HeatLay`), premultiplied, the frame's depth neither tested nor written
const HEAT_LAY: [Step; 1] = [Step {
    vertex: "vertex",
    fragment: "fragment_lay",
    depth_write: false,
    compare: Compare::Always,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Premultiplied,
}];

/// A vector layer's ground under each pixel over the relief (`Material::VectorGround`), over the screen: its point
/// written, its depth too
const VECTOR_GROUND: [Step; 1] = [Step {
    vertex: "vertex",
    fragment: "fragment",
    depth_write: true,
    compare: Compare::Always,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Replace,
}];
/// A tile's box's faces in front of the ground marking its pixels with its reference (`PixelPart::Mark`)
const PIXELS_MARK: [Step; 1] = [Step {
    vertex: "vertex",
    fragment: "fragment_mark",
    depth_write: false,
    compare: Compare::Less,
    stencil: Stencil::Mark,
    colors: false,
    blend: Blend::Replace,
}];
/// Its faces turned away behind the ground coloring the pixels it marked (`PixelPart::Color`)
const PIXELS_COLOR: [Step; 1] = [Step {
    vertex: "vertex",
    fragment: "fragment",
    depth_write: false,
    compare: Compare::Greater,
    stencil: Stencil::Marked,
    colors: true,
    blend: Blend::Replace,
}];
/// The box holding the eye: its faces in front are behind the eye, none marks; its faces turned away color every
/// pixel (`PixelPart::Inside`)
const PIXELS_INSIDE: [Step; 1] = [Step {
    vertex: "vertex",
    fragment: "fragment",
    depth_write: false,
    compare: Compare::Greater,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Replace,
}];

/// The stencil's bit a raster mask's polygon's rings count in (`Stencil::MaskCount`)
pub const MASK_COUNT: u8 = 0x01;
/// The stencil's bit of a raster mask's polygons joined (`Stencil::MaskJoin`)
pub const MASK_KEPT: u8 = 0x80;

/// The part of a raster mask cutting a tile of a pool (`Material::RasterMask`)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MaskPart {
    /// A polygon's rings (triangles of its points), counted in the stencil's low bit
    Rings,
    /// Its box, joining it into the high bit
    Box,
    /// A triangle over the slot, clearing the texels the mask leaves out
    Cover,
}

/// A raster mask's polygon's points (`MaskPart::Rings`, `Box`): a vec2 each, clip space over the slot
const MASK_BUFFER: [VertexBuffer; 1] = [VertexBuffer {
    stride: 8,
    attributes: &[Attribute {
        location: 0,
        format: Format::Float32x2,
        offset: 0,
    }],
    rate: Rate::Vertex,
}];
/// A polygon's rings counted, its box joining it, nothing written but the stencil
const MASK_RINGS: [Step; 1] = [Step {
    vertex: "ring",
    fragment: "transparent",
    depth_write: false,
    compare: Compare::Always,
    stencil: Stencil::MaskCount,
    colors: false,
    blend: Blend::Replace,
}];
const MASK_BOX: [Step; 1] = [Step {
    stencil: Stencil::MaskJoin,
    ..MASK_RINGS[0]
}];
/// The slot's texels the mask leaves out cleared: their alpha alone
const MASK_COVER: [Step; 1] = [Step {
    vertex: "cover",
    fragment: "transparent",
    depth_write: false,
    compare: Compare::Always,
    stencil: Stencil::MaskCleared,
    colors: true,
    blend: Blend::Transparent,
}];

/// The part of a vector tile's box drawing its pixels' colors over the relief (`Material::VectorPixels`)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PixelPart {
    /// Its faces in front of the ground, marking its pixels in the stencil
    Mark,
    /// Its faces turned away behind the ground, coloring the pixels it marked
    Color,
    /// The box holding the eye: its faces turned away behind the ground, coloring every pixel
    Inside,
}

/// A layer's own targets off the frame (`Material::offscreen`): its colors' formats, and whether it has a depth
#[derive(Clone, Copy, Debug)]
pub struct Offscreen {
    /// The formats of its colors, in order
    pub colors: &'static [TargetFormat],
    /// The format of the depth tested there, if any: `TargetFormat::DepthAlone`, or `TargetFormat::Depth` with its
    /// stencil
    pub depth: Option<TargetFormat>,
}

/// Off the frame into the layer's target (`Material::SplatsAlone`): blended back to front (premultiplied), no depth
/// (the scene's read and tested in the fragment)
const SPLATS_ALONE: [Step; 1] = [Step {
    vertex: "vertex_projected",
    fragment: "fragment_splat_alone",
    depth_write: false,
    compare: Compare::Always,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Premultiplied,
}];
/// Laid over the frame (`Material::SplatsCompose`): their premultiplied colors where they stand, over everything
const SPLATS_LAID: [Step; 1] = [Step {
    vertex: "vertex",
    fragment: "fragment",
    depth_write: false,
    compare: Compare::Always,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Premultiplied,
}];

/// A 3D tile's steps from its vertex entry point: in the frame, the picking pass and a scene's depth over the finest
/// level drawn at each pixel (`Stencil::Level`); its lit windows at night, added on the faces drawn
struct TileSteps {
    color: [Step; 1],
    pick: [Step; 1],
    depth: [Step; 1],
    lights: [Step; 1],
}

impl TileSteps {
    const fn of(vertex: &'static str) -> Self {
        Self {
            color: [level_step((vertex, "fragment"), Blend::Alpha)],
            pick: [level_step((vertex, "fragment_pick"), Blend::Replace)],
            depth: [level_step((vertex, "fragment_clip_depth"), Blend::Replace)],
            lights: [model_step(
                (vertex, "fragment_lights"),
                false,
                Compare::Equal,
                Blend::Add,
            )],
        }
    }
}

/// A 3D tile's step over the finest level drawn at each pixel: `vertex` then `fragment`, its depth tested and written
const fn level_step((vertex, fragment): (&'static str, &'static str), blend: Blend) -> Step {
    Step {
        vertex,
        fragment,
        depth_write: true,
        compare: Compare::LessEqual,
        stencil: Stencil::Level,
        colors: true,
        blend,
    }
}

const PLAIN_TILE: TileSteps = TileSteps::of("vertex_plain");
const FEATURED_TILE: TileSteps = TileSteps::of("vertex");
/// A 3D tile's points, facing the screen, over the finest level: their depth tested, not written, nor the stencil
const TILE_POINT_STEPS: [Step; 1] = [Step {
    vertex: "vertex_point",
    fragment: "fragment_point",
    depth_write: false,
    compare: Compare::LessEqual,
    stencil: Stencil::Leveled,
    colors: true,
    blend: Blend::Alpha,
}];

/// A point cloud's points: opaque, their depth written (the clipping volume tested by each point moves out those it
/// cuts); each its handle in the picking pass
const POINT_CLOUD: [Step; 1] = [Step {
    vertex: "vertex",
    fragment: "fragment",
    depth_write: true,
    compare: Compare::LessEqual,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Replace,
}];
const PICK_POINT_CLOUD: [Step; 1] = [Step {
    fragment: "fragment_pick",
    ..POINT_CLOUD[0]
}];
/// Lit: their colors and depth packed into the layer's targets (`draw::OFFSCREEN`)
const POINTS_INTO_EDL: [Step; 1] = [Step {
    fragment: "fragment_into_edl",
    ..POINT_CLOUD[0]
}];
/// Laid over the frame, opaque where a point is, its depth tested and written
const EDL: [Step; 1] = [Step {
    vertex: "vertex_screen",
    fragment: "fragment_edl",
    depth_write: true,
    compare: Compare::LessEqual,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Replace,
}];

/// A flow's trails, hidden by the relief and by the buildings in front of them
const FLOW: [Step; 1] = [over(
    ("vertex", "fragment"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Alpha,
)];
/// Bent along the relief, hidden by what is nearer
const LINES: [Step; 1] = [over(
    ("vertex_bent", "fragment_bent"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Alpha,
)];
/// The same, each pixel blended once
const TRANSLUCENT_LINES: [Step; 1] = [over(
    ("vertex_bent", "fragment_bent"),
    Compare::LessEqual,
    Stencil::Once,
    Blend::Alpha,
)];
const PICK_LINES: [Step; 1] = [over(
    ("vertex_bent", "fragment_pick_bent"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Replace,
)];
/// A lit street's glow at night, added
const GLOW: [Step; 1] = [over(
    ("vertex_bent", "fragment_glow_bent"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Add,
)];
const CIRCLES: [Step; 1] = [over(
    ("vertex", "fragment"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Alpha,
)];
const PICK_CIRCLES: [Step; 1] = [over(
    ("vertex", "fragment_pick"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Replace,
)];

/// The ground's grid (`mesh::tile_grid`): a vec2 a vertex
const GRID_ATTRIBUTES: [Attribute; 1] = [Attribute {
    location: 0,
    format: Format::Float32x2,
    offset: 0,
}];

/// A tile of the ground (`raster::INSTANCE` floats): its rects (locations 1, 2), then a layer's uv, its stand-in's
/// and their slots (3 each), then the heights (15)
const TILE_ATTRIBUTES: [Attribute; 3 + 3 * STACK] = tile_attributes();

const fn tile_attributes() -> [Attribute; 3 + 3 * STACK] {
    const fn at(format: Format, offset: u32, location: u32) -> Attribute {
        Attribute {
            location,
            format,
            offset,
        }
    }

    // A layer's 11 floats, after the two rects
    const LAYER_BYTES: u32 = 11 * 4;

    let mut out = [at(Format::Float32x4, 0, 1); 3 + 3 * STACK];
    let mut layer = 0;

    out[1] = at(Format::Float32x4, 16, 2);
    while layer < STACK {
        let base = 32 + layer as u32 * LAYER_BYTES;
        let location = 3 + 3 * layer as u32;

        out[2 + 3 * layer] = at(Format::Float32x4, base, location);
        out[3 + 3 * layer] = at(Format::Float32x4, base + 16, location + 1);
        out[4 + 3 * layer] = at(Format::Float32x3, base + 32, location + 2);
        layer += 1;
    }
    out[2 + 3 * STACK] = at(Format::Float32x4, 32 + STACK as u32 * LAYER_BYTES, 15);

    out
}

/// A line layer's piece (`mesh::pieces::Piece`): its ends, their fractions, its line
const LINE_PIECE_ATTRIBUTES: [Attribute; 3] = [
    Attribute {
        location: 0,
        format: Format::Float32x4,
        offset: 0,
    },
    Attribute {
        location: 1,
        format: Format::Float32x2,
        offset: 16,
    },
    Attribute {
        location: 2,
        format: Format::Uint32,
        offset: 24,
    },
];

/// A line layer's pieces, on the ground; in space, the heights of their ends after them (an instance each too)
const LINE_BUFFERS: [VertexBuffer; 2] = [
    VertexBuffer {
        stride: 28,
        attributes: &LINE_PIECE_ATTRIBUTES,
        rate: Rate::Instance,
    },
    VertexBuffer {
        stride: 8,
        attributes: &[Attribute {
            location: 3,
            format: Format::Float32x2,
            offset: 0,
        }],
        rate: Rate::Instance,
    },
];

/// A line layer's step: `vertex` (`vertex_lifted` in space), then `fragment`, over the frame, hidden by the hills
const fn line(lifted: bool, fragment: &'static str, stencil: Stencil, blend: Blend) -> Step {
    over(
        (if lifted { "vertex_lifted" } else { "vertex" }, fragment),
        Compare::LessEqual,
        stencil,
        blend,
    )
}

/// On the ground and in space; translucent, each pixel blended once (its joins overlap)
const FEATURE_LINES: [Step; 1] = [line(false, "fragment", Stencil::None, Blend::Alpha)];
const FEATURE_LINES_ONCE: [Step; 1] = [line(false, "fragment", Stencil::Once, Blend::Alpha)];
const LIFTED_LINES: [Step; 1] = [line(true, "fragment", Stencil::None, Blend::Alpha)];
const LIFTED_LINES_ONCE: [Step; 1] = [line(true, "fragment", Stencil::Once, Blend::Alpha)];
const PICK_FEATURE_LINES: [Step; 1] = [line(false, "fragment_pick", Stencil::None, Blend::Replace)];
const PICK_LIFTED_LINES: [Step; 1] = [line(true, "fragment_pick", Stencil::None, Blend::Replace)];

/// A model's steps in `pass`, by its vertices, whether it is glass and the part of its draws it is
const fn model_steps((vertices, glass, part): (ModelVertices, bool, ModelPart), pass: Pass) -> &'static [Step] {
    let steps = match vertices {
        ModelVertices::Plain => &PLAIN_MODEL,
        ModelVertices::Featured => &FEATURED_MODEL,
        ModelVertices::Skinned => &SKINNED_MODEL,
    };

    match (part, pass, glass) {
        (ModelPart::Seen, Pass::Color, false) => &steps.opaque,
        (ModelPart::Seen, Pass::Color, true) => &steps.glass,
        (ModelPart::Lit, Pass::Lights, _) => &steps.lights,
        (ModelPart::All, Pass::Pick, _) => &steps.pick,
        // The glass casts no shadow
        (ModelPart::Shadow, Pass::Depth, false) => &steps.depth,
        _ => &[],
    }
}

/// A 3D tile's steps in `pass`, by whether its vertices have features and the part of its draws it is
const fn tile_steps((featured, part): (bool, ModelPart), pass: Pass) -> &'static [Step] {
    let steps = if featured { &FEATURED_TILE } else { &PLAIN_TILE };

    match (part, pass) {
        (ModelPart::Seen, Pass::Color) => &steps.color,
        (ModelPart::Lit, Pass::Lights) => &steps.lights,
        (ModelPart::All, Pass::Pick) => &steps.pick,
        (ModelPart::Shadow, Pass::Depth) => &steps.depth,
        _ => &[],
    }
}

/// A line layer's steps in `pass`: on the ground or in space (`lifted`), translucent ones each pixel blended once
const fn line_steps((translucent, lifted): (bool, bool), pass: Pass) -> &'static [Step] {
    match (pass, lifted, translucent) {
        (Pass::Color, false, false) => &FEATURE_LINES,
        (Pass::Color, false, true) => &FEATURE_LINES_ONCE,
        (Pass::Color, true, false) => &LIFTED_LINES,
        (Pass::Color, true, true) => &LIFTED_LINES_ONCE,
        (Pass::Pick, false, _) => &PICK_FEATURE_LINES,
        (Pass::Pick, true, _) => &PICK_LIFTED_LINES,
        (Pass::Depth | Pass::Lights | Pass::Offscreen, ..) => &[],
    }
}

/// The ground's buffers: its grid a vertex, its tiles an instance
const GROUND_BUFFERS: [VertexBuffer; 2] = [
    VertexBuffer {
        stride: 8,
        attributes: &GRID_ATTRIBUTES,
        rate: Rate::Vertex,
    },
    VertexBuffer {
        stride: (INSTANCE * 4) as u32,
        attributes: &TILE_ATTRIBUTES,
        rate: Rate::Instance,
    },
];

/// A step of the ground's (`vertex`, then `fragment`), the stack composited premultiplied
const fn ground(fragment: &'static str, depth_write: bool, compare: Compare, colors: bool, blend: Blend) -> Step {
    Step {
        vertex: "vertex",
        fragment,
        depth_write,
        compare,
        stencil: Stencil::None,
        colors,
        blend,
    }
}

/// Over the plane or the sphere: drawn first, under all the rest
const FLAT_GROUND: [Step; 1] = [ground("fragment", false, Compare::Always, true, Blend::Premultiplied)];
/// In relief: its hills hide one another and what is drawn after
const LIFTED_GROUND: [Step; 1] = [ground("fragment", true, Compare::LessEqual, true, Blend::Premultiplied)];
/// The relief's depth into a scene's (the sun's map, the camera's)
const GROUND_DEPTH: [Step; 1] = [ground("fragment_depth", true, Compare::LessEqual, true, Blend::Replace)];
/// Its depth alone into the picking pass, its color left: the hills hide what lies behind them
const GROUND_PICK: [Step; 1] = [ground(
    "fragment_depth",
    true,
    Compare::LessEqual,
    false,
    Blend::Replace,
)];

/// The patches of the globe's base: its grid a vertex, a patch's bounds (longitudes, latitudes) an instance
const GLOBE_BUFFERS: [VertexBuffer; 2] = [
    GROUND_BUFFERS[0],
    VertexBuffer {
        stride: 16,
        attributes: &[Attribute {
            location: 1,
            format: Format::Float32x4,
            offset: 0,
        }],
        rate: Rate::Instance,
    },
];

/// A step of the backdrop's: over what is drawn, the depth neither tested nor written
const fn backdrop((vertex, fragment): (&'static str, &'static str)) -> Step {
    Step {
        vertex,
        fragment,
        depth_write: false,
        compare: Compare::Always,
        stencil: Stencil::None,
        colors: true,
        blend: Blend::Alpha,
    }
}

/// Space behind the globe, the sky over the plane: a triangle over the screen each
const SPACE: [Step; 1] = [backdrop(("screen", "space_color"))];
const ATMOSPHERE: [Step; 1] = [backdrop(("screen", "atmosphere_color"))];
/// The globe's base under the tiles
const GLOBE: [Step; 1] = [backdrop(("vertex", "fragment"))];

/// The sun's shadows and the night, multiplied into the frame from the camera's depth and the sun's map
const SHADE: [Step; 1] = [Step {
    blend: Blend::Multiply,
    ..backdrop(("vertex", "fragment"))
}];

/// The one buffer of the materials of a single one
const fn one(buffer: &'static [VertexBuffer; 1], topology: Topology) -> Vertices {
    Vertices {
        buffers: buffer,
        topology,
        front: Winding::Counterclockwise,
        cull: false,
    }
}

const BLOCK_BUFFER: [VertexBuffer; 1] = [VertexBuffer {
    stride: 40,
    attributes: &BLOCK_ATTRIBUTES,
    rate: Rate::Vertex,
}];
const FILL_BUFFER: [VertexBuffer; 1] = [VertexBuffer {
    stride: size_of::<Vertex>() as u32,
    attributes: &FILL_ATTRIBUTES,
    rate: Rate::Vertex,
}];
const PIECE_BUFFER: [VertexBuffer; 1] = [VertexBuffer {
    stride: PIECE_BYTES,
    attributes: &PIECE_ATTRIBUTES,
    rate: Rate::Instance,
}];
const POINT_BUFFER: [VertexBuffer; 1] = [VertexBuffer {
    stride: size_of::<Point>() as u32,
    attributes: &POINT_ATTRIBUTES,
    rate: Rate::Instance,
}];

impl Material {
    /// Its module (`draw::shaders`)
    #[must_use]
    pub fn shader(self) -> Shader<'static> {
        match self {
            Self::Custom(id) => Shader::Interned(super::custom::get(id).source),
            Self::Blocks {
                source: Blocks::Batches,
                ..
            } => Shader::Extrusions,
            Self::Blocks {
                source: Blocks::Tiles, ..
            } => Shader::VectorBlocks,
            Self::TileFills { .. } => Shader::VectorFills,
            Self::TileLines { .. } | Self::TileGlow => Shader::VectorLines,
            Self::TileCircles => Shader::VectorCircles,
            Self::Ground { .. } => Shader::RasterCompose,
            Self::Space => Shader::Space,
            Self::Atmosphere => Shader::Atmosphere,
            Self::Globe => Shader::Globe,
            Self::Shade => Shader::Scene,
            Self::Circles => Shader::Circles,
            Self::Lines { .. } => Shader::Lines,
            Self::Fills { .. } | Self::FillFeatures => Shader::Fills,
            Self::Volumes => Shader::Volumes,
            Self::Network { .. } | Self::NetworkHeat => Shader::Network,
            Self::HeatBlur | Self::HeatLay => Shader::Heat,
            Self::DepthCopy => Shader::DepthCopy,
            Self::VectorGround => Shader::VectorGround,
            Self::RasterMask { .. } => Shader::RasterMask,
            Self::VectorPixels { .. } => Shader::VectorPixels,
            Self::Flow => Shader::Flow,
            Self::Symbols { .. } => Shader::Symbols,
            Self::Models { .. } => Shader::Models,
            Self::Points { .. } => Shader::Points,
            Self::Edl => Shader::Edl,
            // The splats' material in the module of their compute too
            Self::Splats | Self::SplatsAlone => Shader::Tiles3d { projected: true },
            Self::SplatsCompose => Shader::SplatsCompose,
            Self::Tiles3d { .. } | Self::TilePoints => Shader::Tiles3d {
                // Its meshes and points: the module without the splats' projection (`Splats`' above)
                projected: false,
            },
        }
    }

    /// Whether its module reads the clipping volume (`analysis::clip`, its `CLIPPED` override): the 3D layers' (the
    /// blocks, the models, the 3D Tiles' meshes and points, the point clouds' points; the splats' by their projection's
    /// kernel, `compute::Kernel::clipped`); its pipelines then made plain and cut
    #[must_use]
    pub const fn clipped(self) -> bool {
        matches!(
            self,
            Self::Blocks { .. } | Self::Models { .. } | Self::Tiles3d { .. } | Self::TilePoints | Self::Points { .. }
        )
    }

    /// Its layer's own targets off the frame (`Pass::Offscreen`): their colors' formats in order, and whether a depth
    /// is tested there. A point cloud's lit points: their colors and their depth packed, a depth (`draw::OFFSCREEN`);
    /// the splats: their premultiplied colors alone; a fill layer's features: a number a pixel; a network's heat map;
    /// a vector layer's ground points and pixels' colors over the relief, a depth with its stencil
    #[must_use]
    pub const fn offscreen(self) -> Offscreen {
        match self {
            // Their colors packed, the depth packed as the camera's (the depth copied)
            Self::SplatsAlone | Self::DepthCopy => Offscreen {
                colors: &[TargetFormat::Packed],
                depth: None,
            },
            Self::FillFeatures => Offscreen {
                colors: &[TargetFormat::Ids],
                depth: None,
            },
            Self::NetworkHeat | Self::HeatBlur => Offscreen {
                colors: &[TargetFormat::Heat],
                depth: None,
            },
            // The ground's depth written with its points, each sublayer's pixels marked in the stencil
            Self::VectorGround => Offscreen {
                colors: &[TargetFormat::GroundPoints],
                depth: Some(TargetFormat::Depth),
            },
            // A pool's slot, its stencil
            Self::VectorPixels { .. } | Self::RasterMask { .. } => Offscreen {
                colors: &[TargetFormat::Colors],
                depth: Some(TargetFormat::Depth),
            },
            _ => Offscreen {
                colors: &[TargetFormat::Packed, TargetFormat::Packed],
                depth: Some(TargetFormat::DepthAlone),
            },
        }
    }

    /// Whether its module reads the view at group 0 (`draw::view`), its bindings' groups after it; else its bindings
    /// are its groups from 0 (the backdrop's own uniforms, the view's inverse among them)
    #[must_use]
    pub const fn view(self) -> bool {
        !matches!(
            self,
            Self::Space
                | Self::Atmosphere
                | Self::Globe
                | Self::Shade
                | Self::Edl
                | Self::SplatsCompose
                | Self::HeatBlur
                | Self::DepthCopy
                | Self::HeatLay
                | Self::RasterMask { .. }
        )
    }

    /// Its vertices
    #[must_use]
    pub fn vertices(self) -> Vertices {
        match self {
            Self::Custom(id) => super::custom::get(id).vertices,
            Self::Blocks { .. } => one(&BLOCK_BUFFER, Topology::Triangles),
            // A volume's vertex as a fill's (`mesh::volumes::VolumeVertex`): seen from inside as from outside
            Self::TileFills { .. } | Self::Fills { .. } | Self::Volumes => one(&FILL_BUFFER, Topology::Triangles),
            Self::TileLines { .. } | Self::TileGlow => one(&PIECE_BUFFER, Topology::Strip),
            Self::TileCircles | Self::Circles => one(&POINT_BUFFER, Topology::Strip),
            Self::Symbols { .. } => one(&QUAD_BUFFER, Topology::Strip),
            Self::Tiles3d { featured, .. } => Vertices {
                buffers: if featured { &TILE_FEATURED } else { &TILE_PLAIN },
                topology: Topology::Triangles,
                front: Winding::Counterclockwise,
                cull: false,
            },
            Self::TilePoints | Self::Points { .. } => one(&POINTS, Topology::Strip),
            Self::Splats | Self::SplatsAlone => one(&SPLATS, Topology::Strip),
            Self::Models { vertices, .. } => Vertices {
                buffers: match vertices {
                    ModelVertices::Plain => &MODEL_PLAIN,
                    ModelVertices::Featured => &MODEL_FEATURED,
                    ModelVertices::Skinned => &MODEL_SKINNED,
                },
                topology: Topology::Triangles,
                front: Winding::Counterclockwise,
                cull: false,
            },
            // Each segment of a trail a strip, its ends read from the ring of trails by its instance
            Self::Flow => Vertices {
                buffers: &[],
                topology: Topology::Strip,
                front: Winding::Counterclockwise,
                cull: false,
            },
            // A raster mask's rings and boxes: their points, indexed in order
            Self::RasterMask {
                part: MaskPart::Rings | MaskPart::Box,
            } => one(&MASK_BUFFER, Topology::Triangles),
            // A tile's box (36 vertices, no buffers): its faces in front of the ground marking its pixels, culled behind;
            // its faces turned away (wound the other way: culled in front) coloring them
            Self::VectorPixels { part } => Vertices {
                buffers: &[],
                topology: Topology::Triangles,
                front: if matches!(part, PixelPart::Mark) {
                    Winding::Counterclockwise
                } else {
                    Winding::Clockwise
                },
                cull: true,
            },
            // Each piece a strip built on screen, as a line layer's
            Self::Network { .. } | Self::NetworkHeat => Vertices {
                buffers: LINE_BUFFERS.split_at(1).0,
                topology: Topology::Strip,
                front: Winding::Counterclockwise,
                cull: false,
            },
            // Each piece a strip built on screen
            Self::Lines { lifted, .. } => Vertices {
                buffers: if lifted {
                    &LINE_BUFFERS
                } else {
                    LINE_BUFFERS.split_at(1).0
                },
                topology: Topology::Strip,
                front: Winding::Counterclockwise,
                cull: false,
            },
            // Flat, the far side of the globe culled; in relief both faces (the skirts hang under the edges)
            Self::Ground { lifted } => Vertices {
                buffers: &GROUND_BUFFERS,
                topology: Topology::Triangles,
                front: Winding::Clockwise,
                cull: !lifted,
            },
            // A triangle over the screen, its corners from their number alone
            Self::Space
            | Self::Atmosphere
            | Self::Shade
            | Self::Edl
            | Self::SplatsCompose
            | Self::FillFeatures
            | Self::HeatBlur
            | Self::DepthCopy
            | Self::HeatLay
            | Self::VectorGround
            | Self::RasterMask { part: MaskPart::Cover } => Vertices {
                buffers: &[],
                topology: Topology::Triangles,
                front: Winding::Counterclockwise,
                cull: false,
            },
            // Its far side culled
            Self::Globe => Vertices {
                buffers: &GLOBE_BUFFERS,
                topology: Topology::Triangles,
                front: Winding::Clockwise,
                cull: true,
            },
        }
    }

    /// The steps it is drawn in, in turn, in `pass` (each over all the run's draws)
    #[must_use]
    pub fn steps(self, pass: Pass) -> &'static [Step] {
        match (self, pass) {
            (Self::Custom(id), pass) => super::custom::get(id).steps(pass),
            (Self::Blocks { translucent: true, .. }, Pass::Color) => &TRANSLUCENT,
            (Self::Blocks { .. }, Pass::Color) => &SOLID,
            (Self::Blocks { .. }, Pass::Pick) => &PICK,
            (Self::Blocks { .. }, Pass::Depth) => &DEPTH,
            (Self::Blocks { .. }, Pass::Lights) => &LIGHTS,
            (Self::TileFills { volume: false } | Self::Fills { volume: false, .. }, Pass::Color) => &FLAT_FILLS,
            (
                Self::TileFills { volume: true }
                | Self::Fills {
                    volume: true,
                    varied: false,
                },
                Pass::Color,
            ) => &VOLUME_FILLS,
            (Self::TileLines { translucent: false }, Pass::Color) => &LINES,
            (Self::TileLines { translucent: true }, Pass::Color) => &TRANSLUCENT_LINES,
            (Self::TileLines { .. }, Pass::Pick) => &PICK_LINES,
            (Self::TileGlow, Pass::Lights) => &GLOW,
            (Self::TileCircles | Self::Circles, Pass::Color) => &CIRCLES,
            (Self::Lines { translucent, lifted }, _) => line_steps((translucent, lifted), pass),
            (
                Self::Fills {
                    volume: true,
                    varied: true,
                },
                Pass::Color,
            ) => &VOLUME_FILLS_VARIED,
            (Self::Fills { volume: false, .. }, Pass::Pick) => &FILL_IDS,
            (Self::Volumes, Pass::Color) => &VOLUMES,
            (Self::Network { halo: false }, Pass::Color) => &NETWORK,
            (Self::Network { halo: false }, Pass::Pick) => &PICK_NETWORK,
            (Self::Network { halo: true }, Pass::Color) => &NETWORK_HALO,
            (Self::Flow, Pass::Color) => &FLOW,
            (Self::Symbols { tested: false }, Pass::Color) => &SYMBOLS,
            (Self::Symbols { tested: true }, Pass::Color) => &TESTED_SYMBOLS,
            (
                Self::Models {
                    vertices, glass, part, ..
                },
                _,
            ) => model_steps((vertices, glass, part), pass),
            (Self::Tiles3d { featured, part, .. }, _) => tile_steps((featured, part), pass),
            (Self::TilePoints, Pass::Color) => &TILE_POINT_STEPS,
            (Self::Points { lit: false }, Pass::Color) => &POINT_CLOUD,
            (Self::Points { lit: true }, Pass::Offscreen) => &POINTS_INTO_EDL,
            (Self::Points { .. }, Pass::Pick) => &PICK_POINT_CLOUD,
            (Self::Volumes, Pass::Pick) => &PICK_VOLUMES,
            (
                Self::Fills {
                    volume: true,
                    varied: true,
                },
                Pass::Pick,
            ) => &VOLUME_FILL_IDS,
            (Self::TileCircles | Self::Circles, Pass::Pick) => &PICK_CIRCLES,
            (Self::Ground { lifted: false }, Pass::Color) => &FLAT_GROUND,
            (Self::Ground { lifted: true }, Pass::Color) => &LIFTED_GROUND,
            (Self::Ground { lifted: true }, Pass::Depth) => &GROUND_DEPTH,
            (Self::Ground { lifted: true }, Pass::Pick) => &GROUND_PICK,
            (
                Self::Space
                | Self::Atmosphere
                | Self::Globe
                | Self::Shade
                | Self::Edl
                | Self::Splats
                | Self::SplatsAlone
                | Self::SplatsCompose
                | Self::FillFeatures
                | Self::NetworkHeat
                | Self::HeatBlur
                | Self::DepthCopy
                | Self::HeatLay
                | Self::VectorGround
                | Self::VectorPixels { .. }
                | Self::RasterMask { .. },
                _,
            ) => screen_steps(self, pass),
            (
                Self::TileFills { .. }
                | Self::TileLines { .. }
                | Self::TileGlow
                | Self::TileCircles
                | Self::Ground { .. }
                | Self::Circles
                | Self::Fills { .. }
                | Self::Volumes
                | Self::Network { .. }
                | Self::Flow
                | Self::Symbols { .. }
                | Self::TilePoints
                | Self::Points { .. },
                _,
            )
            // Only lit points are drawn off the frame
            | (_, Pass::Offscreen) => &[],
        }
    }
}

/// The steps of the backdrop, of the materials over the screen and of those a layer draws off the frame or lays over it
/// (`Material::steps`)
const fn screen_steps(material: Material, pass: Pass) -> &'static [Step] {
    match (material, pass) {
        (Material::Space, Pass::Color) => &SPACE,
        (Material::Atmosphere, Pass::Color) => &ATMOSPHERE,
        (Material::Globe, Pass::Color) => &GLOBE,
        (Material::Shade, Pass::Color) => &SHADE,
        (Material::Edl, Pass::Color) => &EDL,
        (Material::Splats, Pass::Color) => &SPLAT_STEPS,
        (Material::SplatsAlone, Pass::Offscreen) => &SPLATS_ALONE,
        (Material::SplatsCompose, Pass::Color) => &SPLATS_LAID,
        (Material::FillFeatures, Pass::Offscreen) => &FILL_FEATURES,
        (Material::NetworkHeat, Pass::Offscreen) => &NETWORK_HEAT,
        (Material::HeatBlur, Pass::Offscreen) => &HEAT_BLUR,
        (Material::DepthCopy, Pass::Offscreen) => &DEPTH_COPY,
        (Material::HeatLay, Pass::Color) => &HEAT_LAY,
        (Material::VectorGround, Pass::Offscreen) => &VECTOR_GROUND,
        (Material::VectorPixels { part: PixelPart::Mark }, Pass::Offscreen) => &PIXELS_MARK,
        (Material::VectorPixels { part: PixelPart::Color }, Pass::Offscreen) => &PIXELS_COLOR,
        (
            Material::VectorPixels {
                part: PixelPart::Inside,
            },
            Pass::Offscreen,
        ) => &PIXELS_INSIDE,
        (Material::RasterMask { part: MaskPart::Rings }, Pass::Offscreen) => &MASK_RINGS,
        (Material::RasterMask { part: MaskPart::Box }, Pass::Offscreen) => &MASK_BOX,
        (Material::RasterMask { part: MaskPart::Cover }, Pass::Offscreen) => &MASK_COVER,
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_materials_attributes_tile_its_vertex() {
        let materials = [
            Material::Blocks {
                translucent: false,
                source: Blocks::Batches,
            },
            Material::TileFills { volume: false },
            Material::TileLines { translucent: false },
            Material::TileCircles,
            Material::Ground { lifted: true },
            Material::Globe,
            Material::Lines {
                translucent: false,
                lifted: true,
            },
            Material::Models {
                vertices: ModelVertices::Skinned,
                textured: false,
                glass: false,
                part: ModelPart::Seen,
            },
            Material::Models {
                vertices: ModelVertices::Featured,
                textured: false,
                glass: false,
                part: ModelPart::Seen,
            },
            Material::Tiles3d {
                featured: true,
                textured: false,
                part: ModelPart::Seen,
            },
            Material::TilePoints,
            Material::Points { lit: false },
        ];

        for material in materials {
            for buffer in material.vertices().buffers {
                let end = buffer.attributes.iter().fold(0, |at, a| {
                    assert_eq!(
                        a.offset, at,
                        "{material:?}: attribute {} where the last ended",
                        a.location
                    );
                    at + a.format.bytes()
                });

                assert_eq!(end, buffer.stride, "{material:?}");
            }
        }
    }

    #[test]
    fn the_grounds_locations_are_its_buffers_own() {
        let locations: Vec<u32> = Material::Ground { lifted: false }
            .vertices()
            .buffers
            .iter()
            .flat_map(|b| b.attributes.iter().map(|a| a.location))
            .collect();

        assert_eq!(locations, (0..locations.len() as u32).collect::<Vec<_>>());
    }

    #[test]
    #[expect(clippy::too_many_lines, reason = "every material listed, a line or a few each")]
    fn a_material_has_steps_in_the_passes_it_takes_part_in_only() {
        let materials = [
            Material::Blocks {
                translucent: true,
                source: Blocks::Tiles,
            },
            Material::TileFills { volume: true },
            Material::TileLines { translucent: true },
            Material::TileGlow,
            Material::TileCircles,
            Material::Ground { lifted: false },
            Material::Ground { lifted: true },
            Material::Space,
            Material::Atmosphere,
            Material::Globe,
            Material::Shade,
            Material::Circles,
            Material::Lines {
                translucent: true,
                lifted: true,
            },
            Material::Fills {
                volume: false,
                varied: false,
            },
            Material::Fills {
                volume: true,
                varied: false,
            },
            Material::Fills {
                volume: true,
                varied: true,
            },
            Material::Volumes,
            Material::Network { halo: false },
            Material::Network { halo: true },
            Material::Flow,
            Material::Symbols { tested: true },
            Material::TilePoints,
            Material::Tiles3d {
                featured: true,
                textured: true,
                part: ModelPart::Seen,
            },
            Material::Tiles3d {
                featured: false,
                textured: false,
                part: ModelPart::Lit,
            },
            Material::Tiles3d {
                featured: true,
                textured: false,
                part: ModelPart::All,
            },
            Material::Tiles3d {
                featured: false,
                textured: false,
                part: ModelPart::Shadow,
            },
            Material::Models {
                vertices: ModelVertices::Skinned,
                textured: true,
                glass: false,
                part: ModelPart::Seen,
            },
            Material::Models {
                vertices: ModelVertices::Featured,
                textured: false,
                glass: true,
                part: ModelPart::Seen,
            },
            Material::Models {
                vertices: ModelVertices::Plain,
                textured: false,
                glass: false,
                part: ModelPart::Lit,
            },
            Material::Models {
                vertices: ModelVertices::Plain,
                textured: false,
                glass: false,
                part: ModelPart::All,
            },
            Material::Models {
                vertices: ModelVertices::Plain,
                textured: false,
                glass: false,
                part: ModelPart::Shadow,
            },
            Material::Points { lit: false },
            Material::Points { lit: true },
            Material::Edl,
            Material::Splats,
            Material::SplatsAlone,
            Material::SplatsCompose,
            Material::FillFeatures,
            Material::NetworkHeat,
            Material::HeatBlur,
            Material::HeatLay,
            Material::DepthCopy,
            Material::VectorGround,
            Material::VectorPixels { part: PixelPart::Mark },
            Material::VectorPixels { part: PixelPart::Color },
            Material::VectorPixels {
                part: PixelPart::Inside,
            },
            Material::RasterMask { part: MaskPart::Rings },
            Material::RasterMask { part: MaskPart::Box },
            Material::RasterMask { part: MaskPart::Cover },
        ];

        for material in materials {
            for pass in [Pass::Color, Pass::Depth, Pass::Lights, Pass::Pick, Pass::Offscreen] {
                assert_eq!(
                    material.passes().has(pass),
                    !material.steps(pass).is_empty(),
                    "{material:?} in {pass:?}"
                );
            }
        }
    }
}
