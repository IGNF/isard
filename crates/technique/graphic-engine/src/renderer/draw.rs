//! A frame's draw list: what a layer draws, with which material, in which of the frame's passes, said in plain types
//! (handles of the GPU's memory, ranges, no GPU object: `isard_rhi::memory`). The layer makes its list when it prepares
//! the frame; a backend (`isard-wgpu`'s `render::draw`, `isard-metal`'s `draw`) encodes it into each pass the list
//! takes part in, with the pipelines of its materials (`material`) and the GPU objects its handles name. The passes
//! and what each reads and writes: `graph`.
//!
//! The materials are specialised, one per kind of geometry (`Material`), each keeping its own vertices, uniforms and
//! shader: nothing is converted to a generic format on the way, so that a draw through the list costs what the layer's
//! own encoding cost.

use super::{custom, graph, material};
use isard_rhi::memory::{self, Group, Handle};
use isard_rhi::pipeline;
use std::ops::Range;

/// Handles of the picking pass (24 bits): a layer's features numbered under it
pub const PICK_ID_MAX: u32 = 1 << 24;

/// The passes a layer's draws take part in (`graph`: the nodes of the frame each is drawn in)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pass {
    /// The frame's colors and depth
    Color,
    /// A scene's depth, no color: the sun's map (its shadows), the camera's (what is under a point, the labels behind
    /// the buildings), a viewshed's cube, a projector's
    Depth,
    /// The lights at night, added over the frame once the night has darkened it
    Lights,
    /// Picking: each feature in the color of its number; the features' ids the effects read
    Pick,
    /// A layer's draws into targets of its own before the frame (`Resources::offscreen`: two colors and a depth,
    /// `OFFSCREEN`), which its draws in the frame then read: a point cloud's points lit by Eye-Dome Lighting
    Offscreen,
}

/// The targets a layer draws into off the frame (`Pass::Offscreen`), every such layer's: two colors (RGBA8: its colors,
/// its depth packed), `TargetFormat::Packed` both, and a depth, `TargetFormat::DepthAlone`; single sampled, cleared. A
/// material may draw into others (`Material::offscreen`: the splats' one color, a fill layer's numbers, no depth)
pub const OFFSCREEN: (usize, memory::TargetFormat) = (2, memory::TargetFormat::DepthAlone);

impl Pass {
    /// Its bit in `Passes`
    const fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// A set of passes
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Passes(u8);

impl Passes {
    /// None: a layer not drawn this frame
    pub const NONE: Self = Self(0);

    /// These passes and `pass`
    #[must_use]
    pub const fn with(self, pass: Pass) -> Self {
        Self(self.0 | pass.bit())
    }

