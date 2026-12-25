//! A pipeline by its interface, as every backend makes it (#538): the layout of its vertices, and each step it is drawn
//! in (the module's entry points, the depth test and write, the stencil, the colors written and how they blend). A
//! backend makes its pipelines from this and the WGSL alone (`wgpu::pipeline`, `metal::pipeline`).
//!
//! Systems level: it knows neither the layers nor their materials, nor the frame's passes. Which material is drawn
//! with which vertices and steps in which pass is the renderer's (`isard-graphic-engine::renderer`; today
//! `crates/technique/graphic-engine/src/renderer/material.rs`).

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
    /// An instance: each drawn as the same vertices (a span's, or a mesh's at the buffer before),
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
    /// Under what is drawn, where it leaves room (`src·(1 − dst.a) + dst`, both), for opaque colors: a background
    /// behind what a page holds already
    Under,
    /// Multiplied into what is drawn, its alpha kept (`src·dst`, alpha `dst`): the shadows and the night
    Multiply,
    /// Its alpha written, the target's colors kept (color `dst`, alpha `src`): a raster mask clearing a tile's texels,
    /// their colors left for the filtering at the cut
    Transparent,
    /// The larger of what is drawn and of what was, channel by channel (`max(src, dst)`, alpha too): a viewshed's
    /// observers accumulated, a pixel seen as soon as one of them sees it
    Max,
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
    /// (the draw's stencil reference: 255 for the selected tiles, a stand-in parent's depth + 1) is at least what the stencil
    /// holds, which it then holds; the stencil cleared before the layer, its values left after it
    Level,
    /// Over the finest level drawn (`Level`'s test), leaving the stencil as it is: a 3D tile's points
    Leveled,
    /// Each pixel drawn once in the run: drawn where the stencil is not the run's reference, which it then holds (the
    /// backend gives each run of such a step a reference of its own): a translucent line's joins and pieces blended
    /// once
    Once,
    /// The draw's stencil reference written where it is drawn: a vector tile's box's faces in front of the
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

/// Clears a pass's stencil without ending it (`encode::RenderPass::clear_stencil`, where the backend draws it): a
/// triangle over the target, its color left as it is
pub const STENCIL_CLEAR: &str = "@vertex fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
  return vec4<f32>(f32((i << 1u) & 2u) * 2.0 - 1.0, f32(i & 2u) * 2.0 - 1.0, 0.0, 1.0);
}
@fragment fn fragment() -> @location(0) vec4<f32> { return vec4<f32>(0.0); }";

/// The stencil's bit a raster mask's polygon's rings count in (`Stencil::MaskCount`)
pub const MASK_COUNT: u8 = 0x01;
/// The stencil's bit of a raster mask's polygons joined (`Stencil::MaskJoin`)
pub const MASK_KEPT: u8 = 0x80;
