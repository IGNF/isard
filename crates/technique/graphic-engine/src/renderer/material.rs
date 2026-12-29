//! Each material by its interface, as every backend draws it (#538): its vertices' layout, and in each pass the steps
//! it is drawn in (the module's entry points, the depth test and write, the stencil, the colors written and how they
//! blend), said in the GPU interface's terms (`isard_rhi::pipeline`). Its groups are `draw::Bindings`, its WGSL
//! `shaders::Shader`. A backend makes its pipelines from this alone; one bringing its own shaders keeps the same
//! interface.
//!
//! Technique level: the materials of the layers the renderer draws, by the geometry they take; it knows neither the
//! layers' data formats nor the backend.

use super::draw::{Blocks, Material, Pass};
use crate::scene::shapes::Vertex;
use crate::scene::sorted_points::Point;
use crate::shaders::Shader;
use isard_rhi::encode::ColorFormat;
use isard_rhi::memory::TargetFormat;
use isard_rhi::pipeline::{
    Attribute, Blend, Compare, Format, Rate, Stencil, Step, Topology, VertexBuffer, Vertices, Winding,
};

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
    /// In the picking pass: those the camera shows, each its index
    Picked,
    /// In a scene's depth
    Shadow,
}

/// Floats of an instance of the ground (a tile): its rect on the plane (4) and in Mercator (4), then the page it reads
/// (11: `pages::Sample::write`, a layer's own or a group's composed), then its heights: offset (2), scale (1) and slot
/// (1) in the elevation pool
pub const INSTANCE: usize = 8 + 11 + 4;

/// The blocks' vertex (`isard_layers::city::extrusion::Block`): offset,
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

/// A vector tile's fill vertex (`scene::shapes::Vertex`): position, what it leaves, feature, level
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

/// A volume's vertex's bytes (`city::volumes::mesh::VolumeVertex`, its size checked where both are known: the volume
/// layer's)
pub const VOLUME_BYTES: u32 = 28;

/// A volume's vertex: a fill's, then the sea level there
const VOLUME_ATTRIBUTES: [Attribute; 5] = {
    let [hi, lo, feature, level] = FILL_ATTRIBUTES;

    [
        hi,
        lo,
        feature,
        level,
        Attribute {
            location: 4,
            format: Format::Float32,
            offset: 24,
        },
    ]
};

/// A vector tile's line piece's bytes (`isard_layers::vector_tiles::mesh::TilePiece`, its size checked there, where
/// both are known)
pub const PIECE_BYTES: u32 = 36;

/// A vector tile's line piece: its ends, the fractions of its line's length at them, its line, its bends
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

/// A circle's bytes (`Point`): its offset, what the offset leaves, its feature
pub const POINT_BYTES: u32 = size_of::<Point>() as u32;

/// A circle (`Point`, `POINT_BYTES`): its offset, what the offset leaves, its feature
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
/// In a page of the ground, under what it holds already (its raster layers, composed first): a style's background
/// before its raster layers
const UNDER_FILLS: [Step; 1] = [over(
    ("vertex", "fragment"),
    Compare::Always,
    Stencil::None,
    Blend::Under,
)];
/// A fill layer's features' ids, the effects read (the picking's pass)
const FILL_IDS: [Step; 1] = [over(
    ("vertex", "fragment_ids"),
    Compare::Always,
    Stencil::None,
    Blend::Replace,
)];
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
/// A symbol layer's quad (`isard-layers`' `labels::placement::Quad`): its label, its rect, its atlas rect, its scale,
/// its angle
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
/// A model's vertex (`meshes::vertices`: x, y, z, u, v)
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

/// Bytes of a model's instance (`MODEL_INSTANCE`; `models::INSTANCE_FLOATS` floats, written by `models::pack_instance`)
pub const MODEL_INSTANCE_BYTES: u32 = 88;

