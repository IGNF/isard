//! What a point cloud draws in a frame, from its look to the list any backend draws, read in this order:
//!
//! 1. `prepare_nodes`, the frame's step: the look of the style (its colors and sizes, the ranges of its files), the nodes
//!    the streaming draws, each placed from the view (`place_node`) and its points sized by the level of the nodes drawn
//!    under it (`size_level`);
//! 2. `PointDraws::prepare`: the look's uniforms, a slot of uniforms a node (its matrix, its vertical, its spacing, its
//!    first picking handle), then the draw list: a draw a node, its points quads, an instance each (`Material::Points`,
//!    `points.wgsl`). With Eye-Dome Lighting, which the style asks for (`edl::Shading`), the points are drawn lit into the
//!    layer's targets (`edl::EyeDomeLighting`) and laid over the frame;
//! 3. `PointDraws::mesh`, `bindings` and `group`: what each draw of the list binds, once the list is drawn.
//!
//! Each point is numbered in the picking pass, node after node (`picking::Nodes`), so that a point picked is named by its
//! node and its index there. The points' vertices are the graphic engine's (`meshes::vertices::points`), as their
//! material and shader.

use super::{DrawnNode, PointCloudLayer};
use crate::lidar::style::PointColor;
use glam::{DMat4, DVec3};
use isard_graphic_engine::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh, PICK_ID_MAX, Pass, Passes, Span};
use isard_graphic_engine::renderer::edl::{self, DepthRange, EyeDomeLighting, Shading};
use isard_graphic_engine::renderer::feature_tables::RAMP_TEXELS;
use isard_graphic_engine::renderer::graph::Target;
use isard_graphic_engine::renderer::picking::Nodes;
use isard_graphic_engine::renderer::view::clip_matrix;
use isard_graphic_engine::spatial::{CHILDREN_IN_CONTENT, CHILDREN_UNKNOWN, HAS_CONTENT, SpatialTree};
use isard_map::camera::View;
use isard_rhi::memory::{Buffer, Gpu, Group, Handle, Table, TableFormat};
use std::collections::HashSet;

/// Bytes between the slots of the nodes' uniforms
const SLOT: usize = isard_rhi::memory::UNIFORM_SLOT as usize;
/// Bytes of a node's uniforms, as a slot binds them
pub const NODE_UNIFORMS: u64 = size_of::<NodeUniforms>() as u64;
/// Classes a palette colors
pub const CLASSES: usize = 256;

const _: () = assert!(size_of::<NodeUniforms>() <= SLOT, "a node's uniforms fit in its slot");

impl PointCloudLayer {
    /// The look of the style (`PointStyle::look`): by RGB when the files have colors, the range of its ramp the
    /// altitudes of the files open, lowest to highest, or the first node's intensities
    fn look(&self) -> PointLook {
        let clouds = || self.clouds.iter().flatten();
        let altitudes = clouds()
            .map(|cloud| {
                let vertical = cloud.crs.units.vertical;

                cloud.altitudes.map(|z| z * vertical)
            })
            .reduce(|[low, high], [min, max]| [low.min(min), high.max(max)]);

        self.style.look(
            clouds().next().is_some_and(|cloud| cloud.colors),
            altitudes,
            self.auto_intensity,
        )
    }

    /// The nodes drawn, placed from `view` (`place_node`), their points sized by the level of the nodes drawn under
    /// them
    fn nodes(&self, view: &View) -> Vec<PointNode> {
        let Some(source) = &self.source else {
            return Vec::new();
        };
        let tree = self.streaming.tree();
        let drawn: HashSet<u32> = self.drawn.iter().copied().collect();
        let is_drawn = |node: u32| drawn.contains(&node);

        self.drawn
            .iter()
            .filter_map(|&node| {
                let points = self.streaming.content(node)?;
                let level = size_level(tree, node, &is_drawn);
                let spacing = source.spacing(tree.key(node), level)?;

                Some(place_node(view, points, spacing, node))
            })
            .collect()
    }

