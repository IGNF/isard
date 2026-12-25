//! The frame's passes as a graph: each pass in the order the engine encodes them (`isard-wgpu`'s `engine::frame`),
//! what it reads and writes, and which of the layers' passes (`Pass`) is drawn in it. A layer's draw list says the
//! passes it takes part in (`DrawList::passes`); the backend encodes it in each node drawing that pass. A pass reads
//! only what a pass before it wrote (`unwritten`), so that its order can be checked, and a pass whose writes nothing
//! reads can be left out.

use super::draw::{DrawList, Pass, Resources};
use super::view::Clip;
use isard_rhi::memory::Image;

/// What a pass reads or writes
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resource {
    /// The relief's ground alone from the camera, its depth in a color (the fills' patterns over the relief)
    GroundDepth,
    /// The solid scene's depth from the sun (its shadows; from straight above at night without a sun)
    SunMap,
    /// The solid scene's depth from the camera, in a color (the shadows, the labels behind the buildings, what is
    /// under a screen point, the splats hidden)
    SceneDepth,
    /// What the layers draw off the frame, laid over it (a point cloud's lit points, splats, a heat map)
    LayerTargets,
    /// The viewsheds' depth cubes, one per observer
    ViewshedDepths,
    /// The projectors' depths, one per projector
    ProjectorDepths,
    /// The scene's depth copied to be read back a frame or two later (`Engine::surface`)
    DepthReadback,
    /// The frame's colors and depth: the canvas, or the effects' texture while an effect draws
    Frame,
    /// The features' ids over the canvas, read by the effects
    Ids,
    /// The canvas, the effects drawn into it
    Canvas,
    /// The picking pass's target, read back a frame or two later
    Pick,
}

/// A pass of the frame by what it is: what a backend matches it by (`Node::name` its name in messages and timings)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Id {
    /// "ground depth"
    GroundDepth,
    /// "sun depth"
    SunDepth,
    /// "scene depth"
    SceneDepth,
    /// "offscreen"
    Offscreen,
    /// "viewshed depths"
    ViewshedDepths,
    /// "projector depths"
    ProjectorDepths,
    /// "page layers"
    PageLayers,
    /// "depth copy"
    DepthCopy,
    /// "frame"
    Frame,
    /// "shadows"
    Shadows,
    /// "lights"
    Lights,
    /// "above shadows"
    AboveShadows,
    /// "overlays"
    Overlays,
    /// "ids"
    Ids,
    /// "effects"
    Effects,
    /// "pick"
    Pick,
}

/// A pass of the frame
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Node {
    /// What it is
    pub id: Id,
    /// Its name, as the engine's timing parts and the messages say it
    pub name: &'static str,
    /// The layers' pass drawn in it, their draw lists encoded there; None: the engine's own drawing only
    pub layers: Option<Pass>,
    /// What it reads
    pub reads: &'static [Resource],
    /// What it writes
    pub writes: &'static [Resource],
}

