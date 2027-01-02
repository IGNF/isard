//! A frame, from its scene to the commands of the GPU. In the file's order:
//!
//! 1. `walk` goes through the frame's graph (`graph::FRAME`) and gives the nodes the scene draws, in the graph's order
//!    (`Drawn`: a view, a target, parts made of the layers' lists), without a GPU;
//! 2. `Renderer::draw_with` draws them: the views' uniforms written and the materials' pipelines made (`prepare`), then
//!    each node's pass begun, into its target or the frame (`encode`), the page's effects over the frame;
//! 3. `encode_node` encodes a node's lists into its pass, `encode_list` a list's draws, a run of one material after the
//!    other, `encode_draw` one draw: its view, its groups, its vertex buffers, its spans.
//!
//! Besides: what the frame is given is in `frame/inputs.rs` (`LayerFrame`, `Scene`, `Targets`), the nodes of the
//! analyses and of the images in the scene in `frame/analyses.rs`. The renderer's other work is with its subject: the
//! picking pass in `renderer::picking`, the page's effects in `renderer::effects`, the kernels in `renderer::compute`.
//! The pipelines are made in `renderer::pipelines`, the stencil shared by the lists of a pass is `renderer::stencil`'s.
//!
//! The encoding is written once over `isard_rhi::encode::Backend` and compiled for each: no call per draw goes through
//! a pointer. The backend turns the commands into its own (`isard_rhi::wgpu::encode`, `isard_rhi::metal::encode`).
//!
//! Technique level: `View` is the caller's camera view, never read by the walk; the lists are the layers' (`Listed`).
//! Nothing here knows the camera, the layers nor a GPU API. The walk leaves out the layers a page draws by itself on
//! the device (`Id::PageLayers`), the effects and the picking (`Id::Effects`, `Id::Pick`).
//!
//! The order of a frame's steps is the map's: `isard_layers::layered_map::frame::ViewFrame::run`.

mod analyses;
mod inputs;
#[cfg(test)]
pub(crate) mod one_draw_layer;

pub use analyses::depth_node;
pub use inputs::{
    FADE_MS, FrameImages, LayerCamera, LayerFrame, Lists, PLACE_STEP_MS, Relief, Scene, SceneAnalyses, SceneImages,
    Shadows, Targets,
};

use super::draw::{self, Draw, DrawList, Material, Mesh, Pass, Resources};
use super::effects::{EffectDraw, EffectPipeline};
use super::graph::{self, Drawn, FRAME, Id, Listed, Part, Target, timed_part};
use super::picking::{self, LAYERS_PICKED, takes_ordinal, write_pick_views};
use super::pipelines::{KernelPipelines, MaterialPipelines};
use super::stencil::StencilUse;
use super::view::{Uniforms, ViewUniforms, cuts};
use analyses::{depth_copy, depths_from_points, observers, overlays};
use isard_rhi::encode::{Backend, Commands, Pipelines, RenderPass};
use isard_rhi::memory::{Buffer, Gpu, Group, Image};
use isard_rhi::pipeline::Stencil;

/// Whether the frame's graph draws `listed` in the layers' `pass`: a list with draws there, or a part the host draws
/// itself in its place (`draw::Placeholder`) by the passes it declares, its list empty
#[must_use]
pub fn takes_part_in(listed: &Listed<'_>, pass: Pass) -> bool {
    listed.list.draws_in(pass) || (listed.list.passes.has(pass) && listed.resources.backend().is_some())
}

/// The lists of `layers` numbered in the features' ids an effect reads, in the order of their ordinals (from 1); None
/// past those a picking pass tells apart (`LAYERS_PICKED`): the frame is then drawn without the ids
#[must_use]
pub fn numbered_in_ids<'s, 'a>(layers: &'s [Listed<'a>]) -> Option<Vec<&'s Listed<'a>>> {
    let numbered: Vec<_> = layers
        .iter()
        .filter(|listed| takes_part_in(listed, Pass::Pick) && takes_ordinal(listed))
        .collect();

    (numbered.len() <= LAYERS_PICKED).then_some(numbered)
}