    /// The frame's draws written, with EDL when the style asks for it (strength, radius in CSS pixels)
    pub(super) fn prepare_nodes(&mut self, frame: &crate::Frame<'_>) {
        let look = self.look();
        let nodes = self.nodes(frame.view);
        let (strength, radius) = self.style.edl;
        let shading = (strength > 0.0).then_some(Shading {
            strength,
            radius_px: radius * frame.pixel_ratio,
        });
        let points_frame = PointsFrame {
            size: frame.camera.size,
            pixel_ratio: frame.pixel_ratio,
            canvas: frame.canvas,
            depth: DepthRange {
                near: frame.view.near,
                far: frame.view.far,
                orthographic: frame.view.orthographic,
            },
        };

        self.draws.prepare((frame.gpu, &points_frame), &look, &nodes, shading);
        if let Some(error) = self.draws.refusal() {
            self.host.warn(&format!(
                "isard: a point cloud drawn without its Eye-Dome Lighting: {error}"
            ));
        }
    }
}

/// A spacing of points (metres, at the latitude `lat`) as the shader takes it: it divides it by the point's clip w,
/// its distance, to size the point in CSS pixels. Through parallel rays w is 1, every point at the scale of the center
fn spacing_for_shader(view: &View, spacing: f64, lat: f64) -> f64 {
    let scaled_at = if view.orthographic { 1.0 } else { view.center_distance };

    spacing * view.pixels_per_metre(lat) * scaled_at
}

/// A node drawn from `view`: its points' anchor (ECEF), the vertical there and the anchor's altitude; the spacing of its
/// points (metres) at the level they are sized at and the latitude of its center; its node in the tree
fn place_node(view: &View, node: &DrawnNode, (spacing, lat): (f64, f64), key: u32) -> PointNode {
    let local = view.ecef_matrix(node.anchor.position);

    PointNode {
        to_clip: view.view_proj * local,
        local,
        up: node.anchor.up,
        base: node.anchor.base,
        spacing: spacing_for_shader(view, spacing, lat),
        node: key,
        count: node.points.count,
    }
}

/// How the points of a layer look
#[derive(Clone, Copy, Debug)]
pub struct PointLook {
    /// What their color comes from
    pub color: PointColor,
    /// CSS pixels: the size, or the smallest with `adaptive`
    pub size: f64,
    /// CSS pixels: the largest with `adaptive`
    pub max_size: f64,
    /// Sizes following the spacing of the points (from `size` to `max_size`), else fixed at `size`
    pub adaptive: bool,
    /// Discs rather than squares
    pub round: bool,
    /// The altitudes (metres) or intensities mapped onto the ramp, lowest to highest
    pub range: [f64; 2],
}

/// A node of points to draw, as numbers the layer works out from its view and the node's anchor
#[derive(Clone, Copy, Debug)]
pub struct PointNode {
    /// The node's frame about its anchor to the clip space (the view's projection times `local`)
    pub to_clip: DMat4,
    /// The node's frame about its anchor to the view's local frame (the clipping volume's)
    pub local: DMat4,
    /// The vertical at its anchor (ECEF axes, unit)
    pub up: DVec3,
    /// The altitude of its anchor (the file's vertical datum, metres)
    pub base: f64,
    /// The spacing of its points in CSS pixels at a unit of distance from the camera (adaptive sizes)
    pub spacing: f64,
    /// The layer's number for the node: what a point picked names, and what its vertices are asked by
    pub node: u32,
    /// Its points
    pub count: u32,
}

/// The frame as the points read it
#[derive(Clone, Copy, Debug)]
pub struct PointsFrame {
    /// The camera's size (CSS pixels)
    pub size: (f64, f64),
    /// Device pixels per CSS pixel
    pub pixel_ratio: f64,
    /// The canvas (device pixels): the size of the EDL's targets
    pub canvas: (u32, u32),
    /// How the view's depth spreads over the distances it shows
    pub depth: DepthRange,
}

