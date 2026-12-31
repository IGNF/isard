//! Technique · materials: each material by its interface, as every backend draws it (#538). It says the layout of the
//! vertices and, in each pass, the steps it is drawn in. A step gives the module's entry points, the depth test and
//! write, the stencil, the colors written and how they blend, in the terms of the GPU interface
//! (`isard_rhi::pipeline`). The groups of a material are `draw::Bindings`, and its WGSL is `shaders::Shader`. A
//! backend makes its pipelines from this alone, and one that brings its own shaders keeps the same interface.
//!
//! This file goes from a `Material` to its module, targets, vertices and steps. The modules hold the vertices and
//! steps by the geometry they draw. None knows the layers' data formats, nor the backend.

mod blocks;
mod circles;
mod fills;
mod ground;
mod immersive;
mod lines;
mod models;
mod network;
mod points;
mod raster;
mod screen;
mod splats;
mod step;
mod symbols;
mod tiles3d;

pub use circles::POINT_BYTES;
pub use fills::VOLUME_BYTES;
pub use ground::INSTANCE;
pub use immersive::{EyeLayer, RAY_VERTEX_BYTES};
pub use lines::PIECE_BYTES;
pub use models::{MODEL_INSTANCE_BYTES, ModelPart, ModelVertices};
pub use raster::MaskPart;

use super::draw::{Blocks, Material, Pass};
use crate::shaders::Shader;
use blocks::{BLOCK_BUFFER, DEPTH, LIGHTS, PICK, SOLID, TRANSLUCENT};
use circles::{CIRCLES, PICK_CIRCLES, POINT_BUFFER};
use fills::{FILL_BUFFER, FILL_IDS, FLAT_FILLS, PICK_VOLUMES, UNDER_FILLS, VOLUME_BUFFER, VOLUMES};
use ground::{CAPS, FLAT_GROUND, GLOBE, GLOBE_BUFFERS, GROUND_BUFFERS, GROUND_DEPTH, GROUND_PICK, LIFTED_GROUND};
use immersive::{EYE, EYE_RAYS, RAY_BUFFER};
use isard_rhi::encode::ColorFormat;
use isard_rhi::memory::TargetFormat;
use isard_rhi::pipeline::{Step, Topology, Vertices, Winding};
use lines::{FLOW, GLOW, LINE_BUFFERS, LINES, PICK_LINES, PIECE_BUFFER, TRANSLUCENT_LINES, line_steps};
use models::{MODEL_FEATURED, MODEL_PLAIN, MODEL_SKINNED, model_steps};
use network::{HEAT_BLUR, HEAT_LAY, NETWORK, NETWORK_HALO, NETWORK_HEAT, PICK_NETWORK};
use points::{EDL, PICK_POINT_CLOUD, POINT_CLOUD, POINTS, POINTS_INTO_EDL};
use raster::{COMPOSE_PAGE, MASK_BOX, MASK_BUFFER, MASK_COVER, MASK_RINGS, REPROJECTION, REPROJECTION_BUFFER};
use screen::{
    ATMOSPHERE, DEPTH_COPY, OUTLINE, OUTLINE_BEHIND, OUTLINE_BUFFER, PANORAMA, PROJECTOR, QUAD, SHADE, SPACE,
    VIEWSHED_COMPARE, VIEWSHED_TINT, VIEWSHED_VOLUME,
};
use splats::{SPLAT_STEPS, SPLATS, SPLATS_ALONE, SPLATS_LAID};
use step::one;
use symbols::{QUAD_BUFFER, SYMBOLS, TESTED_SYMBOLS};
use tiles3d::{TILE_FEATURED, TILE_PLAIN, TILE_POINT_STEPS, tile_steps};

/// The targets of a layer drawn off the frame (`Material::offscreen`)
#[derive(Clone, Copy, Debug)]
pub struct Offscreen {
    /// The formats of its colors, in order
    pub colors: &'static [ColorFormat],
    /// The format of the depth tested there, if any. It is `TargetFormat::DepthAlone`, or `TargetFormat::Depth` when there
    /// is a stencil too
    pub depth: Option<TargetFormat>,
}