/// The frame's passes, in their order; those with nothing to draw (no sun, no effect, no viewshed) are skipped
pub const FRAME: &[Node] = &[
    Node {
        id: Id::GroundDepth,
        name: "ground depth",
        layers: None,
        reads: &[],
        writes: &[Resource::GroundDepth],
    },
    Node {
        id: Id::SunDepth,
        name: "sun depth",
        layers: Some(Pass::Depth),
        reads: &[],
        writes: &[Resource::SunMap],
    },
    Node {
        id: Id::SceneDepth,
        name: "scene depth",
        layers: Some(Pass::Depth),
        reads: &[],
        writes: &[Resource::SceneDepth],
    },
    Node {
        id: Id::Offscreen,
        name: "offscreen",
        layers: Some(Pass::Offscreen),
        reads: &[Resource::SceneDepth],
        writes: &[Resource::LayerTargets],
    },
    Node {
        id: Id::ViewshedDepths,
        name: "viewshed depths",
        layers: Some(Pass::Depth),
        reads: &[],
        writes: &[Resource::ViewshedDepths],
    },
    Node {
        id: Id::ProjectorDepths,
        name: "projector depths",
        layers: Some(Pass::Depth),
        reads: &[],
        writes: &[Resource::ProjectorDepths],
    },
    Node {
        id: Id::PageLayers,
        name: "page layers",
        layers: None,
        reads: &[Resource::SceneDepth],
        writes: &[Resource::LayerTargets],
    },
    Node {
        id: Id::DepthCopy,
        name: "depth copy",
        layers: None,
        reads: &[Resource::SceneDepth],
        writes: &[Resource::DepthReadback],
    },
    Node {
        id: Id::Frame,
        name: "frame",
        layers: Some(Pass::Color),
        reads: &[Resource::GroundDepth, Resource::SceneDepth, Resource::LayerTargets],
        writes: &[Resource::Frame],
    },
    Node {
        id: Id::Shadows,
        name: "shadows",
        layers: None,
        reads: &[Resource::SunMap, Resource::SceneDepth, Resource::Frame],
        writes: &[Resource::Frame],
    },
    Node {
        id: Id::Lights,
        name: "lights",
        layers: Some(Pass::Lights),
        reads: &[Resource::Frame],
        writes: &[Resource::Frame],
    },
    Node {
        id: Id::AboveShadows,
        name: "above shadows",
        layers: Some(Pass::Color),
        reads: &[Resource::SceneDepth, Resource::Frame],
        writes: &[Resource::Frame],
    },
    Node {
        id: Id::Overlays,
        name: "overlays",
        layers: None,
        reads: &[Resource::ViewshedDepths, Resource::ProjectorDepths, Resource::Frame],
        writes: &[Resource::Frame],
    },
    Node {
        id: Id::Ids,
        name: "ids",
        layers: Some(Pass::Pick),
        reads: &[],
        writes: &[Resource::Ids],
    },
    Node {
        id: Id::Effects,
        name: "effects",
        layers: None,
        reads: &[Resource::Frame, Resource::Ids, Resource::SceneDepth],
        writes: &[Resource::Canvas],
    },
];

/// The frame's nodes by their id alone, in their order: what a backend walks (its code then holds none of the graph's
/// names, reads and writes)
pub const ORDER: [Id; FRAME.len()] = order();

const fn order() -> [Id; FRAME.len()] {
    let mut ids = [Id::Frame; FRAME.len()];
    let mut k = 0;

    while k < FRAME.len() {
        ids[k] = FRAME[k].id;
        k += 1;
    }

    ids
}

/// The picking pass, asked apart from the frame (`requestPick`)
pub const PICK: &[Node] = &[Node {
    id: Id::Pick,
    name: "pick",
    layers: Some(Pass::Pick),
    reads: &[],
    writes: &[Resource::Pick],
}];

/// How a layer's list is laid in the frame, beside what it draws: the engine's state of the layer, which the walk
/// follows (the labels apart, above the shadows) and the backend applies (the copies, the columns)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layering {
    /// Drawn again on the copies of the world the view reaches (`Part::copies`): not a layer laying over the frame
    /// what it drew off it (a point cloud's lit points, splats, a heat map), which would cover the frame twice
    pub repeats: bool,
    /// Drawn over the sun's shadows and the night, untouched by them (the labels): with a sun, the walk draws such
    /// lists last (`Id::AboveShadows`), in their order
    pub above_shadows: bool,
    /// The columns of the canvas it shows in (device pixels from the left, from and to: a layer of the swipe); None,
    /// the whole canvas
    pub columns: Option<[f32; 2]>,
}

impl Layering {
    /// A list drawn once in its place over the whole canvas, on every copy of the world
    pub const PLAIN: Self = Self {
        repeats: true,
        above_shadows: false,
        columns: None,
    };
}

impl Default for Layering {
    fn default() -> Self {
        Self::PLAIN
    }
}