/// A node's uniforms (`points.wgsl`'s `Node`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct NodeUniforms {
    matrix: [f32; 16],
    local: [f32; 16],
    /// The vertical, then the anchor's altitude
    up: [f32; 4],
    /// The spacing (device pixels at a unit of distance, 0 for a fixed size), then the first picking handle
    spacing: [f32; 4],
}

/// The look's uniforms (`points.wgsl`'s `Look`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LookUniforms {
    /// Size and largest size (device pixels), the color's number, 0
    size: [f32; 4],
    /// The ramp's range, round (1) or square (0), half the viewport's width
    range: [f32; 4],
    /// Half the viewport's height
    viewport: [f32; 4],
}

/// A layer's points: its palette and ramp, its uniforms (the look's, a slot per node), the nodes drawn this frame and
/// their numbering in the picking pass, its Eye-Dome Lighting
pub struct PointDraws {
    palette: Table,
    ramp: Table,
    look: Buffer,
    /// The nodes' slots, and how many the buffer holds
    nodes: Option<(Buffer, usize)>,
    bytes: Vec<u8>,
    list: DrawList,
    /// The nodes drawn, in order, each with its first picking handle
    picked: Nodes,
    edl: EyeDomeLighting,
}

impl PointDraws {
    /// A layer's points in `gpu`'s memory, its classes colored by `palette` (`CLASSES` RGBA texels) and its ramp
    /// `ramp` (`RAMP_TEXELS` RGBA texels) until they are set again
    ///
    /// # Errors
    ///
    /// When the GPU cannot make its tables
    pub fn new(gpu: &dyn Gpu, palette: &[u8], ramp: &[u8]) -> Result<Self, String> {
        let made = Self {
            palette: gpu.grid(TableFormat::Rgba8, (CLASSES as u32, 1))?,
            ramp: gpu.grid(TableFormat::Rgba8, (RAMP_TEXELS as u32, 1))?,
            look: gpu.uniforms(size_of::<LookUniforms>() as u64),
            nodes: None,
            bytes: Vec::new(),
            list: DrawList::default(),
            picked: Nodes::default(),
            edl: EyeDomeLighting::new(gpu),
        };

        made.set_palette(gpu, palette);
        made.set_ramp(gpu, ramp);

        Ok(made)
    }

    /// The colors of the `CLASSES` classes (RGBA, alpha 0 hides the class); no more than it holds
    pub fn set_palette(&self, gpu: &dyn Gpu, rgba: &[u8]) {
        if let Some(rgba) = rgba.get(..CLASSES * 4) {
            gpu.write_table(&self.palette, rgba);
        }
    }

    /// The ramp of the altitudes (`RAMP_TEXELS` RGBA texels); no more than it holds
    pub fn set_ramp(&self, gpu: &dyn Gpu, rgba: &[u8]) {
        if let Some(rgba) = rgba.get(..RAMP_TEXELS * 4) {
            gpu.write_table(&self.ramp, rgba);
        }
    }

    /// Writes the frame's uniforms (the look's, a slot per node) and lists the nodes: a node's points, a quad each, in
    /// the frame and the picking pass, numbered node after node. With `shading`, the points are lit into the layer's
    /// targets (made at the canvas's size) and laid over the frame
    pub fn prepare(
        &mut self,
        (gpu, frame): (&dyn Gpu, &PointsFrame),
        look: &PointLook,
        nodes: &[PointNode],
        shading: Option<Shading>,
    ) {
        self.write_look(gpu, frame, look);
        self.write_nodes(gpu, frame.pixel_ratio, look.adaptive, nodes);

        let lit = self
            .edl
            .prepare(gpu, frame.canvas, frame.depth, shading.filter(|_| !nodes.is_empty()));
        let material = Material::Points { lit };

        self.list.clear(if nodes.is_empty() {
            Passes::NONE
        } else {
            material.passes().with(Pass::Color)
        });
        for (k, node) in nodes.iter().enumerate() {
            let handle = Handle(k as u32);

            self.list
                .push_spans(material, (handle, handle), [Span::instances((0, node.count), (0, 4))]);
        }
        if lit {
            edl::list_draw(&mut self.list);
        }
    }