/// The nodes of `scene`'s frame, in the graph's order, drawn into `targets` (`Targets::prepare`)
#[must_use]
pub fn walk<'a, View>(scene: &Scene<'a, View>, targets: &'a Targets) -> Vec<Drawn<'a, View>> {
    let drawn_in = |pass: Pass| -> Lists<'a> {
        scene
            .layers
            .iter()
            .copied()
            .filter(|listed| takes_part_in(listed, pass))
            .collect()
    };
    let solid = drawn_in(Pass::Depth);
    let pair = |(color, depth): &'a (Image, Image)| Some(depth_target((color, depth)));
    let mut nodes: Vec<Drawn<'a, View>> = Vec::new();

    for node in FRAME {
        let part = |pass, lists| Part {
            node: node.name,
            pass,
            lists,
            copies: &[],
        };

        match node.id {
            Id::SunDepth => {
                if let (Some(shadows), Some(map)) = (&scene.shadows, &targets.sun) {
                    nodes.push(Drawn {
                        view: shadows.sun,
                        off_camera: true,
                        clip: scene.clip,
                        // Only its depth is read (compared): its packed color let go after the pass
                        target: Some(Target {
                            keep_colors: false,
                            ..depth_target((&map.0, &map.1))
                        }),
                        parts: vec![part(Pass::Depth, solid.clone())],
                    });
                }
            }
            Id::SceneDepth => {
                let copied = scene.depth_copy.is_some_and(|copy| copy.list.draws_in(Pass::Offscreen));

                if let Some((depth, _)) = &targets.camera
                    && (targets.camera_read || copied)
                {
                    nodes.push(Drawn {
                        view: scene.view,
                        off_camera: false,
                        clip: scene.clip,
                        target: pair(depth),
                        parts: vec![part(Pass::Depth, solid.clone())],
                    });
                }
            }
            // The solid scene from each face of the observers' cubes and each observer's comparison, then the solid
            // scene from each projector, into their depths
            Id::ViewshedDepths => nodes.extend(observers(scene, &solid, node.name)),
            Id::ProjectorDepths => nodes.extend(depths_from_points(scene, &solid, node.name, &scene.images.depths)),
            // What is laid over the scene into the frame's pass, after the layers: the images on quads, the outlines,
            // the panoramas' images, the projectors', the viewshed's tint, five parts in this order while there is one
            Id::Overlays => {
                if let Some(frame) = nodes.iter_mut().find(|n| n.target.is_none()) {
                    frame.parts.extend(overlays(scene, node.name));
                }
            }
            // Each layer drawing off the frame, into its own targets (a point cloud's lit points), from the camera
            Id::Offscreen => nodes.extend(off_frame(scene, node.name)),
            // The camera's depth copied small, read back for what is under a screen point
            Id::DepthCopy => nodes.extend(depth_copy(scene, node.name)),
            Id::Frame => nodes.push(frame_node(scene, node.name)),
            // The labels over the shadows and the night, into the frame's pass, before the overlays alone
            Id::AboveShadows => {
                if let (Some(part), Some(frame)) = (
                    above_shadows(scene, node.name),
                    nodes.iter_mut().find(|n| n.target.is_none()),
                ) {
                    frame.parts.push(part);
                }
            }
            // Into the frame's pass, after it
            Id::Shadows | Id::Lights => {
                let Some(shadows) = &scene.shadows else {
                    continue;
                };
                let Some(frame) = nodes.iter_mut().find(|n| n.target.is_none()) else {
                    continue;
                };

                if node.id == Id::Shadows {
                    frame.parts.push(part(Pass::Color, vec![shadows.list]));
                } else if shadows.night > 0.0 {
                    frame.parts.push(part(Pass::Lights, drawn_in(Pass::Lights)));
                }
            }
            // The features' ids the effects read: the picking pass over the canvas, each layer's ordinal in turn (the
            // backend's: the lists drawing colors in it), the relief's depth first; none past the ordinals there are
            Id::Ids => {
                if let Some((ids, _)) = &targets.ids
                    && numbered_in_ids(&scene.layers).is_some()
                {
                    nodes.push(Drawn {
                        view: scene.view,
                        off_camera: false,
                        clip: scene.clip,
                        target: Some(ids_target((&ids.0, &ids.1))),
                        // On the copies of the world too, as the frame the effects are laid over
                        parts: vec![Part {
                            copies: scene.copies,
                            ..part(Pass::Pick, drawn_in(Pass::Pick))
                        }],
                    });
                }
            }
            // Drawn outside the walk: the page's own layers, the effects, the picking
            _ => {}
        }
    }

    nodes
}

/// The frame's node: its backdrop, then the ground's and the layers' lists in their order, drawn again on the copies
/// of the world; with a sun, the labels apart (`above_shadows`); `name` the graph's node's
fn frame_node<'a, View>(scene: &Scene<'a, View>, name: &'static str) -> Drawn<'a, View> {
    let backdrop = scene.backdrop.into_iter();
    // With a sun, the labels wait for the end: the shadows and the night darken all the rest, under them
    let lists = scene
        .layers
        .iter()
        .copied()
        .filter(|l| scene.shadows.is_none() || !l.layering.above_shadows);

    Drawn {
        view: scene.view,
        off_camera: false,
        clip: scene.clip,
        target: None,
        parts: vec![Part {
            node: name,
            pass: Pass::Color,
            lists: backdrop.chain(lists).collect(),
            copies: scene.copies,
        }],
    }
}

/// With a sun, the part of the frame's pass drawing the labels over the shadows and the night
/// (`Layering::above_shadows`), in their order; none without a sun or a label; `name` the graph's node's
fn above_shadows<'a, View>(scene: &Scene<'a, View>, name: &'static str) -> Option<Part<'a, View>> {
    let above: Lists<'a> = scene
        .layers
        .iter()
        .copied()
        .filter(|l| l.layering.above_shadows)
        .collect();

    (scene.shadows.is_some() && !above.is_empty()).then_some(Part {
        node: name,
        pass: Pass::Color,
        lists: above,
        copies: scene.copies,
    })
}

/// The nodes of the layers drawing off the frame (`Pass::Offscreen`), each into its own targets
/// (`Resources::offscreen`: a point cloud's lit points), from the camera; `name` the graph's node's
fn off_frame<'a, View>(scene: &Scene<'a, View>, name: &'static str) -> Vec<Drawn<'a, View>> {
    scene
        .layers
        .iter()
        .filter_map(|&listed| {
            let target = listed.resources.offscreen(listed.list).filter(|target| {
                listed.list.draws_in(Pass::Offscreen)
                    || (target.clear_when_empty && listed.list.passes.has(Pass::Offscreen))
            })?;

            Some(Drawn {
                view: scene.view,
                off_camera: false,
                clip: scene.clip,
                target: Some(target),
                parts: vec![Part {
                    node: name,
                    pass: Pass::Offscreen,
                    lists: vec![listed],
                    copies: &[],
                }],
            })
        })
        .collect()
}

/// A depth packed in `color` with its `depth`, both cleared, the depth kept: the sun's map's, the camera's, a probe's
fn depth_target<'a>((color, depth): (&'a Image, &'a Image)) -> Target<'a> {
    Target {
        colors: vec![color],
        depth: Some(depth),
        layer: 0,
        load_colors: false,
        viewport: None,
        clear_when_empty: false,
        keep_colors: true,
        depth_ops: isard_rhi::encode::DepthOps {
            load: false,
            keep: true,
        },
        mips: &[],
    }
}

/// The features' ids an effect reads, in a color: the depth they are tested against let go after the pass, not written
/// to memory
fn ids_target<'a>(images: (&'a Image, &'a Image)) -> Target<'a> {
    Target {
        depth_ops: isard_rhi::encode::DepthOps {
            load: false,
            keep: false,
        },
        ..depth_target(images)
    }
}