    /// Whether `pass` is one of them
    #[must_use]
    pub const fn has(self, pass: Pass) -> bool {
        self.0 & pass.bit() != 0
    }
}

/// How a draw looks: its vertices, uniforms and shader, specialised per kind of geometry. The backend has a pipeline
/// (or a few, in turn) per material, pass and variant
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Material {
    /// A material an application describes at run time (a shader layer's: its WGSL, its attributes, how it is drawn),
    /// interned once (`custom::intern`)
    Custom(custom::CustomId),
    /// Blocks raised from polygons (`city::extrusion::Block`): lit by the side they face, their windows, colored by their
    /// feature, its value through a ramp or a network's values
    Blocks {
        /// Translucent: their depth drawn first, then their colors where that depth is, so that each pixel shows its
        /// nearest face only
        translucent: bool,
        /// Whose blocks they are: a pipeline each
        source: Blocks,
    },
    /// A vector style's polygons on the ground (`scene::shapes::Vertex`, through its indices): flat, or over the relief
    /// a shadow volume (`volume`: its prisms counted in the stencil, then the ground colored where they are)
    TileFills {
        /// Over the relief
        volume: bool,
    },
    /// A vector style's lines (`cartography::vector_tiles::TilePiece` instances, bent along the relief), or a fill
    /// sublayer's outlines; `translucent`, each pixel blended once
    TileLines {
        /// Blended once a pixel
        translucent: bool,
    },
    /// A lit street's glow at night (its lines' pieces, added in the lights' pass)
    TileGlow,
    /// A vector style's circles (`renderer::material::Point` instances), facing the screen
    TileCircles,
    /// The ground: a group of raster layers over the tiles of the finest (instances of the grid, `scene::tile_grid`),
    /// each tile reading one page (the layer's own, or the group's composed: `draping`), over the plane, the globe or
    /// the relief (`lifted`: its depth written, and drawn into a scene's and the picking pass's)
    Ground {
        /// In relief
        lifted: bool,
    },
    /// Space behind the globe: its sky, stars fixed to the body and the halo round its silhouette
    Space,
    /// The sky over the plane, its horizon and fog (`MapLibre`'s `setSky`)
    Atmosphere,
    /// The globe's plain sphere under the tiles (instances of the grid, a patch of the sphere each)
    Globe,
    /// The sun's shadows and the night: over the screen, each pixel put back in the local frame from the camera's
    /// depth and darkened where the sun's map holds something nearer the sun, the night tinting all of it
    Shade,
    /// A circle layer's points (`renderer::material::Point` instances), as discs with a stroke facing the screen or lying on
    /// the ground
    Circles,
    /// A line layer's pieces (`scene::pieces::Piece` instances), a strip each built on screen with its round caps and
    /// joins, its dashes; `lifted`, in space (the heights of their ends a second buffer of instances); `translucent`,
    /// each pixel blended once
    Lines {
        /// Blended once a pixel
        translucent: bool,
        /// In space
        lifted: bool,
    },
    /// A 3D tile's mesh (quantized vertices about the tile's anchor, `meshes::vertices::Quantization`; indexed),
    /// over the finest level drawn at each pixel (`Stencil::Level`, the draw's reference): with its features or
    /// not, textured or not (`TEXTURED`), and the part of its draws (the frame, its windows lit at night, the picking
    /// pass, a scene's depth)
    Tiles3d {
        /// Its vertices' features
        featured: bool,
        /// Textured
        textured: bool,
        /// Its draws' part
        part: material::ModelPart,
    },
    /// A 3D tile's points (`meshes::vertices::points` instances), facing the screen, over the finest level
    TilePoints,
    /// A point cloud's node's points (`meshes::vertices::points` instances), facing the screen, opaque: sized in pixels or by
    /// their level's spacing, square or round, colored by their RGB, class, altitude or intensity; drawn in the frame,
    /// or `lit` into the layer's targets (`Pass::Offscreen`: their colors and depth, which `Edl` lays over the frame),
    /// and the picking pass (each point its handle; `points`)
    Points {
        /// Lit by Eye-Dome Lighting: drawn off the frame
        lit: bool,
    },
    /// A layer's lit draws laid over the frame from its targets (`Pass::Offscreen`'s), shaded by Eye-Dome Lighting
    /// (each pixel by the depths of its neighbours; `edl`), their depth written: over the screen, its group from 0
    Edl,
    /// A 3D tile's Gaussian splats, projected by compute (`compute::Kernel::SplatsProject`) back to front: a quad an
    /// instance, blended over the finest level
    Splats,
    /// A network's halo as a heat map (`Material::Network`'s pieces): its lines added thin off the frame into the
    /// layer's heat map (`TargetFormat::Heat`), as weights
    NetworkHeat,
    /// The heat map blurred off the frame into its other target, across or down by its uniforms (`Bindings::Heat`):
    /// over the screen
    HeatBlur,
    /// The heat map laid over the frame (its mean color, an opacity growing with its weight): over the screen
    HeatLay,
    /// The camera's depth of the solid scene copied off the frame into a smaller target, one pixel in a step each way
    /// (`Bindings::DepthCopy`), read back for what is under a screen point: over the screen
    DepthCopy,
    /// A viewshed's observer compared with the camera's depth of the solid scene, off the frame into the observers'
    /// accumulation, the larger kept (`viewshed`, `Bindings::Own`: the observer's slot, the camera's depth, its cube
    /// of depths): over the screen
    ViewshedCompare,
    /// A viewshed's tint multiplied into the frame from the observers' accumulation (`viewshed`, `Bindings::Own`): a
    /// filter over the screen
    ViewshedTint,
    /// A viewshed's coverage volume laid over the frame as a haze, after its tint (`viewshed`, `Bindings::Own`): a
    /// filter over the screen
    ViewshedVolume,
    /// A panorama's images laid over the frame where they see the solid scene, from the camera's depth of it
    /// (`projections::panorama`, `Bindings::Projected`): over the screen
    Panorama,
    /// A projector's image laid over the frame where it sees the solid scene (`projections::projectors`,
    /// `Bindings::Projected`): over the screen
    Projector,
    /// An image laid on four corners in space, behind what stands before it (`projections::quads`,
    /// `Bindings::Projected` after the view's)
    Quad,
    /// A band of an outline in space, a few pixels wide on screen (`outlines`, `Bindings::Own`): a line of sight's.
    /// Drawn twice over the frame's depth
    Outline {
        /// Where the scene hides it, faint; else where nothing does, solid
        faint: bool,
    },
    /// A raster mask cutting a tile in its pool's slot, off the frame (`material::MaskPart`): its polygons counted and
    /// joined in the stencil, then the texels it leaves out cleared; once a tile, as it is copied in
    RasterMask {
        /// Its rings, their box, or the slot's cover
        part: material::MaskPart,
    },
    /// A raster tile of another grid drawn into its pool's slot, off the frame, from the mosaic of its source images
    /// (`Bindings::Own`: the mosaic at binding 1): the mesh of its plan, each point at its place in the slot and in the
    /// mosaic; once a tile, as it arrives
    RasterReprojection,
    /// A raster layer drawn into a page of the ground composed off the frame (`draping`): its tile fading in over its
    /// stand-in, its saturation and opacity, over the layers before it; over the page
    ComposePage,
    /// A vector layer's ground under each pixel over the relief, off the frame into its image of the canvas's size
    /// (`TargetFormat::GroundPoints`), its depth written: over the screen
    VectorGround,
    /// A vector tile's box drawing its pixels' colors over the relief off the frame, into its varied fill sublayer's
    /// layer of the pixels' colors (`TargetFormat::Colors`): its part (`material::PixelPart`)
    VectorPixels {
        /// Marking its pixels, coloring them, or the box holding the eye
        part: material::PixelPart,
    },
    /// A fill layer's feature under each pixel over the relief, off the frame (`Pass::Offscreen`) into the layer's image
    /// at the canvas's size (`TargetFormat::Ids`) its draws over the relief then read: over the screen
    FillFeatures,
    /// The parts each piece of lines is drawn in over the relief, off the frame (`Pass::Offscreen`) into a target of a
    /// number a texel (`TargetFormat::Ids`, `renderer::parts`): a line layer's pieces, or a vector tile's (`tiles`)
    LineParts {
        /// A vector tile's pieces (`Shader::VectorLines`), else a line layer's
        tiles: bool,
    },
    /// The same off the frame (`Pass::Offscreen`), into the layer's own target at the frame's size, single-sampled (in
    /// the frame's pass, its samples blended each of their pixels again), hidden where the scene's depth is nearer
    SplatsAlone,
    /// The splats drawn off the frame laid over it (`SplatsAlone`'s target): over the screen, its group from 0
    SplatsCompose,
    /// A model's primitive (`Mesh`: its vertices, the instances, its features or skin; indexed), at every instance:
    /// textured or not (`TEXTURED`), glass (its color's alpha under 1) or not, and the part of its draws: those the
    /// camera can show in the frame, the same lit at night, all in the picking pass (their index the instance's), those
    /// the camera or the sun can show in a scene's depth
    Models {
        /// Its vertices' buffers
        vertices: material::ModelVertices,
        /// Textured
        textured: bool,
        /// Translucent
        glass: bool,
        /// Its draws' part
        part: material::ModelPart,
    },
    /// A symbol layer's glyphs and icons (`isard-layers`' `labels::placement::Quad` instances), facing the screen; `tested`, against
    /// the depth (in relief, or hidden by the buildings without the scene's depth)
    Symbols {
        /// Tested against the depth
        tested: bool,
    },
    /// A flow's trails (`scene::flow`, `renderer::flow`): a segment an instance, its ends read from the ring of trails, no vertex
    /// buffer
    Flow,
    /// A network's pieces (`scene::pieces::Piece` instances, as a line layer's), colored by the values of their edges'
    /// nodes; `halo`, its halo drawn directly, wide and faint, before its lines (in relief, or where the backend draws
    /// no heat map)
    Network {
        /// Its halo
        halo: bool,
    },
    /// A volume layer's prisms (the city volumes' `VolumeVertex`, indexed): stood between their features' floors and
    /// ceilings, translucent, hidden by what stands before them
    Volumes,
    /// A fill layer's triangles (`scene::shapes::Vertex`, indexed): on flat ground as they are; over the relief
    /// (`volume`) a shadow volume, its prisms' faces counted behind the ground then the ground colored where they
    /// count; `varied`, each pixel's color from its feature read where it lies (a backend's pass before the frame's)
    Fills {
        /// Over the relief
        volume: bool,
        /// Each pixel's feature read
        varied: bool,
    },
}

/// Whose blocks a `Material::Blocks` draws: each its own shader and groups, so its own pipelines
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocks {
    /// An extrusion layer's batches: colored by their own values, or by a linked network's (the shader tells them
    /// apart by a batch's uniforms, in one pipeline)
    Batches,
    /// A vector style's tiles: their landmarks and patterns read from the tile's styles and the icon atlas, a
    /// sublayer's uniforms bound at its offset
    Tiles,
}

impl Material {
    /// The passes it can be drawn in
    #[must_use]
    pub fn passes(self) -> Passes {
        match self {
            Self::Custom(id) => custom::get(id).passes,
            Self::Blocks { .. } => Passes::NONE
                .with(Pass::Color)
                .with(Pass::Depth)
                .with(Pass::Lights)
                .with(Pass::Pick),
            // A fill layer's features' ids the effects read: over the relief from each pixel's feature only
            Self::TileFills { volume: true }
            | Self::Fills {
                volume: true,
                varied: false,
            }
            | Self::Network { halo: true }
            | Self::Flow
            | Self::Symbols { .. }
            | Self::Models {
                part: material::ModelPart::Seen,
                ..
            }
            | Self::Tiles3d {
                part: material::ModelPart::Seen,
                ..
            }
            | Self::TilePoints
            | Self::Splats
            | Self::Ground { lifted: false }
            | Self::Space
            | Self::Atmosphere
            | Self::Globe
            | Self::Shade
            | Self::ViewshedTint
            | Self::ViewshedVolume
            | Self::Edl
            | Self::SplatsCompose
            | Self::Panorama
            | Self::Projector
            | Self::Quad
            | Self::Outline { .. }
            | Self::HeatLay => Passes::NONE.with(Pass::Color),
            Self::SplatsAlone
            | Self::FillFeatures
            | Self::LineParts { .. }
            | Self::NetworkHeat
            | Self::HeatBlur
            | Self::DepthCopy
            | Self::ViewshedCompare
            | Self::VectorGround
            | Self::VectorPixels { .. }
            | Self::RasterMask { .. }
            | Self::RasterReprojection
            | Self::ComposePage => Passes::NONE.with(Pass::Offscreen),
            // Into the frame, and into the ground's composed pages over the relief (`draping`)
            Self::TileFills { volume: false } | Self::TileLines { .. } => {
                Passes::NONE.with(Pass::Color).with(Pass::Pick).with(Pass::Offscreen)
            }
            Self::TileCircles
            | Self::Circles
            | Self::Lines { .. }
            | Self::Fills { .. }
            | Self::Volumes
            | Self::Network { halo: false }
            | Self::Points { lit: false } => Passes::NONE.with(Pass::Color).with(Pass::Pick),
            Self::Points { lit: true } => Passes::NONE.with(Pass::Offscreen).with(Pass::Pick),
            Self::TileGlow
            | Self::Models {
                part: material::ModelPart::Lit,
                ..
            }
            | Self::Tiles3d {
                part: material::ModelPart::Lit,
                ..
            } => Passes::NONE.with(Pass::Lights),
            Self::Models {
                part: material::ModelPart::All,
                ..
            }
            | Self::Tiles3d {
                part: material::ModelPart::All,
                ..
            } => Passes::NONE.with(Pass::Pick),
            Self::Models {
                part: material::ModelPart::Shadow,
                ..
            }
            | Self::Tiles3d {
                part: material::ModelPart::Shadow,
                ..
            } => Passes::NONE.with(Pass::Depth),
            Self::Ground { lifted: true } => Passes::NONE.with(Pass::Color).with(Pass::Depth).with(Pass::Pick),
        }
    }

