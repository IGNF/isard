//! A material by its interface, as every backend draws it (#538): its vertices' layout, and in each pass the steps it
//! is drawn in (the module's entry points, the depth test and write, the stencil, the colors written and how they
//! blend). Its groups are `draw::Bindings`, its WGSL `draw::shaders`. A backend makes its pipelines from this alone;
//! one bringing its own shaders keeps the same interface.

use crate::draw::shaders::Shader;
use crate::draw::{Blocks, Material, Pass};
use crate::mesh::points::Point;
use crate::mesh::shapes::Vertex;
use crate::raster::{INSTANCE, STACK};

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
}

impl Format {
    /// Its bytes
    #[must_use]
    pub const fn bytes(self) -> u32 {
        match self {
            Self::Float32 | Self::Uint32 => 4,
            Self::Float32x2 => 8,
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
}

/// How a step's colors meet what is drawn
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blend {
    /// Written as they are (the picking pass's numbers, a depth packed in a color)
    Replace,
    /// Over what is drawn by their alpha, the target's alpha kept growing (`src·a + dst·(1 − a)`, alpha
    /// `src + dst·(1 − a)`)
    Alpha,
    /// Added (`src + dst`, both): the lights at night
    Add,
    /// Premultiplied by their alpha, over what is drawn (`src + dst·(1 − a)`, both): the ground's stack, composited
    /// by its shader
    Premultiplied,
    /// Multiplied into what is drawn, its alpha kept (`src·dst`, alpha `dst`): the shadows and the night
    Multiply,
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
    /// Each pixel drawn once in the run: drawn where the stencil is not the run's reference, which it then holds (the
    /// backend gives each run of such a step a reference of its own): a translucent line's joins and pieces blended
    /// once
    Once,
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

/// A line layer's steps in `pass`: on the ground or in space (`lifted`), translucent ones each pixel blended once
const fn line_steps((translucent, lifted): (bool, bool), pass: Pass) -> &'static [Step] {
    match (pass, lifted, translucent) {
        (Pass::Color, false, false) => &FEATURE_LINES,
        (Pass::Color, false, true) => &FEATURE_LINES_ONCE,
        (Pass::Color, true, false) => &LIFTED_LINES,
        (Pass::Color, true, true) => &LIFTED_LINES_ONCE,
        (Pass::Pick, false, _) => &PICK_FEATURE_LINES,
        (Pass::Pick, true, _) => &PICK_LIFTED_LINES,
        (Pass::Depth | Pass::Lights, ..) => &[],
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
    pub const fn shader(self) -> Shader<'static> {
        match self {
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
            Self::Fills { .. } => Shader::Fills,
            Self::Volumes => Shader::Volumes,
            Self::Network { .. } => Shader::Network,
            Self::Flow => Shader::Flow,
            Self::Symbols { .. } => Shader::Symbols,
        }
    }

    /// Whether its module reads the view at group 0 (`draw::view`), its bindings' groups after it; else its bindings
    /// are its groups from 0 (the backdrop's own uniforms, the view's inverse among them)
    #[must_use]
    pub const fn view(self) -> bool {
        !matches!(self, Self::Space | Self::Atmosphere | Self::Globe | Self::Shade)
    }

    /// Its vertices
    #[must_use]
    pub const fn vertices(self) -> Vertices {
        match self {
            Self::Blocks { .. } => one(&BLOCK_BUFFER, Topology::Triangles),
            // A volume's vertex as a fill's (`mesh::volumes::VolumeVertex`): seen from inside as from outside
            Self::TileFills { .. } | Self::Fills { .. } | Self::Volumes => one(&FILL_BUFFER, Topology::Triangles),
            Self::TileLines { .. } | Self::TileGlow => one(&PIECE_BUFFER, Topology::Strip),
            Self::TileCircles | Self::Circles => one(&POINT_BUFFER, Topology::Strip),
            Self::Symbols { .. } => one(&QUAD_BUFFER, Topology::Strip),
            // Each segment of a trail a strip, its ends read from the ring of trails by its instance
            Self::Flow => Vertices {
                buffers: &[],
                topology: Topology::Strip,
                front: Winding::Counterclockwise,
                cull: false,
            },
            // Each piece a strip built on screen, as a line layer's
            Self::Network { .. } => Vertices {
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
            Self::Space | Self::Atmosphere | Self::Shade => Vertices {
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
    pub const fn steps(self, pass: Pass) -> &'static [Step] {
        match (self, pass) {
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
            (Self::Space, Pass::Color) => &SPACE,
            (Self::Atmosphere, Pass::Color) => &ATMOSPHERE,
            (Self::Globe, Pass::Color) => &GLOBE,
            (Self::Shade, Pass::Color) => &SHADE,
            (
                Self::TileFills { .. }
                | Self::TileLines { .. }
                | Self::TileGlow
                | Self::TileCircles
                | Self::Ground { .. }
                | Self::Space
                | Self::Atmosphere
                | Self::Globe
                | Self::Shade
                | Self::Circles
                | Self::Fills { .. }
                | Self::Volumes
                | Self::Network { .. }
                | Self::Flow
                | Self::Symbols { .. },
                _,
            ) => &[],
        }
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
        ];

        for material in materials {
            for pass in [Pass::Color, Pass::Depth, Pass::Lights, Pass::Pick] {
                assert_eq!(
                    material.passes().has(pass),
                    !material.steps(pass).is_empty(),
                    "{material:?} in {pass:?}"
                );
            }
        }
    }
}