/// What the frames are drawn with, kept from one to the next: the pipelines made so far, the views' uniforms, the
/// targets of the picking pass and of the effects
pub struct Renderer<B: Backend> {
    pub(super) materials: MaterialPipelines<B::Pipelines>,
    pub(super) kernels: KernelPipelines<B::Pipelines>,
    pub(super) effects: Vec<EffectPipeline<B::Pipelines>>,
    /// The views' uniforms: one for each view the frame's nodes are drawn from, written once a frame
    views: Vec<Buffer>,
    /// For each node of the frame, in turn, its view's place in `views`
    node_views: Vec<usize>,
    /// One a layer picked, its ordinal in it
    pub(super) pick_views: Vec<Buffer>,
    /// One a copy of the world the frame reaches besides its view (`Part::copies`)
    copy_views: Vec<Buffer>,
    /// The kernels' own
    pub(super) dispatch_views: Vec<Buffer>,
    pub(super) pick_target: Option<picking::Target>,
    /// The images the effects pass from one to the next, the frame drawn into the first, and their size
    pub(super) effect_images: ((u32, u32), Vec<Image>),
}

impl<B: Backend> Default for Renderer<B> {
    fn default() -> Self {
        Self {
            materials: MaterialPipelines::default(),
            kernels: KernelPipelines::default(),
            effects: Vec::new(),
            views: Vec::new(),
            node_views: Vec::new(),
            pick_views: Vec::new(),
            copy_views: Vec::new(),
            dispatch_views: Vec::new(),
            pick_target: None,
            effect_images: Default::default(),
        }
    }
}