    /// The overrides its module takes for it (`override` in its WGSL): a model's `TEXTURED`
    #[must_use]
    pub const fn constants(self) -> &'static [(&'static str, f64)] {
        match self {
            Self::Models { textured: true, .. } | Self::Tiles3d { textured: true, .. } => &[("TEXTURED", 1.0)],
            Self::Models { textured: false, .. }
            | Self::Tiles3d { textured: false, .. }
            | Self::TilePoints
            | Self::Splats
            | Self::SplatsAlone => &[("TEXTURED", 0.0)],
            _ => &[],
        }
    }

    /// Whether its vertices are instances alone (its buffers' every step an instance), or none (a triangle over the
    /// screen): its draws' spans are of instances, no indices
    #[must_use]
    pub fn instanced(self) -> bool {
        let buffers = self.vertices().buffers;
        let mut k = 0;

        while k < buffers.len() {
            if !matches!(buffers[k].rate, pipeline::Rate::Instance) {
                return false;
            }
            k += 1;
        }

        true
    }
}

/// A span of a draw: of its mesh's indices, or of its instances (an instanced material), each drawn as the vertices
/// `vertices`. A backend binds the instances from `first` (a slice of their buffer)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    /// The first index or instance
    pub first: u32,
    /// Its end
    pub end: u32,
    /// An instance's vertices (first, end); (0, 0) for indices
    pub vertices: (u32, u32),
}