/// A model's instance: its offset and altitude, the columns of its model matrix, its offset's low part, its latitude's
/// and longitude's cosine and sine, its index among the layer's instances
const MODEL_INSTANCE: [Attribute; 8] = [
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
    Attribute {
        location: 12,
        format: Format::Float32,
        offset: 84,
    },
];

/// A model's vertices, then its instances; and its vertices' features, or their skin (`meshes::vertices::skin`: their
/// palette entries, weights, feature)
const MODEL_PLAIN: [VertexBuffer; 2] = [
    VertexBuffer {
        stride: 20,
        attributes: &MODEL_VERTEX,
        rate: Rate::Vertex,
    },
    VertexBuffer {
        stride: MODEL_INSTANCE_BYTES,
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

/// A 3D tile's quantized vertex (`meshes::vertices::QUANTIZED_STRIDE`): its position in the tile's box, its texture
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

/// A point of a point cloud or of a 3D tile (`meshes::vertices::points::STRIDE`): its position, its color and class,
/// its intensity and returns (a 3D tile's: its normal, and whether it has one), an instance each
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
/// A viewshed's observer compared (`Material::ViewshedCompare`): into the accumulation, the larger of it and of the
/// other observers' kept
const VIEWSHED_COMPARE: [Step; 1] = [Step {
    vertex: "vertex_screen",
    fragment: "fragment_compare",
    depth_write: false,
    compare: Compare::Always,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Max,
}];
/// A viewshed's tint (`Material::ViewshedTint`): multiplied into the frame, its depth neither tested nor written
const VIEWSHED_TINT: [Step; 1] = [over(
    ("vertex_screen", "fragment_filter"),
    Compare::Always,
    Stencil::None,
    Blend::Multiply,
)];
/// A viewshed's coverage volume (`Material::ViewshedVolume`): a haze over the frame
const VIEWSHED_VOLUME: [Step; 1] = [over(
    ("vertex_screen", "fragment_filter"),
    Compare::Always,
    Stencil::None,
    Blend::Alpha,
)];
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

/// A point of a reprojected tile's mesh: its place in the slot (clip space), then in the mosaic (pixels)
const REPROJECTION_BUFFER: [VertexBuffer; 1] = [VertexBuffer {
    stride: 16,
    attributes: &[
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
    ],
    rate: Rate::Vertex,
}];
/// A reprojected tile's pixels written into its slot, cleared before
const REPROJECTION: [Step; 1] = [Step {
    vertex: "vertex",
    fragment: "fragment",
    depth_write: false,
    compare: Compare::Always,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Replace,
}];

/// A raster layer drawn into a composed page (`Material::ComposePage`), over the page: premultiplied, over the layers
/// drawn into it before
const COMPOSE_PAGE: [Step; 1] = [Step {
    vertex: "vertex",
    fragment: "fragment",
    depth_write: false,
    compare: Compare::Always,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Premultiplied,
}];

/// The format of an immersive session's layer, as the headset gives it (`Material::Eye`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EyeLayer {
    /// Four channels of 8 bits, normalized
    Rgba8,
    /// The same, blue first
    Bgra8,
    /// Four half floats
    Rgba16Float,
}

/// Bytes of a vertex of a controller's ray (`Material::EyeRays`)
pub const RAY_VERTEX_BYTES: u32 = 32;

/// A vertex of a controller's ray: its position in clip space, its color
const RAY_BUFFER: [VertexBuffer; 1] = [VertexBuffer {
    stride: RAY_VERTEX_BYTES,
    attributes: &[
        Attribute {
            location: 0,
            format: Format::Float32x4,
            offset: 0,
        },
        Attribute {
            location: 1,
            format: Format::Float32x4,
            offset: 16,
        },
    ],
    rate: Rate::Vertex,
}];
/// An immersive session's eye laid into its layer (`Material::Eye`): its pixels as they are
const EYE: [Step; 1] = [Step {
    vertex: "vertex",
    fragment: "fragment",
    depth_write: false,
    compare: Compare::Always,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Replace,
}];
/// The controllers' rays over it (`Material::EyeRays`)
const EYE_RAYS: [Step; 1] = [Step {
    vertex: "ray_vertex",
    fragment: "ray_fragment",
    ..EYE[0]
}];

/// A layer's own targets off the frame (`Material::offscreen`): its colors' formats, and whether it has a depth
#[derive(Clone, Copy, Debug)]
pub struct Offscreen {
    /// The formats of its colors, in order
    pub colors: &'static [ColorFormat],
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
/// Bent along the relief, hidden by what is nearer (a tile's pieces at their ends only: `tiles::own_slots`)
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

/// The ground's grid (`scene::tile_grid`): a vec2 a vertex
const GRID_ATTRIBUTES: [Attribute; 1] = [Attribute {
    location: 0,
    format: Format::Float32x2,
    offset: 0,
}];

/// A tile of the ground (`INSTANCE` floats): its rects (locations 1, 2), the uv of its page, of its page's stand-in and
/// their slots (3, 4, 5), then the heights (6)
const TILE_ATTRIBUTES: [Attribute; 6] = [
    Attribute {
        location: 1,
        format: Format::Float32x4,
        offset: 0,
    },
    Attribute {
        location: 2,
        format: Format::Float32x4,
        offset: 16,
    },
    Attribute {
        location: 3,
        format: Format::Float32x4,
        offset: 32,
    },
    Attribute {
        location: 4,
        format: Format::Float32x4,
        offset: 48,
    },
    Attribute {
        location: 5,
        format: Format::Float32x3,
        offset: 64,
    },
    Attribute {
        location: 6,
        format: Format::Float32x4,
        offset: 76,
    },
];

/// A line layer's piece (`scene::pieces::Piece`): its ends, their fractions, its line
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
        (ModelPart::Picked, Pass::Pick, _) => &steps.pick,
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
        (ModelPart::Picked, Pass::Pick) => &steps.pick,
        (ModelPart::Shadow, Pass::Depth) => &steps.depth,
        _ => &[],
    }
}