impl<B: Backend> Renderer<B> {
    /// Draws `nodes` in turn, each its lists from its view into its target, or into the frame cleared to `clear` (RGBA,
    /// 0 to 1), then the page's `effects` over it, into `output`; false when there is nothing to draw into now
    /// (`Backend::begin`)
    ///
    /// # Errors
    ///
    /// A module or a pipeline the backend does not make, a pass it cannot begin
    pub fn draw<'f, V: Uniforms>(
        &mut self,
        backend: &'f B,
        frame: (&[Drawn<'_, V>], &[EffectDraw<'_>]),
        clear: [f64; 4],
        output: B::Output<'f>,
    ) -> Result<bool, String> {
        self.draw_with(backend, frame, clear, output, &())
    }

    /// `draw`, the lists the host left for itself in the frame drawn by `host` in their place (`HostParts`)
    ///
    /// # Errors
    ///
    /// As `draw`
    pub fn draw_with<'f, V: Uniforms, H>(
        &mut self,
        backend: &'f B,
        (nodes, effects): (&[Drawn<'_, V>], &[EffectDraw<'_>]),
        clear: [f64; 4],
        output: B::Output<'f>,
        host: &H,
    ) -> Result<bool, String>
    where
        H: for<'p> HostParts<<B::Commands<'f> as Commands<B::Pipelines>>::Pass<'p>>,
    {
        self.materials.sweep_custom();
        self.prepare(backend, nodes)?;
        self.prepare_effects(backend, effects)?;

        let Some(mut commands) = backend.begin(output)? else {
            return Ok(false);
        };

        if let Some(frame) = self.effect_images.1.first().filter(|_| !effects.is_empty()) {
            commands.frame_into(frame)?;
        }
        self.encode(
            &mut commands,
            nodes,
            (backend.samples(), Some(clear)),
            (host, backend.timed()),
        )?;
        // The effects read the frame's view
        if let Some(view) = nodes
            .iter()
            .position(|node| node.target.is_none())
            .and_then(|at| self.views.get(*self.node_views.get(at)?))
        {
            self.encode_effects(&mut commands, effects, (view, backend.timed()))?;
        }
        backend.submit(commands)?;

        Ok(true)
    }

    /// Draws `nodes` off the frame, each into its target (a probe's depth, the ground's pages): sent without waiting,
    /// read back after through the memory
    ///
    /// # Errors
    ///
    /// A node without a target, a module or a pipeline the backend does not make
    pub fn draw_off_frame<V: Uniforms>(&mut self, backend: &B, nodes: &[Drawn<'_, V>]) -> Result<(), String> {
        if nodes.iter().any(|node| node.target.is_none()) {
            return Err("a node off the frame without its target".to_owned());
        }
        self.prepare(backend, nodes)?;

        let mut commands = backend.commands()?;

        self.encode(&mut commands, nodes, (backend.samples(), None), (&(), false))?;

        backend.submit(commands)
    }

    /// What `nodes` need before any command, which then read it: their views' uniforms, their lists' pipelines
    fn prepare<V: Uniforms>(&mut self, backend: &B, nodes: &[Drawn<'_, V>]) -> Result<(), String> {
        let memory = backend.memory();

        // A view's uniforms written once, for the first node drawn from it: the nodes after it drawn from the same
        // view (the camera's depth, the frame, the features' ids) read the same buffer
        let mut written = 0;

        self.node_views.clear();
        for (k, node) in nodes.iter().enumerate() {
            let same_view = |before: &Drawn<'_, V>| {
                std::ptr::eq(before.view, node.view) && before.off_camera == node.off_camera && before.clip == node.clip
            };
            let place = if let Some(before) = nodes[..k].iter().position(same_view) {
                self.node_views[before]
            } else {
                let uniforms = node.view.uniforms((0, node.off_camera), &node.clip);

                write_view(memory, &mut self.views, written, &uniforms);
                written += 1;
                written - 1
            };

            self.node_views.push(place);
        }
        for node in nodes {
            // The copies of the world, one node's (the frame's); a picking pass on them has its own views
            if let Some(part) = node
                .parts
                .iter()
                .find(|part| part.pass != Pass::Pick && !part.copies.is_empty())
            {
                write_views(
                    memory,
                    &mut self.copy_views,
                    part.copies
                        .iter()
                        .map(|copy| copy.uniforms((0, node.off_camera), &node.clip)),
                );
            }
            for part in &node.parts {
                // A picking pass's layers each with its ordinal (the features' ids the effects read), from the node's
                // view then from each copy of the world
                if part.pass == Pass::Pick {
                    let layers = part.lists.iter().filter(|listed| takes_ordinal(listed)).count();
                    let views = std::iter::once(node.view).chain(part.copies);

                    write_pick_views(memory, &mut self.pick_views, (views, &node.clip), layers)?;
                }
                for (material, _) in part.lists.iter().flat_map(|listed| listed.list.runs()) {
                    self.materials.make(
                        backend.pipelines(),
                        (material, part.pass),
                        (samples(node, backend.samples()), cuts(&node.clip)),
                    )?;
                }
            }
        }

        Ok(())
    }

    /// `nodes`' passes in turn, the frame's of `frame_samples` a pixel, cleared the first time to `clear`; the lists
    /// the host left for itself drawn by `host`. `timed`: the frame's parts are measured, each drawn in a pass of its
    /// own (`encode_timed_frame`), a target's pass counted to its first list's part
    fn encode<V, C: Commands<B::Pipelines>, H: for<'p> HostParts<C::Pass<'p>>>(
        &self,
        commands: &mut C,
        nodes: &[Drawn<'_, V>],
        (frame_samples, mut clear): (u32, Option<[f64; 4]>),
        (host, timed): (&H, bool),
    ) -> Result<(), String> {
        for (node, view) in nodes.iter().zip(&self.node_views) {
            let view = &self.views[*view];

            // A list drawn off the frame from a view of its own (a page of the ground, seen from above)
            let own_view = node
                .parts
                .iter()
                .filter(|part| part.pass == Pass::Offscreen)
                .flat_map(|part| &part.lists)
                .find_map(|listed| listed.resources.offscreen_view(listed.list));
            let views = NodeViews {
                view: own_view.unwrap_or(view),
                picks: &self.pick_views,
                copies: &self.copy_views,
            };
            let encoding = (&self.materials, samples(node, frame_samples));

            match &node.target {
                Some(target) => {
                    let counted_to = node
                        .parts
                        .first()
                        .and_then(|part| Some((part.node, part.lists.first()?)))
                        .and_then(|(name, listed)| timed_part(name, 0, listed));

                    if let Some(part) = counted_to.filter(|_| timed) {
                        commands.time_next(part);
                    }
                    commands.pass(&target.pass(), |pass| encode_node(pass, node, views, encoding, host))??;
                }
                None if timed => encode_timed_frame(commands, node, views, encoding, (clear.take(), host))?,
                None => {
                    commands.frame_pass(clear.take(), None, |pass| {
                        encode_node(pass, node, views, encoding, host)
                    })??;
                }
            }
        }

        Ok(())
    }
}

/// The frame's own `node` in a frame whose parts are measured: a pass for each run of its lists counted to the same
/// part (`graph::timed_part`: the backdrop, the ground, each layer, the shadows, each kind of overlay), the first
/// cleared to `clear`; the samples and the depth are kept from one pass to the next by the backend
fn encode_timed_frame<P: Pipelines, V, C: Commands<P>, H: for<'p> HostParts<C::Pass<'p>>>(
    commands: &mut C,
    node: &Drawn<'_, V>,
    views: NodeViews<'_>,
    encoding: (&MaterialPipelines<P>, u32),
    (mut clear, host): (Option<[f64; 4]>, &H),
) -> Result<(), String> {
    let mut overlay = 0;

    for part in &node.parts {
        let is_overlay = graph::FRAME
            .iter()
            .any(|of| of.name == part.node && of.id == graph::Id::Overlays);
        let mut from = 0;

        while let Some(first) = part.lists.get(from) {
            let counted_to = timed_part(part.node, overlay, first);
            let run = part.lists[from..]
                .iter()
                .take_while(|listed| timed_part(part.node, overlay, listed) == counted_to)
                .count();
            let drawn = Drawn {
                view: node.view,
                off_camera: node.off_camera,
                clip: node.clip,
                target: None,
                parts: vec![graph::Part {
                    node: part.node,
                    pass: part.pass,
                    lists: part.lists[from..from + run].to_vec(),
                    copies: part.copies,
                }],
            };

            commands.frame_pass(clear.take(), counted_to, |pass| {
                encode_node(pass, &drawn, views, encoding, host)
            })??;
            from += run;
        }
        if is_overlay {
            overlay += 1;
        }
    }
    // A frame that draws nothing is cleared all the same
    if clear.is_some() {
        commands.frame_pass(clear, None, |_| ())?;
    }

    Ok(())
}

/// The views' uniforms a node is drawn from: its view's, in a picking pass each layer's of its ordinal (from 1), the
/// copies of the world its repeating lists are drawn again from
#[derive(Clone, Copy)]
pub struct NodeViews<'a> {
    /// Its view's
    pub view: &'a Buffer,
    /// A picking pass's: a layer taking an ordinal each (`takes_ordinal`), in turn, the relief's depth drawn with the
    /// first's; then as many again for each copy of the world the pass repeats on (`Part::copies`)
    pub picks: &'a [Buffer],
    /// The copies of the world's (`Part::copies`)
    pub copies: &'a [Buffer],
}

/// What a host draws itself into a pass (of type `Into`), at the place of a list it left empty for it
/// (`draw::Placeholder`): the page's own WebGPU drawing laid over the frame at its place among the layers. A host that
/// draws everything from lists gives `()`
pub trait HostParts<Into> {
    /// Draws the host's part numbered `part` into `pass`, a pass of the layers' `kind`, from the view whose uniforms
    /// are `view`: the camera's, or a copy of the world's
    fn draw(&self, pass: &mut Into, part: u32, kind: Pass, view: &Buffer);
}

impl<Into> HostParts<Into> for () {
    fn draw(&self, _: &mut Into, _: u32, _: Pass, _: &Buffer) {}
}