impl Span {
    /// Indices `first..end`
    #[must_use]
    pub const fn indices((first, end): (u32, u32)) -> Self {
        Self {
            first,
            end,
            vertices: (0, 0),
        }
    }

    /// Instances `first..end`, each drawn as the vertices `vertices`
    #[must_use]
    pub const fn instances((first, end): (u32, u32), vertices: (u32, u32)) -> Self {
        Self { first, end, vertices }
    }
}

/// A draw's mesh in the GPU's memory: its vertices (or instances), its indices (u32) unless it is instanced
#[derive(Clone, Copy, Debug)]
pub struct Mesh<'a> {
    /// Its vertices, or instances; none for a material without buffers (a triangle over the screen)
    pub vertices: Option<&'a memory::Buffer>,
    /// Its indices
    pub indices: Option<&'a memory::Buffer>,
    /// Its material's second buffer: over a mesh of indices, its instances (the ground's tiles over its grid) bound from
    /// the draw's first (`Draw::instances`: a slice of the buffer); of a material of instances alone
    /// (a line's pieces in space, their heights), bound from each span's first as the first buffer
    pub instances: Option<&'a memory::Buffer>,
    /// Its material's last buffer, of vertices, bound whole: a model's features or skin (its third), a 3D tile's
    /// features (its second)
    pub more: Option<&'a memory::Buffer>,
    /// Its indices are 16 bits (u16), else 32
    pub short: bool,
}

/// One draw: a mesh, the bindings of its material, spans of the mesh's indices or instances, its instances
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Draw {
    /// How it looks
    pub material: Material,
    /// Its vertices and indices
    pub mesh: Handle,
    /// Its material's bindings (uniforms, tables, textures)
    pub bindings: Handle,
    /// Its spans: `DrawList::spans[first..end]`
    spans: (u32, u32),
    /// Its instances (first, end), an indexed material's
    pub instances: (u32, u32),
    /// Its stencil reference, for a material's `Stencil::Level` steps (a 3D tile's level)
    pub reference: u8,
    /// The split of its list it belongs to (`DrawList::split`): draws of different splits never share a run
    pub split: u16,
}

/// A layer's draws for a frame, and the passes it takes part in. Cleared and filled again each frame, its memory kept
#[derive(Clone, Debug, Default)]
pub struct DrawList {
    /// The passes it takes part in this frame (`Passes::NONE`: not drawn)
    pub passes: Passes,
    draws: Vec<Draw>,
    /// The stencil reference of the draws pushed from now on (`set_reference`)
    reference: u8,
    /// The split of the draws pushed from now on (`split`)
    split: u16,
    /// The draws' spans, one after the other
    spans: Vec<Span>,
}

impl DrawList {
    /// Empties it, its memory kept, and says it takes part in `passes` this frame
    pub fn clear(&mut self, passes: Passes) {
        self.passes = passes;
        self.draws.clear();
        self.spans.clear();
        self.reference = 0;
        self.split = 0;
    }

    /// The stencil reference of the draws pushed from now on (`Stencil::Level`: a 3D tile's level)
    pub fn set_reference(&mut self, reference: u8) {
        self.reference = reference;
    }

    /// The draws pushed from now on in runs of their own, never with those before though of the same material: a
    /// vector layer's sublayers and their parts, each its stencil prepared anew (a fill's count cleared, a translucent
    /// line's reference its own)
    pub fn split(&mut self) {
        self.split = self.split.wrapping_add(1);
    }