impl Material {
    /// What its module declares (`isard_rhi::reflect`). For isard's own modules, it was read when the code was written
    /// (`shaders::reflected`). For a custom material, it comes from its description (`custom::reflected`)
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
            // The splats are drawn by the module that also holds their compute pass
            Self::Splats | Self::SplatsAlone => Shader::Tiles3d { projected: true },
            Self::SplatsCompose => Shader::SplatsCompose,
            Self::Tiles3d { .. } | Self::TilePoints => Shader::Tiles3d {
                // The meshes and points use the module without the splats' projection, unlike `Splats` above
                projected: false,
            },
        }
    }

    /// Whether its module reads the clipping volume (`analysis::clip`), through its `CLIPPED` override. A backend then
    /// makes its pipelines twice, plain and cut. The 3D layers do, namely the blocks, the models, the meshes and points
    /// of the 3D Tiles, and the point clouds. The splats are cut by the kernel that projects them
    /// (`compute::Kernel::clipped`)
    #[must_use]
    pub const fn clipped(self) -> bool {
        matches!(
            self,
            Self::Blocks { .. } | Self::Models { .. } | Self::Tiles3d { .. } | Self::TilePoints | Self::Points { .. }
        )
    }

    /// The targets of its layer off the frame (`Pass::Offscreen`), with the formats of their colors in order and the depth
    /// tested there, if any. By default, they are those of a point cloud's lit points, which pack their colors and their
    /// depth in two colors, and test a depth
    #[must_use]
    pub const fn offscreen(self) -> Offscreen {
        match self {
            // The splats' premultiplied colors, or the camera's depth copied, packed in a color
            Self::SplatsAlone | Self::DepthCopy => Offscreen {
                colors: &[ColorFormat::Target(TargetFormat::Packed)],
                depth: None,
            },
            Self::NetworkHeat | Self::HeatBlur => Offscreen {
                colors: &[ColorFormat::Target(TargetFormat::Heat)],
                depth: None,
            },
            // A pool's slot, which a mask cuts by its stencil, or a composed page, for the fills and lines of a vector
            // style or of a layer. There the stencil has each pixel of a translucent line blended once
            Self::RasterMask { .. }
            | Self::TileFills { .. }
            | Self::TileLines { .. }
            | Self::Fills
            | Self::Lines { .. } => Offscreen {
                colors: &[ColorFormat::Target(TargetFormat::Colors)],
                depth: Some(TargetFormat::Depth),
            },
            // A pool's slot or a composed page, without a stencil, or the accumulation of a viewshed, which holds what is
            // seen and what is within reach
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

    /// Whether its module reads the view at group 0 (`ViewUniforms`, as the caller fills it), the groups of its bindings
    /// coming after. Otherwise its bindings are its groups from 0, as for the backdrop, whose own uniforms hold the
    /// inverse of the view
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
            // Drawn seen from inside as from outside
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
            // Each segment of a trail is a strip, whose ends are read from the ring of trails by its instance. The four
            // corners of a quad come from their number alone
            Self::Flow | Self::Quad => Vertices {
                buffers: &[],
                topology: Topology::Strip,
                front: Winding::Counterclockwise,
                cull: false,
            },
            Self::Outline { .. } => one(&OUTLINE_BUFFER, Topology::Triangles),
            Self::EyeRays { .. } => one(&RAY_BUFFER, Topology::Triangles),
            // The points of a mask's rings and boxes, indexed in order
            Self::RasterMask {
                part: MaskPart::Rings | MaskPart::Box,
            } => one(&MASK_BUFFER, Topology::Triangles),
            // The mesh of a reprojected tile, the triangles of its cells indexed
            Self::RasterReprojection => one(&REPROJECTION_BUFFER, Topology::Triangles),
            // Each piece is a strip built on screen, as for a line layer
            Self::Network { .. } | Self::NetworkHeat => Vertices {
                buffers: LINE_BUFFERS.split_at(1).0,
                topology: Topology::Strip,
                front: Winding::Counterclockwise,
                cull: false,
            },
            // Each piece is a strip built on screen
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
            // Flat, the far side of the globe is culled. In relief both faces are drawn, for the skirts under the edges
            Self::Ground { lifted } => Vertices {
                buffers: &GROUND_BUFFERS,
                topology: Topology::Triangles,
                front: Winding::Clockwise,
                cull: !lifted,
            },
            // A triangle over the screen, whose corners come from their number alone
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
            // The far side is culled
            Self::Globe | Self::Caps => Vertices {
                buffers: &GLOBE_BUFFERS,
                topology: Topology::Triangles,
                front: Winding::Clockwise,
                cull: true,
            },
        }
    }

    /// The steps it is drawn in, in turn, in `pass`. Each goes over all the draws of the run
    #[must_use]
    pub fn steps(self, pass: Pass) -> &'static [Step] {
        match (self, pass) {
            (Self::Custom(id), pass) => super::custom::get(id).steps(pass),
            (Self::Blocks { translucent: true, .. }, Pass::Color) => &TRANSLUCENT,
            (Self::Blocks { .. }, Pass::Color) => &SOLID,
            (Self::Blocks { .. }, Pass::Pick) => &PICK,
            (Self::Blocks { .. }, Pass::Depth) => &DEPTH,
            (Self::Blocks { .. }, Pass::Lights) => &LIGHTS,
            // The fills of a vector style and of a fill layer, into the frame, and by the same step from the page's view
            // into a composed page of the ground (`ground_pages`)
            (Self::TileFills { under: true }, Pass::Offscreen) => &UNDER_FILLS,
            (Self::TileFills { .. } | Self::Fills, Pass::Color | Pass::Offscreen) => &FLAT_FILLS,
            // The lines of a vector style, likewise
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

/// The steps of the materials over the screen, of the backdrop, and of what a layer draws off the frame or lays over
/// it (`Material::steps`)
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
    use isard_rhi::pipeline::{Attribute, Format};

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

    /// What a vertex entry point reads according to the WGSL, as the location of each attribute, whether it is an integer
    /// and how many numbers it has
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