    /// The look's uniforms written, its sizes in device pixels, an empty range widened to 1
    fn write_look(&self, gpu: &dyn Gpu, frame: &PointsFrame, look: &PointLook) {
        let ratio = frame.pixel_ratio;
        let viewport = (frame.size.0 * ratio, frame.size.1 * ratio);
        let [low, high] = look.range;
        let high = if high > low { high } else { low + 1.0 };

        gpu.write(
            &self.look,
            0,
            bytemuck::bytes_of(&LookUniforms {
                size: [
                    (look.size * ratio) as f32,
                    (look.max_size.max(look.size) * ratio) as f32,
                    look.color as u32 as f32,
                    0.0,
                ],
                range: [
                    low as f32,
                    high as f32,
                    if look.round { 1.0 } else { 0.0 },
                    (viewport.0 / 2.0) as f32,
                ],
                viewport: [(viewport.1 / 2.0) as f32, 0.0, 0.0, 0.0],
            }),
        );
    }

    /// The nodes' uniforms written, a slot each (the buffer grown to the next power of two when they do not fit), and
    /// their numbering in the picking pass: each node's first handle after the previous nodes' points, capped at
    /// `PICK_ID_MAX` (24 bits: the points past it are not picked)
    fn write_nodes(&mut self, gpu: &dyn Gpu, ratio: f64, adaptive: bool, nodes: &[PointNode]) {
        let mut first = 0u32;

        self.bytes.clear();
        self.picked.0.clear();
        for node in nodes {
            let spacing = if adaptive { node.spacing * ratio } else { 0.0 };
            let uniforms = NodeUniforms {
                matrix: clip_matrix(&node.to_clip),
                local: node.local.as_mat4().to_cols_array(),
                up: [node.up.x as f32, node.up.y as f32, node.up.z as f32, node.base as f32],
                spacing: [spacing as f32, first as f32, 0.0, 0.0],
            };

            self.bytes.extend_from_slice(bytemuck::bytes_of(&uniforms));
            self.bytes.resize(self.bytes.len().next_multiple_of(SLOT), 0);
            self.picked.0.push((first, node.node));
            first = first.saturating_add(node.count).min(PICK_ID_MAX);
        }

        let slots = nodes.len().max(1);

        if self.nodes.as_ref().is_none_or(|(_, held)| *held < slots) {
            let held = slots.next_power_of_two();

            self.nodes = Some((gpu.uniforms((held * SLOT) as u64), held));
        }
        if let Some((buffer, _)) = &self.nodes
            && !self.bytes.is_empty()
        {
            gpu.write(buffer, 0, &self.bytes);
        }
    }

    /// The draw list of the frame: the `k`-th node drawn's points named by handle `k`, then the EDL's draw
    #[must_use]
    pub const fn list(&self) -> &DrawList {
        &self.list
    }

    /// How the last frame numbered its points in the picking pass: each node drawn's first handle
    #[must_use]
    pub const fn pick_nodes(&self) -> &Nodes {
        &self.picked
    }

    /// The layer's number of the node a draw of the list draws; None for the EDL's
    #[must_use]
    pub fn node_of(&self, draw: &Draw) -> Option<u32> {
        if draw.bindings == edl::EDL {
            return None;
        }

        self.picked.0.get(draw.bindings.0 as usize).map(|&(_, node)| node)
    }