    /// Adds a draw of `material`: the ranges of `mesh`'s indices given (first, end), with `bindings`, one instance
    /// (none when no range is given)
    pub fn push(&mut self, material: Material, handles: (Handle, Handle), ranges: &[(u32, u32)]) {
        self.push_spans(material, handles, ranges.iter().copied().map(Span::indices));
    }

    /// Adds a draw of `material`: the mesh's `indices` drawn as `instances` (first, end) of its second buffer (the
    /// ground's tiles over its grid); none when either is empty
    pub fn push_instanced(
        &mut self,
        material: Material,
        handles: (Handle, Handle),
        indices: (u32, u32),
        instances: (u32, u32),
    ) {
        if instances.1 <= instances.0 || indices.1 <= indices.0 {
            return;
        }

        let first = self.spans.len() as u32;

        self.spans.push(Span::indices(indices));
        self.draws.push(Draw {
            material,
            mesh: handles.0,
            bindings: handles.1,
            spans: (first, first + 1),
            instances,
            reference: self.reference,
            split: self.split,
        });
    }

    /// Adds a draw of `material` of the spans given (an instanced material's: `Span::instances`), the empty ones left
    /// out (none when all are)
    pub fn push_spans(
        &mut self,
        material: Material,
        (mesh, bindings): (Handle, Handle),
        spans: impl IntoIterator<Item = Span>,
    ) {
        let first = self.spans.len() as u32;

        self.spans.extend(spans.into_iter().filter(|s| s.end > s.first));
        if self.spans.len() as u32 == first {
            return;
        }
        self.draws.push(Draw {
            material,
            mesh,
            bindings,
            spans: (first, self.spans.len() as u32),
            instances: (0, 1),
            reference: self.reference,
            split: self.split,
        });
    }

    /// Its draws, in their order
    #[must_use]
    pub fn draws(&self) -> &[Draw] {
        &self.draws
    }

    /// The draws pushed so far: where a part of the list begins or ends (`runs_in`), a layer drawing its parts in
    /// between draws of its own (a vector style's blocks between its fills and lines)
    #[must_use]
    pub fn count(&self) -> usize {
        self.draws.len()
    }

    /// The spans of `draw`, one of its own
    #[must_use]
    pub fn spans(&self, draw: &Draw) -> &[Span] {
        &self.spans[draw.spans.0 as usize..draw.spans.1 as usize]
    }

    /// Whether it draws in `pass` this frame
    #[must_use]
    pub fn draws_in(&self, pass: Pass) -> bool {
        self.passes.has(pass) && !self.draws.is_empty()
    }

    /// Its draws in runs of one material, in their order: what the backend draws with one pipeline set
    pub fn runs(&self) -> impl Iterator<Item = (Material, &[Draw])> {
        self.runs_in(0..self.draws.len())
    }

    /// The same, of the draws of `part` only (none past its end)
    pub fn runs_in(&self, part: Range<usize>) -> impl Iterator<Item = (Material, &[Draw])> {
        let end = part.end.min(self.draws.len());

        self.draws[part.start.min(end)..end]
            .chunk_by(|a, b| a.material == b.material && a.split == b.split)
            .map(|run| (run[0].material, run))
    }
}