/// A list of a frame: the list, what its handles name, how it is laid in the frame
#[derive(Clone, Copy)]
pub struct Listed<'a> {
    /// What it draws
    pub list: &'a DrawList,
    /// What its handles name
    pub resources: &'a dyn Resources,
    /// Its copies, its place against the shadows, its columns
    pub layering: Layering,
}

impl<'a> From<(&'a DrawList, &'a dyn Resources)> for Listed<'a> {
    /// A list laid plainly (`Layering::PLAIN`)
    fn from((list, resources): (&'a DrawList, &'a dyn Resources)) -> Self {
        Self {
            list,
            resources,
            layering: Layering::PLAIN,
        }
    }
}

/// A part of a pass drawn: lists in one of the layers' passes, as the node of the graph it draws (`Node::name`) says.
/// `View` is the camera's view the backend makes the view's uniforms from (`view::ViewUniforms`): the renderer does not
/// know the camera
#[derive(Clone)]
pub struct Part<'a, View> {
    /// The node it draws
    pub node: &'static str,
    /// The layers' pass its lists are drawn in
    pub pass: Pass,
    /// Its lists, in turn
    pub lists: Vec<Listed<'a>>,
    /// The copies of the world besides its view its repeating lists are drawn again on, each list on
    /// every copy before the next (the ground of a copy under the layers of the others); empty, its view alone
    pub copies: &'a [View],
}

/// A pass of a frame as a backend draws it: from its view, into its target or the frame, its parts in turn in one
/// render pass (the frame, the shadows over it, the lights added on its depth). `View`: the camera's view (`Part`)
#[derive(Clone)]
pub struct Drawn<'a, View> {
    /// What it is drawn from
    pub view: &'a View,
    /// The view is not the camera's (the sun's: `ViewUniforms`' flag)
    pub off_camera: bool,
    /// The clipping volume in its view's local frame (`analysis::clip`); `NO_CLIP`: nothing cut
    pub clip: Clip,
    /// Drawn into these, single sampled, cleared (`Gpu::target`); None, the frame
    pub target: Option<Target<'a>>,
    /// What is drawn in it, in turn
    pub parts: Vec<Part<'a, View>>,
}

/// The targets of a pass off the frame: its colors (a depth packed in a color: the sun's map, the camera's depth; a
/// layer's colors and depth packed, `draw::OFFSCREEN`) and its depth
#[derive(Clone, Debug)]
pub struct Target<'a> {
    /// Its color attachments, in order
    pub colors: Vec<&'a Image>,
    /// Its depth attachment, if its materials test one (`Material::offscreen`)
    pub depth: Option<&'a Image>,
    /// The layer of its colors drawn into, when they are arrays (`Gpu::target_layers`)
    pub layer: u32,
    /// Its colors kept from before its pass (a raster mask cutting a tile in its pool), else cleared
    pub load_colors: bool,
    /// Its colors kept after the pass, for a pass after to read; else let go (the sun's map: only its depth is read)
    pub keep_colors: bool,
    /// What its pass does with its depth
    pub depth_ops: isard_rhi::encode::DepthOps,
    /// The layers of its colors whose mipmaps are made after its pass (the pages composed this frame: `PassInto::mips`)
    pub mips: &'a [u32],
}

impl<'a> Target<'a> {
    /// The pass into it, as a backend begins it (`isard_rhi::encode::Commands::pass`)
    #[must_use]
    pub fn pass(&self) -> isard_rhi::encode::PassInto<'_> {
        isard_rhi::encode::PassInto {
            colors: &self.colors,
            layer: self.layer,
            load: self.load_colors,
            keep_colors: self.keep_colors,
            depth: self.depth.map(|depth| (depth, self.depth_ops)),
            mips: self.mips,
        }
    }

    /// Its `colors` and `depth`, both cleared, its depth not kept after its pass: a layer's targets off the frame
    #[must_use]
    pub fn new(colors: Vec<&'a Image>, depth: Option<&'a Image>) -> Self {
        Self {
            colors,
            depth,
            layer: 0,
            load_colors: false,
            keep_colors: true,
            depth_ops: isard_rhi::encode::DepthOps::default(),
            mips: &[],
        }
    }
}