/// `node`'s parts encoded into `pass`, each of its lists in turn: in its columns of the swipe on the frame, from its
/// view then again from each copy of the world when it repeats, in a picking pass from its ordinal's view; a list the
/// host left for itself drawn by `host`
///
/// # Errors
///
/// A picking pass with more layers than views, or a stencil the backend cannot clear
pub fn encode_node<P: Pipelines, View, R: RenderPass<P>>(
    pass: &mut R,
    node: &Drawn<'_, View>,
    views: NodeViews<'_>,
    (pipelines, samples): (&MaterialPipelines<P>, u32),
    host: &impl HostParts<R>,
) -> Result<(), String> {
    let mut stencil = StencilUse::default();

    for part in &node.parts {
        let picking = part.pass == Pass::Pick;
        // In a picking pass, each layer taking an ordinal its view of that ordinal, the relief's depth the first's;
        // the views of a copy of the world follow those of the one before
        let ordinals = if picking {
            part.lists.iter().filter(|listed| takes_ordinal(listed)).count().max(1)
        } else {
            0
        };
        let mut ordinal = 0;

        for listed in &part.lists {
            let at = ordinal;

            if picking && takes_ordinal(listed) {
                ordinal += 1;
            }

            // On the canvas and in the features' ids, which are of its size, not in a layer's own target
            let columns = listed.layering.columns.filter(|_| node.target.is_none() || picking);
            let copies = if listed.layering.repeats { part.copies.len() } else { 0 };

            if let Some(columns) = columns {
                stencil.scissor(pass, Some(columns_within(columns, [0, 0, u32::MAX, u32::MAX])));
            }
            // The host's part, numbered by its placeholder
            let host_part = listed.resources.backend();

            for copy in 0..=copies {
                let view = if picking {
                    views.picks.get(copy * ordinals + at).ok_or("a picking pass's views")?
                } else if copy == 0 {
                    views.view
                } else {
                    views
                        .copies
                        .get(copy - 1)
                        .ok_or("the views of the copies of the world")?
                };

                if let Some(part_number) = host_part {
                    host.draw(pass, part_number, part.pass, view);
                    continue;
                }

                let encoding = Encoding {
                    pipelines,
                    samples,
                    clipped: cuts(&node.clip),
                    view,
                };

                encode_list(
                    pass,
                    &mut stencil,
                    (listed.list, listed.resources),
                    (part.pass, &encoding),
                )?;
            }
            if columns.is_some() {
                stencil.scissor(pass, None);
            }
        }
    }

    Ok(())
}

/// What a list is encoded with: the pipelines made, the pass's samples and whether its view's volume cuts, its view's
/// uniforms (group 0 of the materials reading a view)
pub struct Encoding<'a, P: Pipelines> {
    /// The materials' pipelines, made for the pass beforehand (`MaterialPipelines::make`)
    pub pipelines: &'a MaterialPipelines<P>,
    /// Samples a pixel of the pass's attachments
    pub samples: u32,
    /// The view's clipping volume cuts something (`view::cuts`)
    pub clipped: bool,
    /// The view's uniforms
    pub view: &'a Buffer,
}