/// The groups a draw binds after the view's (groups 1 to 3), by material
#[derive(Clone, Copy, Debug)]
pub enum Bindings<'a> {
    /// An extrusion layer's batch (`Material::Blocks` of `Blocks::Batches`)
    Blocks {
        /// Its anchor over the ground (`overlay`): the relief's page table and pool, the draped raster's
        overlay: Group<'a>,
        /// Its features' tables: their styles, values, visibility and the ramp
        features: Group<'a>,
        /// The batch's own: the linked network's values, the batch's anchors on it
        batch: Group<'a>,
    },
    /// A vector tile's draws (its blocks, fills, lines, glow, circles: `Blocks::Tiles` and the `Tile…` materials)
    Tiles {
        /// The tile's anchor over the ground, as an extrusion batch's
        overlay: Group<'a>,
        /// Its sublayer's slot of the layer's feature uniforms, the tile's styles, values, visibility, ramp and line
        /// table
        features: Group<'a>,
        /// The layer's slot of what the sublayer draws, the icon atlas, the relief's ground depth, the pixels' colors
        sublayer: Group<'a>,
    },
    /// A draw of the ground (`Material::Ground`)
    Ground {
        /// Its slot of the frame's uniforms, the sampler, the pages it reads, the relief's
        ground: Group<'a>,
    },
    /// A circle layer's draw (`Material::Circles`)
    Circles {
        /// Its anchor over the ground (`overlay`), as an extrusion batch's
        overlay: Group<'a>,
        /// Its features' tables: their styles, values, visibility and the ramp
        features: Group<'a>,
        /// The layer's uniforms
        circles: Group<'a>,
    },
    /// A model's primitive's draw (`Material::Models`): its anchor and drape, its own group at 2, its image at 3
    Models {
        /// Its anchor over the ground and the raster draped on it (`overlay`)
        overlay: Group<'a>,
        /// Its slot of the primitives' uniforms (its color, the feature highlighted, its glow), the sampler (the
        /// backend's), the palette of the model's joints (binding 2, a buffer; the backend's still one without)
        primitive: Group<'a>,
        /// Its image (binding 1, no uniforms: `Group::tables`; the backend's white texel without)
        image: Group<'a>,
    },
    /// A 3D tile's draw (`Material::Tiles3d`, `Material::TilePoints`): its own groups from 1
    Tiles3d {
        /// Its slot of the tiles' uniforms (`.at`), the layer's uniforms (binding 1, a buffer), the draped raster's
        /// pool (2; the backend's empty one without), the sampler (3, the backend's)
        layer: Group<'a>,
        /// Its features' colors and its drape's page table (bindings 1 and 2, no uniforms: `Group::tables`; the
        /// backend's transparent texel and empty table without)
        tile: Group<'a>,
        /// Its primitive's image (binding 1, `Group::tables`; the backend's white texel without)
        image: Group<'a>,
    },
    /// A layer's lit draws laid over the frame (`Material::Edl`, its group 0): its uniforms (the view's near and far,
    /// the strength and radius), the lit colors at 1, their depth packed at 2
    Edl {
        /// Its uniforms and the layer's targets
        edl: Group<'a>,
    },
    /// A point cloud's node's draw (`Material::Points`): its slot of the nodes' uniforms (an offset), the look's, its
    /// classes' palette and its ramp (group 1)
    Points {
        /// The nodes' uniforms (its slot the offset), the look's at 1, the palette at 2, the ramp at 3
        points: Group<'a>,
    },
    /// A 3D tile's splats' draw (`Material::Splats`): the tile's groups (as `Tiles3d`'s), their data at 3
    Splats {
        /// Its slot of the tiles' uniforms, the layer's (as `Tiles3d::layer`)
        layer: Group<'a>,
        /// Its features' colors and drape's page table (as `Tiles3d::tile`)
        tile: Group<'a>,
        /// Their data (binding 1, `Group::tables`: a table of `Rgba32Uint` texels, two a splat)
        data: Group<'a>,
    },
    /// A 3D tile's splats drawn off the frame (`Material::SplatsAlone`): the tile's layer group, none at 2 (the module's
    /// group 2 is the tile's, the sort's and the projection's, all taken), the scene's depth at 3
    SplatsAlone {
        /// Its slot of the tiles' uniforms, the layer's (as `Tiles3d::layer`)
        layer: Group<'a>,
        /// The solid scene's depth from the camera in a color, what hides them (binding 2, no uniforms:
        /// `Group::tables`, its second table)
        depth: Group<'a>,
    },
    /// The splats drawn off the frame laid over it (`Material::SplatsCompose`): their target (binding 1, no uniforms:
    /// `Group::tables`), at 0
    SplatsCompose {
        /// The layer's splats' target
        laid: Group<'a>,
    },
    /// A symbol layer's draw (`Material::Symbols`): no features' group, its own at 2, the scene's depth at 3
    Symbols {
        /// Its anchor over the ground (`overlay`)
        overlay: Group<'a>,
        /// Its uniforms, its tables (labels, their states, the curved glyphs, the fades), the glyphs' atlas (an array
        /// of pages), the icons' (the backend's empty ones without), their sampler the backend's
        symbols: Group<'a>,
        /// The solid scene's depth from the camera in a color (binding 1, no uniforms: `Group::tables`; the backend's
        /// empty image without)
        scene: Group<'a>,
    },
    /// A flow's draw (`Material::Flow`): no features' group, its own at 2
    Flow {
        /// Its anchor over the ground (`overlay`)
        overlay: Group<'a>,
        /// Its uniforms (the ring, the counts, the look, the speeds and their colors) and the ring of trails
        flow: Group<'a>,
    },
    /// A network's draw (`Material::Network`): no features' group, its own at 2
    Network {
        /// Its anchor over the ground (`overlay`)
        overlay: Group<'a>,
        /// A pass's uniforms (its slot: the lines' or the halo's), the nodes' values, the edges' nodes, costs and
        /// scales, the ramp (its sampler the backend's)
        network: Group<'a>,
    },
    /// A vector layer's ground under each pixel (`Material::VectorGround`): its uniforms and the relief's ground from the
    /// camera, at 1
    VectorGround {
        /// Its uniforms (binding 0), the relief's ground depth (binding 1)
        points: Group<'a>,
    },
    /// A vector tile's box drawing its pixels' colors (`Material::VectorPixels`): its anchor at 1, its sublayer's slot of
    /// its features at 2, its group of the pass at 3
    VectorPixels {
        /// Its anchor over the ground (`overlay`)
        overlay: Group<'a>,
        /// The tile's features (its sublayer's slot: the offset)
        features: Group<'a>,
        /// Its uniforms, the ground points, its triangles and each square's range of them
        pixels: Group<'a>,
    },
    /// A network's heat map blurred or laid (`Material::HeatBlur`, `Material::HeatLay`): over the screen, its group at 0
    Heat {
        /// The pass's slot of uniforms (binding 0, its offset the slot's), the source map (binding 2; the sampler at 1
        /// the backend's)
        heat: Group<'a>,
    },
    /// The camera's depth copied (`Material::DepthCopy`): over the screen, its group at 0
    DepthCopy {
        /// The step (binding 0: device pixels a pixel of the copy), the camera's depth packed in a color (binding 1)
        copy: Group<'a>,
    },
    /// A volume layer's draw (`Material::Volumes`)
    Volumes {
        /// Its anchor over the ground (`overlay`)
        overlay: Group<'a>,
        /// Its features' tables
        features: Group<'a>,
        /// Its features' floors and ceilings (a table at binding 1, no uniforms: `Group::tables`)
        heights: Group<'a>,
    },
    /// A fill layer's draw (`Material::Fills`)
    Fills {
        /// The layer's uniforms, the relief's ground from the camera (its depth in a color), each pixel's feature,
        /// its squares' prism heights, its triangles and each square's range of them (empty slots: the backend's
        /// empty images)
        fills: Group<'a>,
        /// Its features' tables
        features: Group<'a>,
    },
    /// A line layer's draw (`Material::Lines`)
    Lines {
        /// Its anchor over the ground (`overlay`)
        overlay: Group<'a>,
        /// Its features' tables
        features: Group<'a>,
        /// The layer's uniforms (its dashes, its relief's segments, its caps) and its line table (feature and length
        /// of each line)
        lines: Group<'a>,
    },
    /// A draw binding nothing: a raster mask's
    None,
    /// The shadows' and the night's pass over the screen (`Material::Shade`): its group at 0
    Shade {
        /// Its uniforms, the camera's depth in a color (its sampler the nearest texel's), the sun's map's depth (its
        /// sampler compared): the samplers the backend's
        shade: Group<'a>,
    },
    /// A custom material's draw (`Material::Custom`), its group at 1: the engine's uniforms (`isard`, binding 0), the
    /// layer's own uniforms (binding 1, the group's first object: a buffer), its textures (2 and up: the group's
    /// objects from its second), the samplers (`custom::SAMPLERS`: the backend's)
    Custom {
        /// Its material, whose textures lay its group out
        material: custom::CustomId,
        /// Its group
        group: Group<'a>,
    },
    /// An image projected onto the scene (`Material::Panorama`, `Projector`, `Quad`): its group, after the view's for a
    /// quad
    Projected {
        /// Its uniforms, the depths it reads, its images
        image: Group<'a>,
    },
    /// A draw of a material reading no view, its one group at 0 (`Material::view`): the backdrop's (`Space`,
    /// `Atmosphere`, `Globe`), a layer drawn into a composed page (`ComposePage`)
    Own {
        /// Its uniforms and what else it binds
        group: Group<'a>,
    },
}