/// The first pass reading what no pass before it wrote, and that resource: None when the order holds
#[must_use]
pub fn unwritten(nodes: &[Node]) -> Option<(&'static str, Resource)> {
    nodes.iter().enumerate().find_map(|(i, node)| {
        node.reads
            .iter()
            .find(|read| !nodes[..i].iter().any(|before| before.writes.contains(read)))
            .map(|&read| (node.name, read))
    })
}

/// The passes of `nodes` a layer taking part in `pass` is drawn in
pub fn drawn_in(nodes: &[Node], pass: Pass) -> impl Iterator<Item = &Node> {
    nodes.iter().filter(move |node| node.layers == Some(pass))
}

/// The depth (0 to 1) a pixel of a scene's depth holds (`TargetFormat::Packed`: its 24 bits in red, green and blue),
/// None where nothing was drawn (alpha 0)
#[must_use]
pub fn unpack_depth([r, g, b, a]: [u8; 4]) -> Option<f64> {
    (a > 127).then(|| f64::from(u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16)) / 16_777_215.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pass_reads_what_a_pass_before_wrote() {
        assert_eq!(unwritten(FRAME), None);
        assert_eq!(unwritten(PICK), None);
    }

    #[test]
    fn a_pass_reading_ahead_is_found() {
        let nodes = [
            Node {
                id: Id::Shadows,
                name: "shadows",
                layers: None,
                reads: &[Resource::SunMap],
                writes: &[Resource::Frame],
            },
            Node {
                id: Id::SunDepth,
                name: "sun depth",
                layers: Some(Pass::Depth),
                reads: &[],
                writes: &[Resource::SunMap],
            },
        ];

        assert_eq!(unwritten(&nodes), Some(("shadows", Resource::SunMap)));
    }

    #[test]
    fn every_write_of_the_frame_is_read_but_its_outputs() {
        // What leaves the frame: the canvas, and what is read back on a later frame
        let outputs = [Resource::Canvas, Resource::DepthReadback, Resource::Frame];

        for node in FRAME {
            for write in node.writes {
                assert!(
                    outputs.contains(write) || FRAME.iter().any(|n| n.reads.contains(write)),
                    "{} writes {write:?}, which nothing reads",
                    node.name
                );
            }
        }
    }

    #[test]
    fn the_blocks_are_drawn_in_the_depths_the_frame_the_lights_and_the_ids() {
        // An extrusion layer's and a vector style's alike
        for source in [
            crate::renderer::draw::Blocks::Batches,
            crate::renderer::draw::Blocks::Tiles,
        ] {
            let passes = crate::renderer::draw::Material::Blocks {
                translucent: false,
                source,
            }
            .passes();
            let nodes: Vec<&str> = FRAME
                .iter()
                .filter(|n| n.layers.is_some_and(|p| passes.has(p)))
                .map(|n| n.name)
                .collect();

            assert_eq!(
                nodes,
                [
                    "sun depth",
                    "scene depth",
                    "viewshed depths",
                    "projector depths",
                    "frame",
                    "lights",
                    "above shadows",
                    "ids"
                ]
            );
        }
        assert_eq!(drawn_in(PICK, Pass::Pick).count(), 1);
    }

    #[test]
    fn a_pixel_holds_its_depth_in_24_bits_or_nothing() {
        assert_eq!(super::unpack_depth([0, 0, 0, 0]), None);
        assert_eq!(super::unpack_depth([255, 255, 255, 255]), Some(1.0));
        assert!((super::unpack_depth([0, 0, 128, 255]).unwrap_or(0.0) - 0.5).abs() < 1e-6);
    }
}