/// `list`'s draws in `at`, into `pass`: each run with its material's steps (the stencil prepared for each), each draw
/// with its mesh, groups and spans (of indices, or of instances bound from the first). A material whose pipelines
/// were not made for the pass is left out
///
/// # Errors
///
/// A stencil the backend cannot clear
pub fn encode_list<P: Pipelines>(
    pass: &mut impl RenderPass<P>,
    stencil: &mut StencilUse,
    (list, resources): (&DrawList, &dyn Resources),
    (at, encoding): (Pass, &Encoding<'_, P>),
) -> Result<(), String> {
    if !list.draws_in(at) {
        return Ok(());
    }

    let leveled = |stencil| matches!(stencil, Stencil::Level | Stencil::Leveled);
    // Each draw its reference: the levels', and the marks'
    let referenced = |stencil| {
        matches!(
            stencil,
            Stencil::Level
                | Stencil::Leveled
                | Stencil::Mark
                | Stencil::Marked
                | Stencil::MaskJoin
                | Stencil::MaskCleared
        )
    };

    if list
        .runs()
        .any(|(material, _)| material.steps(at).iter().any(|step| leveled(step.stencil)))
    {
        stencil.own(pass)?;
    }
    for (material, draws) in list.runs() {
        let clipped = encoding.clipped && material.clipped();
        let Some(made) = encoding.pipelines.find(material, at, (encoding.samples, clipped)) else {
            continue;
        };

        for (step_stencil, pipeline) in &made.pipelines {
            stencil.prepare(pass, *step_stencil)?;
            pass.set_pipeline(pipeline);
            for draw in draws {
                let (Some(mesh), Some(bindings)) = (resources.mesh(draw), resources.bindings(draw)) else {
                    continue;
                };

                encode_draw(
                    pass,
                    (&made.module, material, encoding.view),
                    (list, draw, &mesh, &bindings),
                    referenced(*step_stencil),
                );
            }
        }
    }

    Ok(())
}

/// One draw: its view at group 0 when its material reads one and its groups after, its instances, its stencil's
/// reference when `referenced`, then each span with its vertex buffers
fn encode_draw<P: Pipelines>(
    pass: &mut impl RenderPass<P>,
    (module, material, view): (&P::Module, Material, &Buffer),
    (list, draw, mesh, bindings): (&DrawList, &Draw, &Mesh<'_>, &draw::Bindings<'_>),
    referenced: bool,
) {
    let buffers = material.vertices().buffers;
    let stride = |k: usize| buffers.get(k).map_or(0, |b| u64::from(b.stride));
    let first = u32::from(material.view());

    if material.view() {
        pass.bind(module, 0, &Group::new(view, &[]));
    }
    for (index, group) in (first..).zip(bindings.groups()) {
        pass.bind(module, index, &group);
    }
    // Over indices, a second buffer's instances bound from the draw's first, drawn from 0; else the draw's own
    let instances = match mesh.instances.filter(|_| mesh.indices.is_some()) {
        Some(instances) => {
            pass.vertex_buffer(1, instances, u64::from(draw.instances.0) * stride(1));
            (0, draw.instances.1 - draw.instances.0)
        }
        None => (draw.instances.0, draw.instances.1 - draw.instances.0),
    };

    if referenced {
        pass.stencil_reference(u32::from(draw.reference));
    }
    // The last buffer whole (a model's features or skin, a 3D tile's features)
    if let Some(more) = mesh.more {
        let slot = u32::try_from(buffers.len().saturating_sub(1)).unwrap_or(0);

        pass.vertex_buffer(slot, more, 0);
    }
    // Over indices, the same vertices for every span
    if let Some(vertices) = mesh.vertices.filter(|_| mesh.indices.is_some()) {
        pass.vertex_buffer(0, vertices, 0);
    }
    for span in list.spans(draw) {
        if let Some(indices) = mesh.indices {
            pass.draw_indexed((indices, mesh.short), (span.first, span.end), instances);
        } else {
            // Instances alone from the span's first, a second buffer's too (a line's pieces in space, their
            // heights); none for a triangle over the screen
            let first = u64::from(span.first);

            if let Some(vertices) = mesh.vertices {
                pass.vertex_buffer(0, vertices, first * stride(0));
            }
            if let Some(second) = mesh.instances {
                pass.vertex_buffer(1, second, first * stride(1));
            }
            pass.draw(span.vertices, span.end - span.first);
        }
    }
}

/// The part of `rect` (x, y, width, height, device pixels) in a layer's `columns` (from and to, device pixels from the
/// left: `Layering::columns`)
#[must_use]
pub fn columns_within([from, to]: [f32; 2], [x, y, width, height]: [u32; 4]) -> [u32; 4] {
    let left = x.max(from.max(0.0) as u32);
    let right = x.saturating_add(width).min(to.max(0.0) as u32);

    [left, y, right.saturating_sub(left), height]
}

/// Samples a pixel of `node`'s pass: one in a target, the frame's else
const fn samples<V>(node: &Drawn<'_, V>, frame: u32) -> u32 {
    if node.target.is_some() { 1 } else { frame }
}

/// `uniforms` written, each in a buffer of `buffers`, made when there are too few
pub(super) fn write_views(
    memory: &dyn Gpu,
    buffers: &mut Vec<Buffer>,
    uniforms: impl IntoIterator<Item = ViewUniforms>,
) {
    for (k, uniforms) in uniforms.into_iter().enumerate() {
        write_view(memory, buffers, k, &uniforms);
    }
}

/// `uniforms` written in the buffer of `buffers` at `place`, made when `place` is one past the last
fn write_view(memory: &dyn Gpu, buffers: &mut Vec<Buffer>, place: usize, uniforms: &ViewUniforms) {
    if place == buffers.len() {
        buffers.push(memory.uniforms(size_of::<ViewUniforms>() as u64));
    }
    memory.write(&buffers[place], 0, bytemuck::bytes_of(uniforms));
}

#[cfg(test)]
mod tests {
    use super::one_draw_layer::{Layer, View, listed};
    use super::*;
    use crate::renderer::draw::{Bindings, Passes, Placeholder};
    use crate::renderer::graph::Layering;
    use crate::renderer::view::NO_CLIP;
    use crate::renderer::written_pass::{Named, Written, ground};
    use isard_rhi::memory::{Handle, Numbers, TargetFormat};

    /// A list of no draw, into a page
    struct Blank {
        list: DrawList,
        page: Image,
        clear_when_empty: bool,
    }

    impl Resources for Blank {
        fn mesh(&self, _: &Draw) -> Option<Mesh<'_>> {
            None
        }

        fn bindings(&self, _: &Draw) -> Option<Bindings<'_>> {
            None
        }

        fn offscreen(&self, _: &DrawList) -> Option<Target<'_>> {
            Some(Target {
                clear_when_empty: self.clear_when_empty,
                ..Target::new(vec![&self.page], None)
            })
        }
    }

    #[test]
    fn a_page_with_nothing_drawn_into_it_is_cleared_when_its_target_says_so() {
        let gpu = Numbers::default();
        let passes = |clear_when_empty, passes| {
            let mut list = DrawList::default();

            list.clear(passes);

            let blank = Blank {
                list,
                page: gpu.target(TargetFormat::Packed, (8, 8)).expect("a target"),
                clear_when_empty,
            };
            let view = View;
            let scene = Scene {
                layers: vec![(&blank.list, &blank as &dyn Resources).into()],
                ..Scene::of(&view)
            };

            off_frame(&scene, "pages").len()
        };
        let offscreen = Passes::NONE.with(Pass::Offscreen);

        assert_eq!(passes(true, offscreen), 1, "what its slot held before is cleared");
        assert_eq!(passes(false, offscreen), 0);
        assert_eq!(passes(true, Passes::NONE), 0, "a list not drawn off the frame");
    }

    #[test]
    fn a_layer_drawing_off_the_frame_its_own_node_before_it() {
        let gpu = Numbers::default();
        let made = |format| gpu.target(format, (8, 8)).expect("a target");
        let targets = (
            made(TargetFormat::Packed),
            made(TargetFormat::Packed),
            made(TargetFormat::DepthAlone),
        );
        let lit = Layer::new(Material::Points { lit: true }, Some(&targets));
        // Lit points without targets (a canvas past the GPU's largest texture): no node of theirs
        let without = Layer::new(Material::Points { lit: true }, None);
        let plain = Layer::new(Material::Points { lit: false }, None);

        let view = View;
        let scene = Scene {
            layers: vec![
                (&lit.list, &lit as &dyn Resources).into(),
                (&without.list, &without as &dyn Resources).into(),
                (&plain.list, &plain as &dyn Resources).into(),
            ],
            ..Scene::of(&view)
        };
        let targets_of_frame = Targets::default();
        let nodes = walk(&scene, &targets_of_frame);
        let off: Vec<&Drawn<View>> = nodes
            .iter()
            .filter(|n| n.parts.iter().any(|p| p.pass == Pass::Offscreen))
            .collect();
        let frame = nodes.iter().position(|n| n.target.is_none()).expect("the frame");
        let first_off = nodes
            .iter()
            .position(|n| n.parts.iter().any(|p| p.pass == Pass::Offscreen))
            .expect("an offscreen node");

        assert_eq!(off.len(), 1);
        assert_eq!(off[0].target.as_ref().map(|t| t.colors.len()), Some(2));
        assert!(first_off < frame, "drawn off the frame before it");
    }

    #[test]
    fn a_backends_part_in_its_place_in_the_passes_it_declares() {
        let gpu = Numbers::default();
        let mut targets = Targets::default();

        targets
            .prepare(&gpu, (8, 8), (false, true, false))
            .expect("the camera's depth");

        // The relief's ground in the depth's passes, a layer in none: only the first drawn into the camera's depth
        let ground = Placeholder::new(7, Passes::NONE.with(Pass::Depth));
        let idle = Placeholder::new(8, Passes::NONE);

        let view = View;
        let scene = Scene {
            layers: vec![
                (&ground.list, &ground as &dyn Resources).into(),
                (&idle.list, &idle as &dyn Resources).into(),
            ],
            ..Scene::of(&view)
        };
        let nodes = walk(&scene, &targets);
        let depth = nodes
            .iter()
            .find(|n| n.parts.iter().any(|p| p.pass == Pass::Depth))
            .expect("the camera's depth");
        let parts: Vec<Option<u32>> = depth.parts[0].lists.iter().map(|l| l.resources.backend()).collect();

        assert_eq!(parts, [Some(7)]);
    }

    #[test]
    fn the_solid_scene_is_drawn_from_the_camera_only_when_its_depth_is_read_or_copied() {
        let gpu = Numbers::default();
        let building = Layer::new(
            Material::Blocks {
                translucent: false,
                source: crate::renderer::draw::Blocks::Batches,
            },
            None,
        );
        let copy = Layer::new(Material::DepthCopy, None);
        // The copy's list in a frame that copies nothing
        let mut no_copy = Layer::new(Material::DepthCopy, None);

        no_copy.list.clear(Passes::NONE.with(Pass::Offscreen));

        let depth_drawn = |read: bool, copy: &Layer<'_>| {
            let mut targets = Targets::default();

            targets
                .prepare(&gpu, (8, 8), (false, true, false))
                .expect("the camera's depth");
            targets.read_camera_depth(read);
            assert_eq!(targets.depth_for_layers().is_some(), read);

            let mut scene = Scene::of(&View);

            scene.layers = vec![listed(&building)];
            scene.depth_copy = Some(listed(copy));

            walk(&scene, &targets)
                .iter()
                .any(|node| node.parts.iter().any(|part| part.pass == Pass::Depth))
        };

        assert!(!depth_drawn(false, &no_copy), "a frame of a move, nothing reading it");
        assert!(depth_drawn(false, &copy), "the first frame after the move copies it");
        assert!(depth_drawn(true, &no_copy), "the shadows, a label behind a building");
    }

    #[test]
    fn the_frame_draws_its_lists_on_the_copies_and_the_labels_in_their_place_without_a_sun() {
        let plain = Layer::new(Material::Points { lit: false }, None);
        let label = Layer::new(Material::Points { lit: false }, None);

        let view = View;
        let copies = [View];
        let laid = |layer: &'static str| Layering {
            above_shadows: layer == "label",
            columns: (layer == "label").then_some([0.0, 4.0]),
            ..Layering::PLAIN
        };
        let scene = Scene {
            copies: &copies,
            layers: vec![
                Listed {
                    layering: laid("plain"),
                    ..(&plain.list, &plain as &dyn Resources).into()
                },
                Listed {
                    layering: laid("label"),
                    ..(&label.list, &label as &dyn Resources).into()
                },
            ],
            ..Scene::of(&view)
        };
        let targets = Targets::default();
        let nodes = walk(&scene, &targets);
        let frame = nodes.iter().find(|n| n.target.is_none()).expect("the frame");

        // Without a sun nothing darkens the rest: the labels in their order, no part above the shadows
        assert_eq!(frame.parts.len(), 1);
        assert_eq!(frame.parts[0].copies.len(), 1);
        assert_eq!(frame.parts[0].lists.len(), 2);
        assert_eq!(frame.parts[0].lists[1].layering.columns, Some([0.0, 4.0]));
    }

    #[test]
    fn the_features_ids_are_drawn_on_the_copies_of_the_world_as_the_frame_is() {
        let gpu = Numbers::default();
        let picked = Layer::new(Material::Points { lit: false }, None);
        let view = View;
        let copies = [View, View];
        let scene = Scene {
            copies: &copies,
            layers: vec![(&picked.list, &picked as &dyn Resources).into()],
            ..Scene::of(&view)
        };
        let mut targets = Targets::default();

        // An effect reads the features' ids
        targets
            .prepare(&gpu, (8, 8), (false, false, true))
            .expect("the targets");

        let nodes = walk(&scene, &targets);
        let ids = nodes
            .iter()
            .find(|node| node.parts.iter().any(|part| part.pass == Pass::Pick))
            .expect("the ids' pass");

        assert_eq!(ids.parts[0].lists.len(), 1);
        assert_eq!(ids.parts[0].copies.len(), 2);

        // The effects read its colors alone: its depth, a canvas of it, is not written to memory
        let target = ids.target.as_ref().expect("the ids' target");

        assert!(target.keep_colors);
        assert!(!target.depth_ops.keep);
    }

    #[test]
    fn past_the_ordinals_of_the_alpha_channel_the_frame_is_drawn_without_the_features_ids() {
        let gpu = Numbers::default();
        let picked = Layer::new(Material::Points { lit: false }, None);
        let mut scene = Scene::of(&View);
        let mut targets = Targets::default();

        targets
            .prepare(&gpu, (8, 8), (false, false, true))
            .expect("the targets");
        scene.layers = vec![(&picked.list, &picked as &dyn Resources).into(); 255];

        let passes = |scene: &Scene<'_, View>| {
            walk(scene, &targets)
                .iter()
                .flat_map(|node| &node.parts)
                .map(|part| (part.pass, part.lists.len()))
                .collect::<Vec<_>>()
        };

        assert!(passes(&scene).contains(&(Pass::Pick, 255)));

        // The 256th layer
        scene.layers.push((&picked.list, &picked as &dyn Resources).into());

        let drawn = passes(&scene);

        assert!(drawn.contains(&(Pass::Color, 256)));
        assert!(!drawn.iter().any(|(pass, _)| *pass == Pass::Pick));
    }

    #[test]
    fn a_layer_of_the_swipe_is_drawn_in_its_columns_within_the_part_drawn() {
        let block = [90, 40, 21, 21];

        // The line at 100: on its left, on its right, a block wholly on the other side
        assert_eq!(columns_within([-1e9, 100.0], block), [90, 40, 10, 21]);
        assert_eq!(columns_within([100.0, 1e9], block), [100, 40, 11, 21]);
        assert_eq!(columns_within([-1e9, 50.0], block)[2], 0);
        assert_eq!(
            columns_within([300.0, 1e9], [0, 0, u32::MAX, u32::MAX]),
            [300, 0, 999_999_700, u32::MAX]
        );
    }

    #[test]
    fn a_draw_binds_its_view_and_groups_then_its_instances_from_its_first() {
        let gpu = Numbers::default();
        let resources = ground(&gpu);
        let view = gpu.uniforms(16);
        let material = Material::Ground { lifted: true };
        let mut list = DrawList::default();
        let mut pipelines = MaterialPipelines::default();

        list.clear(material.passes());
        list.push_instanced(material, (Handle(0), Handle(0)), (0, 6), (3, 5));
        pipelines
            .make(&Named, (material, Pass::Depth), (1, false))
            .expect("its pipelines");

        let mut pass = Written::default();
        let encoding = Encoding {
            pipelines: &pipelines,
            samples: 1,
            clipped: false,
            view: &view,
        };

        encode_list(
            &mut pass,
            &mut StencilUse::default(),
            (&list, &resources),
            (Pass::Depth, &encoding),
        )
        .expect("encoded");

        let stride = u64::from(material.vertices().buffers[1].stride);
        let step = &material.steps(Pass::Depth)[0];

        // The step's stencil prepared (no stencil: reference 0), its pipeline, then the draw
        assert_eq!(
            pass.0,
            [
                "reference 0".to_owned(),
                format!("pipeline {}/{}", step.vertex, step.fragment),
                "bind 0".to_owned(),
                "bind 1".to_owned(),
                format!("buffer 1 at {}", 3 * stride),
                "buffer 0 at 0".to_owned(),
                "indices 0..6, instances 0+2".to_owned(),
            ]
        );
    }

    #[test]
    fn a_material_whose_pipelines_were_not_made_is_left_out() {
        let gpu = Numbers::default();
        let resources = ground(&gpu);
        let view = gpu.uniforms(16);
        let material = Material::Ground { lifted: true };
        let mut list = DrawList::default();
        let pipelines = MaterialPipelines::<Named>::default();

        list.clear(material.passes());
        list.push_instanced(material, (Handle(0), Handle(0)), (0, 6), (3, 5));

        let mut pass = Written::default();
        let encoding = Encoding {
            pipelines: &pipelines,
            samples: 1,
            clipped: false,
            view: &view,
        };

        encode_list(
            &mut pass,
            &mut StencilUse::default(),
            (&list, &resources),
            (Pass::Depth, &encoding),
        )
        .expect("encoded");

        assert_eq!(pass.0, Vec::<String>::new());
    }

    /// A host that writes down what it is asked to draw: the part, the pass's kind, the view's uniforms
    #[derive(Default)]
    struct HostDrew(std::cell::RefCell<Vec<(u32, Pass, isard_rhi::memory::Object)>>);

    impl HostParts<Written> for HostDrew {
        fn draw(&self, _: &mut Written, part: u32, kind: Pass, view: &Buffer) {
            self.0.borrow_mut().push((part, kind, view.object()));
        }
    }

    #[test]
    fn a_host_s_part_in_a_picking_pass_is_drawn_with_its_ordinal_s_view_on_each_copy_of_the_world() {
        let gpu = Numbers::default();
        let resources = ground(&gpu);
        let frame_view = gpu.uniforms(16);
        // Two layers take an ordinal (the features' list and the host's part), drawn from the view and one copy
        let picks: Vec<Buffer> = (0..4).map(|_| gpu.uniforms(16)).collect();
        let features = Material::Circles;
        let mut list = DrawList::default();
        let mut pipelines = MaterialPipelines::default();

        list.clear(features.passes());
        list.push(features, (Handle(0), Handle(0)), &[(0, 6)]);
        pipelines
            .make(&Named, (features, Pass::Pick), (1, false))
            .expect("its pipelines");

        let own = Placeholder::new(7, Passes::NONE.with(Pass::Color).with(Pass::Pick));
        let node = Drawn {
            view: &(),
            off_camera: false,
            clip: NO_CLIP,
            target: None,
            parts: vec![Part {
                node: "ids",
                pass: Pass::Pick,
                lists: vec![
                    (&list, &resources as &dyn Resources).into(),
                    (&own.list, &own as &dyn Resources).into(),
                ],
                copies: &[()],
            }],
        };
        let views = NodeViews {
            view: &frame_view,
            picks: &picks,
            copies: &[],
        };
        let host = HostDrew::default();

        encode_node(&mut Written::default(), &node, views, (&pipelines, 1), &host).expect("encoded");

        // The second ordinal's view of the camera, then of the copy
        assert_eq!(
            host.0.into_inner(),
            [(7, Pass::Pick, picks[1].object()), (7, Pass::Pick, picks[3].object()),]
        );
    }
}