impl<'a> Bindings<'a> {
    /// The groups it binds after the view's, in turn (the view's at 0 when its material reads one: `Material::view`)
    #[must_use]
    pub fn groups(&self) -> Vec<Group<'a>> {
        match *self {
            Bindings::Blocks {
                overlay,
                features,
                batch,
            } => vec![overlay, features, batch],
            Bindings::Tiles {
                overlay,
                features,
                sublayer,
            } => vec![overlay, features, sublayer],
            Bindings::Fills { fills, features } => vec![fills, features],
            Bindings::Network { overlay, network } => vec![overlay, network],
            Bindings::Flow { overlay, flow } => vec![overlay, flow],
            Bindings::Symbols {
                overlay,
                symbols,
                scene,
            } => vec![overlay, symbols, scene],
            Bindings::Models {
                overlay,
                primitive,
                image,
            } => vec![overlay, primitive, image],
            Bindings::Tiles3d { layer, tile, image } => vec![layer, tile, image],
            Bindings::Splats { layer, tile, data } => vec![layer, tile, data],
            Bindings::SplatsAlone { layer, depth } => vec![layer, Group::tables(&[]), depth],
            // One group: the splats laid, a heat map's, a custom material's (the engine's uniforms and the layer's own,
            // `isard_graphic_engine::renderer::custom`)
            Bindings::SplatsCompose { laid: group }
            | Bindings::Heat { heat: group }
            | Bindings::DepthCopy { copy: group }
            | Bindings::Projected { image: group }
            | Bindings::Custom { group, .. } => {
                vec![group]
            }
            Bindings::VectorPixels {
                overlay,
                features,
                pixels,
            } => vec![overlay, features, pixels],
            Bindings::Points { points } | Bindings::VectorGround { points } => vec![points],
            Bindings::Edl { edl } => vec![edl],
            Bindings::Volumes {
                overlay,
                features,
                heights,
            } => vec![overlay, features, heights],
            Bindings::Lines {
                overlay,
                features,
                lines,
            } => vec![overlay, features, lines],
            Bindings::Circles {
                overlay,
                features,
                circles,
            } => vec![overlay, features, circles],
            Bindings::Ground { ground } => vec![ground],
            Bindings::Own { group } | Bindings::Shade { shade: group } => vec![group],
            Bindings::None => Vec::new(),
        }
    }
}

/// What a layer holds for the handles of its list: the meshes and the bindings its draws name, in the GPU's memory
/// (`gpu`). A backend draws the list from them alone
pub trait Resources {
    /// The mesh `draw` draws (its handle's, the buffers of its material); None when it is gone (the draw left out)
    fn mesh(&self, draw: &Draw) -> Option<Mesh<'_>>;

    /// The bindings of `draw`; None when they are gone (the draw left out)
    fn bindings(&self, draw: &Draw) -> Option<Bindings<'_>>;

    /// The targets the `Pass::Offscreen` draws of `list` (one of its lists) go into (`Material::offscreen`); None: it
    /// draws none. A layer drawing off the frame in several passes gives a list each, each its target
    fn offscreen(&self, list: &DrawList) -> Option<graph::Target<'_>> {
        let _ = list;