    /// The mesh of a draw of the list: its node's vertices (`vertices` gives them by the layer's number), none for the
    /// EDL's (a triangle over the screen)
    #[must_use]
    pub fn mesh<'a>(&self, draw: &Draw, vertices: impl Fn(u32) -> Option<&'a Buffer>) -> Option<Mesh<'a>> {
        let vertices = if draw.bindings == edl::EDL {
            None
        } else {
            Some(vertices(self.node_of(draw)?)?)
        };

        Some(Mesh {
            vertices,
            indices: None,
            instances: None,
            more: None,
            short: false,
        })
    }

    /// The bindings of a draw of the list: the EDL's group, or the node's (`group`)
    #[must_use]
    pub fn bindings(&self, draw: &Draw) -> Option<Bindings<'_>> {
        if draw.bindings == edl::EDL {
            return Some(Bindings::Edl { edl: self.edl.group()? });
        }

        Some(Bindings::Points {
            points: self.group(draw.bindings.0 as usize)?,
        })
    }

    /// The group of the `k`-th node drawn (1): its slot of the nodes' uniforms, the look's, the palette, the ramp
    #[must_use]
    pub fn group(&self, k: usize) -> Option<Group<'_>> {
        let (nodes, held) = self.nodes.as_ref()?;

        (k < *held).then(|| {
            Group::new(
                nodes,
                &[
                    Some(self.look.object()),
                    Some(self.palette.object()),
                    Some(self.ramp.object()),
                ],
            )
            .at((k * SLOT) as u32)
        })
    }

    /// Why its lit points' targets could not be made, given once: they are then drawn unlit
    pub fn refusal(&mut self) -> Option<String> {
        self.edl.refusal()
    }

    /// The targets its lit points are drawn into (`Pass::Offscreen`), while the layer asks for EDL
    #[must_use]
    pub fn target(&self) -> Option<Target<'_>> {
        self.edl.target()
    }

    /// The group of its EDL's draw (`Material::Edl`), while the layer asks for EDL
    #[must_use]
    pub fn edl_group(&self) -> Option<Group<'_>> {
        self.edl.group()
    }
}

/// How many levels below `node` its points are sized at: the deepest level drawn below it that covers its whole cube
/// (0: its own, when a child holding points is not drawn, or its children are not known). Points refine additively
/// (`REFINE_ADD`): where finer nodes are drawn all over a node, its points are drawn as small as theirs.
/// `Potree`'s adaptive size does it point by point (`getLOD`, `pointcloud.vs`); isard finds one level a node. A node
/// whose children came with its content (a hierarchy page, read) stands for them and is
/// not a level. `drawn` tells the nodes drawn this frame.
#[must_use]
pub fn size_level<C>(tree: &SpatialTree<C>, node: u32, drawn: &impl Fn(u32) -> bool) -> u32 {
    let mut deepest = u32::MAX;

    for child in tree.children(node) {
        match covered_below(tree, child, drawn) {
            Some(levels) => deepest = deepest.min(levels),
            None => return 0,
        }
    }

    if deepest == u32::MAX { 0 } else { deepest }
}

