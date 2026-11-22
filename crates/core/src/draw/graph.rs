//! The frame's passes as a graph: each pass in the order the engine encodes them (`isard-wgpu`'s `engine::frame`),
//! what it reads and writes, and which of the layers' passes (`Pass`) is drawn in it. A layer's draw list says the
//! passes it takes part in (`DrawList::passes`); the backend encodes it in each node drawing that pass. A pass reads
//! only what a pass before it wrote (`unwritten`), so that its order can be checked, and a pass whose writes nothing
//! reads can be left out.

use super::gpu::Image;
use super::view::Clip;
use super::{DrawList, Pass, Resources};
use crate::view::camera::View;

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

/// A part of a pass drawn: lists in one of the layers' passes, as the node of the graph it draws (`Node::name`) says
#[derive(Clone)]
pub struct Part<'a> {
    /// The node it draws
    pub node: &'static str,
    /// The layers' pass its lists are drawn in
    pub pass: Pass,
    /// Its lists, in turn
    pub lists: Vec<(&'a DrawList, &'a dyn Resources)>,
}

/// A pass of a frame as a backend draws it: from its view, into its target or the frame, its parts in turn in one
/// render pass (the frame, the shadows over it, the lights added on its depth)
#[derive(Clone)]
pub struct Drawn<'a> {
    /// What it is drawn from
    pub view: &'a View,
    /// The view is not the camera's (the sun's: `ViewUniforms`' flag)
    pub off_camera: bool,
    /// The clipping volume in its view's local frame (`analysis::clip`); `NO_CLIP`: nothing cut
    pub clip: Clip,
    /// Drawn into these, single sampled, cleared (`Gpu::target`); None, the frame
    pub target: Option<Target<'a>>,
    /// What is drawn in it, in turn
    pub parts: Vec<Part<'a>>,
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
    /// What its pass does with its depth
    pub depth_ops: DepthOps,
}

impl<'a> Target<'a> {
    /// Its `colors` and `depth`, both cleared, its depth not kept after its pass: a layer's targets off the frame
    #[must_use]
    pub fn new(colors: Vec<&'a Image>, depth: Option<&'a Image>) -> Self {
        Self {
            colors,
            depth,
            layer: 0,
            load_colors: false,
            depth_ops: DepthOps::default(),
        }
    }
}

/// What a pass does with its depth (and stencil): its colors always cleared and kept
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DepthOps {
    /// Kept from the pass before (a vector layer's ground points, then each of its sublayers), else cleared
    pub load: bool,
    /// Kept after its pass, for a pass after to read or load
    pub keep: bool,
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
        for source in [crate::draw::Blocks::Batches, crate::draw::Blocks::Tiles] {
            let passes = crate::draw::Material::Blocks {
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
}