/// A line layer's steps in `pass`: on the ground or in space (`lifted`), translucent ones each pixel blended once
const fn line_steps((translucent, lifted): (bool, bool), pass: Pass) -> &'static [Step] {
    match (pass, lifted, translucent) {
        // On the ground: into the frame, and into a composed page of the ground over the relief (`draping`)
        (Pass::Color | Pass::Offscreen, false, false) => &FEATURE_LINES,
        (Pass::Color | Pass::Offscreen, false, true) => &FEATURE_LINES_ONCE,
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
/// The poles' images over it
const CAPS: [Step; 1] = [backdrop(("vertex_cap", "fragment_cap"))];

/// The sun's shadows and the night, multiplied into the frame from the camera's depth and the sun's map
const SHADE: [Step; 1] = [Step {
    blend: Blend::Multiply,
    ..backdrop(("vertex", "fragment"))
}];

/// A panorama's images and a projector's, laid over the frame by their alpha
const PANORAMA: [Step; 1] = [backdrop(("vertex", "fragment"))];
const PROJECTOR: [Step; 1] = [backdrop(("vertex_screen", "fragment_project"))];
/// A quad's image, hidden by what stands before it
const QUAD: [Step; 1] = [over(
    ("vertex_quad", "fragment_quad"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Alpha,
)];

/// An outline's band where the scene hides it, faint; then where nothing does, solid
const OUTLINE_BEHIND: [Step; 1] = [over(
    ("vertex_outline", "fragment_outline_faint"),
    Compare::Greater,
    Stencil::None,
    Blend::Alpha,
)];
const OUTLINE: [Step; 1] = [over(
    ("vertex_outline", "fragment_outline"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Alpha,
)];

/// A vertex of an outline's band (`outlines::CORNERS`): its segment's two ends, then its corner (along, across)
const OUTLINE_BUFFER: [VertexBuffer; 1] = [VertexBuffer {
    stride: 32,
    attributes: &[
        Attribute {
            location: 0,
            format: Format::Float32x3,
            offset: 0,
        },
        Attribute {
            location: 1,
            format: Format::Float32x3,
            offset: 12,
        },
        Attribute {
            location: 2,
            format: Format::Float32x2,
            offset: 24,
        },
    ],
    rate: Rate::Vertex,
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
const VOLUME_BUFFER: [VertexBuffer; 1] = [VertexBuffer {
    stride: VOLUME_BYTES,
    attributes: &VOLUME_ATTRIBUTES,
    rate: Rate::Vertex,
}];
const PIECE_BUFFER: [VertexBuffer; 1] = [VertexBuffer {
    stride: PIECE_BYTES,
    attributes: &PIECE_ATTRIBUTES,
    rate: Rate::Instance,
}];
const POINT_BUFFER: [VertexBuffer; 1] = [VertexBuffer {
    stride: POINT_BYTES,
    attributes: &POINT_ATTRIBUTES,
    rate: Rate::Instance,
}];

impl Material {
    /// What its module declares (`isard_rhi::reflect`): isard's own read when the code was written
    /// (`shaders::reflected`), a custom material's from its description (`custom::reflected`)
    #[must_use]
    pub fn reflected(self) -> isard_rhi::reflect::Reflected {
        match self {
            Self::Custom(id) => super::custom::reflected(id),
            _ => crate::shaders::reflected::reflected(&self.shader())
                .unwrap_or_else(|| unreachable!("a core material's module is in shaders/reflected.rs")),
        }
    }

    /// Its module (`shaders::Shader`)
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
            Self::TileLines { .. } | Self::TilePickedLines | Self::TileGlow => Shader::VectorLines,
            Self::TileCircles => Shader::VectorCircles,
            Self::Ground { .. } => Shader::RasterCompose,
            Self::Space => Shader::Space,
            Self::Atmosphere => Shader::Atmosphere {
                field_of_view: super::view::FOV,
            },
            Self::Globe | Self::Caps => Shader::Globe,
            Self::Shade => Shader::Scene,
            Self::Circles => Shader::Circles,
            Self::Lines { .. } => Shader::Lines,
            Self::Fills => Shader::Fills,
            Self::Volumes => Shader::Volumes,
            Self::Network { .. } | Self::NetworkHeat => Shader::Network,
            Self::HeatBlur | Self::HeatLay => Shader::Heat,
            Self::DepthCopy => Shader::DepthCopy,
            Self::Eye { .. } | Self::EyeRays { .. } => Shader::XrEye,
            Self::ViewshedCompare => Shader::ViewshedCompare,
            Self::ViewshedTint => Shader::ViewshedTint,
            Self::ViewshedVolume => Shader::ViewshedVolume,
            Self::Panorama => Shader::Panorama {
                cameras: super::projections::panorama::CAMERAS,
            },
            Self::Projector => Shader::Projectors,
            Self::Quad => Shader::Quads,
            Self::Outline { .. } => Shader::Outline,
            Self::RasterMask { .. } => Shader::RasterMask,
            Self::RasterReprojection => Shader::RasterReprojection,
            Self::ComposePage => Shader::ComposePage,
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
    /// the splats: their premultiplied colors alone; a network's heat map; what is drawn into a pool's slot or a page
    /// of the ground, its colors and a depth with its stencil
    #[must_use]
    pub const fn offscreen(self) -> Offscreen {
        match self {
            // Their colors packed, the depth packed as the camera's (the depth copied)
            Self::SplatsAlone | Self::DepthCopy => Offscreen {
                colors: &[ColorFormat::Target(TargetFormat::Packed)],
                depth: None,
            },
            Self::NetworkHeat | Self::HeatBlur => Offscreen {
                colors: &[ColorFormat::Target(TargetFormat::Heat)],
                depth: None,
            },
            // A pool's slot, cut by a mask in its stencil; a composed page's, for the fills and lines of a vector style
            // or of a layer (the stencil: a translucent line's pixels blended once)
            Self::RasterMask { .. }
            | Self::TileFills { .. }
            | Self::TileLines { .. }
            | Self::Fills
            | Self::Lines { .. } => Offscreen {
                colors: &[ColorFormat::Target(TargetFormat::Colors)],
                depth: Some(TargetFormat::Depth),
            },
            // A pool's slot, a composed page's, without a stencil; a viewshed's accumulation: seen and within reach
            Self::RasterReprojection | Self::ComposePage | Self::ViewshedCompare => Offscreen {
                colors: &[ColorFormat::Target(TargetFormat::Colors)],
                depth: None,
            },
            Self::Eye { format } | Self::EyeRays { format } => Offscreen {
                colors: match format {
                    EyeLayer::Rgba8 => &[ColorFormat::Rgba8],
                    EyeLayer::Bgra8 => &[ColorFormat::Bgra8],
                    EyeLayer::Rgba16Float => &[ColorFormat::Rgba16Float],
                },
                depth: None,
            },
            _ => Offscreen {
                colors: &[
                    ColorFormat::Target(TargetFormat::Packed),
                    ColorFormat::Target(TargetFormat::Packed),
                ],
                depth: Some(TargetFormat::DepthAlone),
            },
        }
    }

    /// Whether its module reads the view at group 0 (`ViewUniforms`, as the caller fills it), its bindings' groups
    /// after it; else its bindings are its groups from 0 (the backdrop's own uniforms, the view's inverse among them)
    #[must_use]
    pub const fn view(self) -> bool {
        !matches!(
            self,
            Self::Space
                | Self::Atmosphere
                | Self::Globe
                | Self::Caps
                | Self::Shade
                | Self::ViewshedCompare
                | Self::ViewshedTint
                | Self::ViewshedVolume
                | Self::Edl
                | Self::SplatsCompose
                | Self::HeatBlur
                | Self::DepthCopy
                | Self::Eye { .. }
                | Self::EyeRays { .. }
                | Self::HeatLay
                | Self::Panorama
                | Self::Projector
                | Self::Outline { .. }
                | Self::RasterMask { .. }
                | Self::RasterReprojection
                | Self::ComposePage
        )
    }

    /// Its vertices
    #[must_use]
    pub fn vertices(self) -> Vertices {
        match self {
            Self::Custom(id) => super::custom::get(id).vertices,
            Self::Blocks { .. } => one(&BLOCK_BUFFER, Topology::Triangles),
            Self::TileFills { .. } | Self::Fills => one(&FILL_BUFFER, Topology::Triangles),
            // Seen from inside as from outside
            Self::Volumes => one(&VOLUME_BUFFER, Topology::Triangles),
            Self::TileLines { .. } | Self::TilePickedLines | Self::TileGlow => one(&PIECE_BUFFER, Topology::Strip),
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
            // Each segment of a trail a strip, its ends read from the ring of trails by its instance; a quad's four
            // corners, from their number alone
            Self::Flow | Self::Quad => Vertices {
                buffers: &[],
                topology: Topology::Strip,
                front: Winding::Counterclockwise,
                cull: false,
            },
            Self::Outline { .. } => one(&OUTLINE_BUFFER, Topology::Triangles),
            Self::EyeRays { .. } => one(&RAY_BUFFER, Topology::Triangles),
            // A raster mask's rings and boxes: their points, indexed in order
            Self::RasterMask {
                part: MaskPart::Rings | MaskPart::Box,
            } => one(&MASK_BUFFER, Topology::Triangles),
            // A reprojected tile's mesh, its cells' triangles indexed
            Self::RasterReprojection => one(&REPROJECTION_BUFFER, Topology::Triangles),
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
            | Self::ViewshedCompare
            | Self::ViewshedTint
            | Self::ViewshedVolume
            | Self::Edl
            | Self::SplatsCompose
            | Self::HeatBlur
            | Self::DepthCopy
            | Self::Eye { .. }
            | Self::HeatLay
            | Self::Panorama
            | Self::Projector
            | Self::RasterMask { part: MaskPart::Cover }
            | Self::ComposePage => Vertices {
                buffers: &[],
                topology: Topology::Triangles,
                front: Winding::Counterclockwise,
                cull: false,
            },
            // Its far side culled
            Self::Globe | Self::Caps => Vertices {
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
            // A vector style's fills and a fill layer's into the frame, and into a composed page of the ground
            // (`draping`: the same step from the page's view)
            (Self::TileFills { under: true }, Pass::Offscreen) => &UNDER_FILLS,
            (Self::TileFills { .. } | Self::Fills, Pass::Color | Pass::Offscreen) => &FLAT_FILLS,
            // Its lines the same
            (Self::TileLines { translucent: false }, Pass::Color | Pass::Offscreen) => &LINES,
            (Self::TileLines { translucent: true }, Pass::Color | Pass::Offscreen) => &TRANSLUCENT_LINES,
            (Self::TileLines { .. } | Self::TilePickedLines, Pass::Pick) => &PICK_LINES,
            (Self::TileGlow, Pass::Lights) => &GLOW,
            (Self::TileCircles | Self::Circles, Pass::Color) => &CIRCLES,
            (Self::Lines { translucent, lifted }, _) => line_steps((translucent, lifted), pass),
            (Self::TileFills { .. } | Self::Fills, Pass::Pick) => &FILL_IDS,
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
            (Self::TileCircles | Self::Circles, Pass::Pick) => &PICK_CIRCLES,
            (Self::Ground { lifted: false }, Pass::Color) => &FLAT_GROUND,
            (Self::Ground { lifted: true }, Pass::Color) => &LIFTED_GROUND,
            (Self::Ground { lifted: true }, Pass::Depth) => &GROUND_DEPTH,
            (Self::Ground { lifted: true }, Pass::Pick) => &GROUND_PICK,
            (
                Self::Space
                | Self::Atmosphere
                | Self::Globe
                | Self::Caps
                | Self::Shade
                | Self::ViewshedCompare
                | Self::ViewshedTint
                | Self::ViewshedVolume
                | Self::Edl
                | Self::Splats
                | Self::SplatsAlone
                | Self::SplatsCompose
                | Self::NetworkHeat
                | Self::HeatBlur
                | Self::DepthCopy
                | Self::Eye { .. }
                | Self::EyeRays { .. }
                | Self::HeatLay
                | Self::Panorama
                | Self::Projector
                | Self::Quad
                | Self::Outline { .. }
                | Self::RasterMask { .. }
                | Self::RasterReprojection
                | Self::ComposePage,
                _,
            ) => screen_steps(self, pass),
            (
                Self::TileFills { .. }
                | Self::TileLines { .. }
                | Self::TilePickedLines
                | Self::TileGlow
                | Self::TileCircles
                | Self::Ground { .. }
                | Self::Circles
                | Self::Fills
                | Self::Volumes
                | Self::Network { .. }
                | Self::Flow
                | Self::Symbols { .. }
                | Self::TilePoints
                | Self::Points { .. },
                _,
            )
            // In the passes it takes no part in, nothing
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
        (Material::Caps, Pass::Color) => &CAPS,
        (Material::Shade, Pass::Color) => &SHADE,
        (Material::Edl, Pass::Color) => &EDL,
        (Material::Splats, Pass::Color) => &SPLAT_STEPS,
        (Material::SplatsAlone, Pass::Offscreen) => &SPLATS_ALONE,
        (Material::SplatsCompose, Pass::Color) => &SPLATS_LAID,
        (Material::NetworkHeat, Pass::Offscreen) => &NETWORK_HEAT,
        (Material::HeatBlur, Pass::Offscreen) => &HEAT_BLUR,
        (Material::DepthCopy, Pass::Offscreen) => &DEPTH_COPY,
        (Material::Eye { .. }, Pass::Offscreen) => &EYE,
        (Material::EyeRays { .. }, Pass::Offscreen) => &EYE_RAYS,
        (Material::ViewshedCompare, Pass::Offscreen) => &VIEWSHED_COMPARE,
        (Material::ViewshedTint, Pass::Color) => &VIEWSHED_TINT,
        (Material::ViewshedVolume, Pass::Color) => &VIEWSHED_VOLUME,
        (Material::Panorama, Pass::Color) => &PANORAMA,
        (Material::Projector, Pass::Color) => &PROJECTOR,
        (Material::Quad, Pass::Color) => &QUAD,
        (Material::Outline { faint: true }, Pass::Color) => &OUTLINE_BEHIND,
        (Material::Outline { faint: false }, Pass::Color) => &OUTLINE,
        (Material::HeatLay, Pass::Color) => &HEAT_LAY,
        (Material::RasterMask { part: MaskPart::Rings }, Pass::Offscreen) => &MASK_RINGS,
        (Material::RasterMask { part: MaskPart::Box }, Pass::Offscreen) => &MASK_BOX,
        (Material::RasterMask { part: MaskPart::Cover }, Pass::Offscreen) => &MASK_COVER,
        (Material::RasterReprojection, Pass::Offscreen) => &REPROJECTION,
        (Material::ComposePage, Pass::Offscreen) => &COMPOSE_PAGE,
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
            Material::TileFills { under: false },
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
            Material::Outline { faint: false },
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

    /// What a vertex entry point reads (each attribute's location, whether it is an integer, its numbers), by the WGSL
    fn read_by(module: &naga::Module, entry: &str) -> Vec<(u32, bool, u32)> {
        let entry = module
            .entry_points
            .iter()
            .find(|e| e.name == entry && e.stage == naga::ShaderStage::Vertex)
            .expect("the step's vertex entry point");
        let kind = |ty: naga::Handle<naga::Type>| match module.types[ty].inner {
            naga::TypeInner::Scalar(scalar) => (scalar.kind != naga::ScalarKind::Float, 1),
            naga::TypeInner::Vector { size, scalar } => (scalar.kind != naga::ScalarKind::Float, size as u32),
            ref other => panic!("an attribute of type {other:?}"),
        };
        let mut read = Vec::new();
        let mut take = |binding: Option<&naga::Binding>, ty| {
            if let Some(naga::Binding::Location { location, .. }) = binding {
                let (integer, numbers) = kind(ty);

                read.push((*location, integer, numbers));
            }
        };

        for argument in &entry.function.arguments {
            if let naga::TypeInner::Struct { members, .. } = &module.types[argument.ty].inner {
                for member in members {
                    take(member.binding.as_ref(), member.ty);
                }
            } else {
                take(argument.binding.as_ref(), argument.ty);
            }
        }

        read
    }

    #[test]
    #[expect(clippy::too_many_lines, reason = "every material listed, a line or a few each")]
    fn each_attribute_a_module_reads_is_given_by_its_materials_buffers() {
        let models = [ModelVertices::Plain, ModelVertices::Featured, ModelVertices::Skinned].map(|vertices| {
            [false, true].map(|textured| Material::Models {
                vertices,
                textured,
                glass: false,
                part: ModelPart::Seen,
            })
        });
        let parts = [ModelPart::Seen, ModelPart::Lit, ModelPart::Picked, ModelPart::Shadow];
        let tiles = parts.map(|part| {
            [(false, false), (true, false), (false, true), (true, true)].map(|(featured, textured)| Material::Tiles3d {
                featured,
                textured,
                part,
            })
        });
        let blocks = [Blocks::Batches, Blocks::Tiles].map(|source| Material::Blocks {
            translucent: false,
            source,
        });
        let lines = [false, true].map(|lifted| Material::Lines {
            translucent: false,
            lifted,
        });
        let masks = [MaskPart::Rings, MaskPart::Box, MaskPart::Cover].map(|part| Material::RasterMask { part });
        let others = [
            Material::TileFills { under: false },
            Material::TileLines { translucent: false },
            Material::TilePickedLines,
            Material::TileGlow,
            Material::TileCircles,
            Material::Ground { lifted: false },
            Material::Ground { lifted: true },
            Material::Space,
            Material::Atmosphere,
            Material::Globe,
            Material::Caps,
            Material::Shade,
            Material::Circles,
            Material::TilePoints,
            Material::Points { lit: false },
            Material::Points { lit: true },
            Material::Edl,
            Material::Splats,
            Material::SplatsAlone,
            Material::SplatsCompose,
            Material::NetworkHeat,
            Material::HeatBlur,
            Material::HeatLay,
            Material::DepthCopy,
            Material::ViewshedCompare,
            Material::ViewshedTint,
            Material::ViewshedVolume,
            Material::Panorama,
            Material::Projector,
            Material::Quad,
            Material::Outline { faint: false },
            Material::RasterReprojection,
            Material::ComposePage,
            Material::Symbols { tested: true },
            Material::Flow,
            Material::Network { halo: false },
            Material::Network { halo: true },
            Material::Volumes,
            Material::Fills,
        ];
        let materials = models
            .into_iter()
            .flatten()
            .chain(tiles.into_iter().flatten())
            .chain(blocks)
            .chain(lines)
            .chain(masks)
            .chain(others);

        for material in materials {
            let source = material.shader().source();
            let module = naga::front::wgsl::parse_str(&source).unwrap_or_else(|e| panic!("{material:?}: {e}"));
            let given: Vec<Attribute> = material
                .vertices()
                .buffers
                .iter()
                .flat_map(|buffer| buffer.attributes.iter().copied())
                .collect();

            for pass in [Pass::Color, Pass::Depth, Pass::Lights, Pass::Pick, Pass::Offscreen] {
                for step in material.steps(pass) {
                    for (location, integer, numbers) in read_by(&module, step.vertex) {
                        let attribute = given
                            .iter()
                            .find(|a| a.location == location)
                            .unwrap_or_else(|| panic!("{material:?}, {}: nothing at location {location}", step.vertex));
                        let (is_integer, held) = match attribute.format {
                            Format::Float32 => (false, 1),
                            Format::Float32x2 | Format::Unorm16x2 | Format::Float16x2 => (false, 2),
                            Format::Float32x3 => (false, 3),
                            Format::Float32x4 | Format::Unorm16x4 | Format::Unorm8x4 => (false, 4),
                            Format::Uint32 => (true, 1),
                            Format::Uint32x2 | Format::Uint16x2 => (true, 2),
                            Format::Uint16x4 => (true, 4),
                        };

                        // Fewer numbers read than given is allowed, more would read the format's defaults
                        assert_eq!(
                            is_integer, integer,
                            "{material:?}, {}: location {location}",
                            step.vertex
                        );
                        assert!(
                            numbers <= held,
                            "{material:?}, {}: location {location} reads {numbers} numbers of {held}",
                            step.vertex
                        );
                    }
                }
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
            Material::TileFills { under: false },
            Material::TileLines { translucent: true },
            Material::TileGlow,
            Material::TileCircles,
            Material::Ground { lifted: false },
            Material::Ground { lifted: true },
            Material::Space,
            Material::Atmosphere,
            Material::Globe,
            Material::Caps,
            Material::Shade,
            Material::Circles,
            Material::Lines {
                translucent: true,
                lifted: true,
            },
            Material::Fills,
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
                part: ModelPart::Picked,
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
                part: ModelPart::Picked,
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
            Material::NetworkHeat,
            Material::HeatBlur,
            Material::HeatLay,
            Material::DepthCopy,
            Material::Eye {
                format: EyeLayer::Rgba8,
            },
            Material::EyeRays {
                format: EyeLayer::Bgra8,
            },
            Material::ViewshedCompare,
            Material::ViewshedTint,
            Material::ViewshedVolume,
            Material::Panorama,
            Material::Projector,
            Material::Quad,
            Material::RasterMask { part: MaskPart::Rings },
            Material::RasterMask { part: MaskPart::Box },
            Material::RasterMask { part: MaskPart::Cover },
            Material::RasterReprojection,
            Material::ComposePage,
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