        None
    }

    /// The uniforms of the view (`renderer::view::ViewUniforms`, written by the layer) the `Pass::Offscreen` draws of
    /// `list` are drawn from, in place of the frame's camera's: a page's own view of the ground from above. None: the
    /// camera's
    fn offscreen_view(&self, list: &DrawList) -> Option<&isard_rhi::memory::Buffer> {
        let _ = list;

        None
    }

    /// The part of the frame the backend draws itself in its place, the scene not describing it yet (a layer drawing
    /// with pipelines of its own, the relief's ground): its number in the backend's order (`Placeholder`); None for a
    /// list drawn from its draws
    fn backend(&self) -> Option<u32> {
        None
    }
}

/// A part of the frame the backend draws itself, in the scene at its place (`Resources::backend`): an empty list
/// taking part in the passes the backend draws it in, and its number in the backend's order. A backend without such
/// parts draws nothing for it (its list has no draws)
#[derive(Default)]
pub struct Placeholder {
    /// Empty, its passes the part's
    pub list: DrawList,
    /// The part, as the backend numbers it
    pub number: u32,
}

impl Placeholder {
    /// Part `number`, taking part in `passes`
    #[must_use]
    pub fn new(number: u32, passes: Passes) -> Self {
        let mut list = DrawList::default();

        list.clear(passes);

        Self { list, number }
    }
}

impl Resources for Placeholder {
    fn mesh(&self, _draw: &Draw) -> Option<Mesh<'_>> {
        None
    }

    fn bindings(&self, _draw: &Draw) -> Option<Bindings<'_>> {
        None
    }

    fn backend(&self) -> Option<u32> {
        Some(self.number)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOLID: Material = Material::Blocks {
        translucent: false,
        source: Blocks::Batches,
    };
    const TRANSLUCENT: Material = Material::Blocks {
        translucent: true,
        source: Blocks::Batches,
    };
    const TILES: Material = Material::Blocks {
        translucent: false,
        source: Blocks::Tiles,
    };

    #[test]
    fn a_draw_keeps_its_ranges_and_an_empty_one_is_left_out() {
        let mut list = DrawList::default();

        list.clear(SOLID.passes());
        list.push(SOLID, (Handle(0), Handle(0)), &[(0, 6), (12, 30)]);
        list.push(SOLID, (Handle(1), Handle(1)), &[]);
        list.push(SOLID, (Handle(2), Handle(3)), &[(3, 9)]);

        let draws = list.draws();

        assert_eq!(draws.len(), 2);
        assert_eq!(list.spans(&draws[0]), [Span::indices((0, 6)), Span::indices((12, 30))]);
        assert_eq!((draws[1].mesh, draws[1].bindings), (Handle(2), Handle(3)));
        assert_eq!(list.spans(&draws[1]), [Span::indices((3, 9))]);
        assert_eq!(draws[1].instances, (0, 1));
    }

    #[test]
    fn an_instanced_draw_keeps_its_spans_but_the_empty_ones() {
        let mut list = DrawList::default();
        let lines = Material::TileLines { translucent: false };

        list.clear(lines.passes());
        list.push_spans(
            lines,
            (Handle(0), Handle(1)),
            [Span::instances((4, 10), (0, 6)), Span::instances((10, 10), (6, 14))],
        );
        list.push_spans(lines, (Handle(1), Handle(1)), [Span::instances((3, 3), (0, 6))]);

        assert!(lines.instanced());
        assert_eq!(list.count(), 1);
        assert_eq!(list.spans(&list.draws()[0]), [Span::instances((4, 10), (0, 6))]);
    }

    #[test]
    fn it_draws_in_its_passes_only_with_draws() {
        let mut list = DrawList::default();

        list.clear(Passes::NONE.with(Pass::Color).with(Pass::Pick));
        assert!(!list.draws_in(Pass::Color));
        list.push(SOLID, (Handle(0), Handle(0)), &[(0, 3)]);
        assert!(list.draws_in(Pass::Color));
        assert!(list.draws_in(Pass::Pick));
        assert!(!list.draws_in(Pass::Depth));
        assert!(!list.draws_in(Pass::Lights));

        list.clear(Passes::NONE);
        assert_eq!(list.draws(), []);
        assert!(!list.passes.has(Pass::Color));
    }

    #[test]
    fn its_draws_come_in_runs_of_one_material() {
        let mut list = DrawList::default();

        list.clear(SOLID.passes());
        for (i, material) in [SOLID, SOLID, TRANSLUCENT, SOLID].into_iter().enumerate() {
            list.push(material, (Handle(i as u32), Handle(i as u32)), &[(0, 3)]);
        }

        let runs: Vec<(Material, usize)> = list.runs().map(|(m, draws)| (m, draws.len())).collect();

        assert_eq!(runs, [(SOLID, 2), (TRANSLUCENT, 1), (SOLID, 1)]);
    }

    #[test]
    fn a_part_of_the_list_comes_in_its_own_runs() {
        let mut list = DrawList::default();

        list.clear(TILES.passes());
        for (i, material) in [TILES, TILES, TRANSLUCENT, TILES].into_iter().enumerate() {
            list.push(material, (Handle(i as u32), Handle(i as u32)), &[(0, 3)]);
        }
        assert_eq!(list.count(), 4);

        let runs = |part| -> Vec<(Material, usize)> { list.runs_in(part).map(|(m, draws)| (m, draws.len())).collect() };

        assert_eq!(runs(1..3), [(TILES, 1), (TRANSLUCENT, 1)]);
        assert_eq!(runs(3..4), [(TILES, 1)]);
        assert_eq!(runs(2..2), []);
        // Past the end: what there is
        assert_eq!(runs(3..9), [(TILES, 1)]);
        assert_eq!(runs(7..9), []);
    }
}