/// How many levels below its parent `node`'s cube is drawn down to: None if points there are not drawn (or not known
/// yet), `u32::MAX` if it holds none
fn covered_below<C>(tree: &SpatialTree<C>, node: u32, drawn: &impl Fn(u32) -> bool) -> Option<u32> {
    if tree.has(node, HAS_CONTENT) {
        return drawn(node).then(|| size_level(tree, node, drawn).saturating_add(1));
    }
    if tree.has(node, CHILDREN_UNKNOWN) {
        return None;
    }

    let below = tree.children(node).try_fold(u32::MAX, |deepest, child| {
        covered_below(tree, child, drawn).map(|levels| deepest.min(levels))
    })?;

    // An empty node is a level; a page read stands for the node it gave, at its own level
    if tree.has(node, CHILDREN_IN_CONTENT) {
        Some(below)
    } else {
        Some(below.saturating_add(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_graphic_engine::spatial::{Node, REFINE_ADD};
    use isard_map::camera::Camera;
    use isard_rhi::memory::Numbers;

    #[test]
    fn points_at_the_center_are_as_large_through_parallel_rays_as_in_perspective() {
        let mut camera = Camera::new(3.06, 50.63, 18.0);

        camera.width = 1280.0;
        camera.height = 800.0;

        let size = |view: &View| {
            // The shader's division, by the clip w of the center of the view
            let w = view.view_proj.w_axis.w;

            spacing_for_shader(view, 0.5, 50.63) / w
        };
        let perspective = size(&camera.view());

        camera.orthographic = true;

        let parallel = size(&camera.view());

        assert!(
            (parallel - perspective).abs() < 1e-6 * perspective,
            "{parallel}, {perspective}"
        );
    }

    /// A node of `count` points numbered `node`, at the origin
    fn node(node: u32, count: u32) -> PointNode {
        PointNode {
            to_clip: DMat4::IDENTITY,
            local: DMat4::IDENTITY,
            up: DVec3::Z,
            base: 0.0,
            spacing: 1.0,
            node,
            count,
        }
    }

    const FRAME: PointsFrame = PointsFrame {
        size: (64.0, 32.0),
        pixel_ratio: 1.0,
        canvas: (64, 32),
        depth: DepthRange {
            near: 1.0,
            far: 100.0,
            orthographic: false,
        },
    };

    const LOOK: PointLook = PointLook {
        color: PointColor::Rgb,
        size: 2.0,
        max_size: 4.0,
        adaptive: true,
        round: true,
        range: [0.0, 1.0],
    };

    /// The draws of nodes numbered `numbers` (10 points each) prepared, lit or not
    fn prepared(numbers: &[u32], shading: Option<Shading>) -> PointDraws {
        let gpu = Numbers::default();
        let mut draws = PointDraws::new(&gpu, &[0; CLASSES * 4], &[0; RAMP_TEXELS * 4]).expect("the tables");
        let nodes: Vec<PointNode> = numbers.iter().map(|&n| node(n, 10)).collect();

        draws.prepare((&gpu, &FRAME), &LOOK, &nodes, shading);

        draws
    }

    #[test]
    fn a_node_a_draw_in_the_frame_and_the_picking_pass() {
        let draws = prepared(&[7, 3, 9], None);
        let list = draws.list();

        assert!(list.draws_in(Pass::Color) && list.draws_in(Pass::Pick) && !list.draws_in(Pass::Offscreen));
        assert_eq!(list.count(), 3);
        assert!(draws.target().is_none());
        // Each node's slot of uniforms its own, past those held none
        assert_eq!(draws.group(2).and_then(|g| g.offset), Some(2 * SLOT as u32));
        assert!(draws.group(4).is_none());
    }

    #[test]
    fn a_point_picked_is_named_by_its_node_and_its_index_there() {
        let draws = prepared(&[7, 3, 9], None);

        assert_eq!(draws.pick_nodes().locate(0), Some((7, 0)));
        assert_eq!(draws.pick_nodes().locate(13), Some((3, 3)));
        assert_eq!(draws.pick_nodes().locate(29), Some((9, 9)));
        assert_eq!(draws.node_of(&draws.list().draws()[1]), Some(3));
    }

    #[test]
    fn lit_the_points_go_off_the_frame_then_the_edl_over_it() {
        let shading = Shading {
            strength: 1.0,
            radius_px: 1.4,
        };
        let draws = prepared(&[1, 2], Some(shading));
        let list = draws.list();

        assert!(list.draws_in(Pass::Offscreen) && list.draws_in(Pass::Pick) && list.draws_in(Pass::Color));
        assert_eq!(list.count(), 3);
        assert_eq!(list.draws()[2].material, Material::Edl);
        assert!(draws.node_of(&list.draws()[2]).is_none());
        assert!(matches!(draws.bindings(&list.draws()[2]), Some(Bindings::Edl { .. })));
        assert!(
            draws
                .mesh(&list.draws()[2], |_| None)
                .is_some_and(|m| m.vertices.is_none())
        );
    }

    #[test]
    fn no_node_no_draw_and_no_target() {
        let shading = Shading {
            strength: 1.0,
            radius_px: 1.4,
        };
        let draws = prepared(&[], Some(shading));

        assert_eq!(draws.list().passes, Passes::NONE);
        assert!(draws.target().is_none());
    }

    /// A node holding points or not, its children known or not
    fn tree_node(flags: u32) -> Node {
        Node {
            key: 0,
            bounds: [0.0; 4],
            error: 1.0,
            flags: REFINE_ADD | flags,
        }
    }

    /// A root holding points; its two children holding points (1, 2), the first with a child holding points (3), the
    /// second with an empty child (4) whose child holds points (5); the leaves' children known (none)
    fn octree() -> SpatialTree<()> {
        let mut tree = SpatialTree::new(DVec3::ZERO);

        tree.set_roots(&[tree_node(HAS_CONTENT)]);
        tree.add_children(0, &[tree_node(HAS_CONTENT), tree_node(HAS_CONTENT)]);
        tree.add_children(1, &[tree_node(HAS_CONTENT)]);
        tree.add_children(2, &[tree_node(0)]);
        tree.add_children(4, &[tree_node(HAS_CONTENT)]);
        tree.add_children(3, &[]);
        tree.add_children(5, &[]);

        tree
    }

    #[test]
    fn a_node_covered_by_finer_nodes_drawn_is_sized_at_their_level() {
        let tree = octree();
        let all = |_: u32| true;

        // Under the root: 1 then 3 on one side, 2 then (through the empty 4) 5 on the other: two levels down
        assert_eq!(size_level(&tree, 0, &all), 2);
        assert_eq!(size_level(&tree, 1, &all), 1);
        assert_eq!(size_level(&tree, 2, &all), 2);
        assert_eq!(size_level(&tree, 3, &all), 0);
    }

    #[test]
    fn a_child_not_drawn_keeps_its_parent_at_its_own_level() {
        let tree = octree();

        assert_eq!(size_level(&tree, 0, &|n| n != 2), 0);
        assert_eq!(size_level(&tree, 0, &|n| n != 3), 1);
        assert_eq!(size_level(&tree, 2, &|n| n != 5), 0);
    }

    #[test]
    fn children_not_known_yet_cover_nothing() {
        let mut tree = SpatialTree::<()>::new(DVec3::ZERO);

        tree.set_roots(&[tree_node(HAS_CONTENT)]);
        tree.add_children(
            0,
            &[
                tree_node(HAS_CONTENT),
                tree_node(0),
                tree_node(HAS_CONTENT | CHILDREN_IN_CONTENT),
            ],
        );
        tree.add_children(1, &[]);

        // The empty child 2's children not asked yet, the page 3 not drawn: the root at its own level
        assert_eq!(size_level(&tree, 0, &|n| n != 3), 0);
        assert_eq!(size_level(&tree, 1, &|_| true), 0);
    }

    #[test]
    fn a_page_read_stands_for_its_node_and_is_not_a_level() {
        let mut tree = SpatialTree::<()>::new(DVec3::ZERO);

        // A root holding points, its one child a hierarchy page that gave the node it stands for (2), holding points
        tree.set_roots(&[tree_node(HAS_CONTENT)]);
        tree.add_children(0, &[tree_node(HAS_CONTENT | CHILDREN_IN_CONTENT)]);
        tree.add_children_from_content(1, &[tree_node(HAS_CONTENT)]);
        tree.add_children(2, &[]);

        assert_eq!(size_level(&tree, 0, &|_| true), 1);
        assert_eq!(size_level(&tree, 0, &|n| n != 2), 0);
    }
}
