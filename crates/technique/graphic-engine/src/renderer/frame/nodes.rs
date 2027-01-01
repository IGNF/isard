//! The frame's nodes (`graph::Drawn`, what `frame::walk` gives) drawn on any backend of `isard-rhi`. In the file's order:
//!
//! - `Renderer::draw_with` is the frame: the views' uniforms written and the materials' pipelines made (`prepare`), then
//!   each node's pass begun, into its targets or the frame (`encode`), the page's effects over the frame;
//! - `encode_node` encodes a node's lists into its pass, `encode_list` a list's draws, a run of one material after the
//!   other, `encode_draw` one draw: its view, its groups, its vertex buffers, its spans.
//!
//! Besides the frame: the nodes drawn off it (a probe's depth, the ground's pages), the layers' dispatches, the picking
//! pass. The pipelines are made in `renderer::pipelines`, the stencil shared by the lists of a pass is
//! `renderer::stencil`'s.
//!
//! Written once over `isard_rhi::encode::Backend` and compiled for each: no call per draw goes through a pointer. It
//! knows the materials and the lists, not the layers nor a GPU API; the backend turns the commands into its own
//! (`isard_rhi::wgpu::encode`, `isard_rhi::metal::encode`).

use crate::renderer::compute::{DispatchList, Dispatched};
use crate::renderer::draw::{self, Draw, DrawList, Material, Mesh, Pass, Resources};
use crate::renderer::effects::{self, EffectDraw};
use crate::renderer::graph::{self, Drawn, Listed, timed_part};
use crate::renderer::picking::{self, Block};
use crate::renderer::pipelines::{KernelPipelines, MaterialPipelines, encode_dispatches};
use crate::renderer::stencil::StencilUse;
use crate::renderer::view::{Clip, Uniforms, ViewUniforms, cuts};
use crate::shaders::Shader;
use isard_rhi::encode::{Attachments, Backend, ColorFormat, Commands, Pipelines, RenderPass, TimedPart};
use isard_rhi::memory::{Buffer, Gpu, Group, Image, Read};
use isard_rhi::pipeline::{Stencil, Topology, Vertices, Winding};

/// An effect of the page (`effects::Effects`' id of it), its module and its pipeline
struct Effect<P: Pipelines> {
    id: u32,
    module: P::Module,
    pipeline: P::Pipeline,
}

/// What the frames are drawn with, kept from one to the next: the pipelines made so far, the views' uniforms, the
/// targets of the picking pass and of the effects
pub struct Renderer<B: Backend> {
    materials: MaterialPipelines<B::Pipelines>,
    kernels: KernelPipelines<B::Pipelines>,
    effects: Vec<Effect<B::Pipelines>>,
    /// The views' uniforms: one for each view the frame's nodes are drawn from, written once a frame
    views: Vec<Buffer>,
    /// For each node of the frame, in turn, its view's place in `views`
    node_views: Vec<usize>,
    /// One a layer picked, its ordinal in it
    pick_views: Vec<Buffer>,
    /// One a copy of the world the frame reaches besides its view (`Part::copies`)
    copy_views: Vec<Buffer>,
    /// The kernels' own
    dispatch_views: Vec<Buffer>,
    pick_target: Option<picking::Target>,
    /// The images the effects pass from one to the next, the frame drawn into the first, and their size
    effect_images: ((u32, u32), Vec<Image>),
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

    /// What is under a screen point: the pickable `layers` drawn in the picking pass (`Pass::Pick`), each feature in
    /// the color of its number and its layer's ordinal (its place in `layers`, from 1) in alpha, over the relief's
    /// depth (`ground`: the hills hide what lies behind them), into the picking target of `size`; the pixels of `block`
    /// on their way back through the memory (`Gpu::take`, then `Block::hit`). Drawn from `view`, cut by `clip`, and
    /// again from each of the `copies` of the world for the lists that repeat on them (`Layering::repeats`)
    ///
    /// # Errors
    ///
    /// More layers than ordinals, a module or a pipeline the backend does not make
    pub fn pick<V: Uniforms>(
        &mut self,
        backend: &B,
        views: (&V, &[V], &Clip),
        lists: (Option<graph::Listed<'_>>, &[graph::Listed<'_>]),
        pixels: ((u32, u32), &Block),
    ) -> Result<Read, String> {
        self.pick_with(backend, views, lists, pixels, &())
    }

    /// `pick`, the layers the host draws itself (`draw::Placeholder`, in their place among `layers`) drawn by `host`
    ///
    /// # Errors
    ///
    /// As `pick`
    pub fn pick_with<'f, V: Uniforms, H>(
        &mut self,
        backend: &'f B,
        (view, copies, clip): (&V, &[V], &Clip),
        (ground, layers): (Option<graph::Listed<'_>>, &[graph::Listed<'_>]),
        (size, block): ((u32, u32), &Block),
        host: &H,
    ) -> Result<Read, String>
    where
        H: for<'p> HostParts<<B::Commands<'f> as Commands<B::Pipelines>>::Pass<'p>>,
    {
        let memory = backend.memory();
        let clipped = cuts(clip);

        write_pick_views(
            memory,
            &mut self.pick_views,
            (std::iter::once(view).chain(copies), clip),
            layers.len(),
        )?;
        for (material, _) in ground.iter().chain(layers).flat_map(|listed| listed.list.runs()) {
            self.materials
                .make(backend.pipelines(), (material, Pass::Pick), (1, clipped))?;
        }

        let target = picking::Target::at(&mut self.pick_target, memory, size)?;
        let mut commands = backend.commands()?;
        let (views, materials) = (&self.pick_views, &self.materials);
        // The views written for one copy of the world: one a layer, one at least
        let ordinals = layers.len().max(1);

        picking::draw_pass(&mut commands, target, block, |pass| {
            // One for the whole pass: a layer leaving its own values in the stencil (a 3D Tiles layer, its tiles'
            // levels) has it cleared for the next
            let mut stencil = StencilUse::within(block.rect());
            // The relief's depth drawn with the first layer's views, each layer with its own
            let drawn = ground
                .iter()
                .map(|ground| (ground, 0))
                .chain(layers.iter().enumerate().map(|(place, layer)| (layer, place)));

            for (listed, place) in drawn {
                // A layer of the swipe in the columns it shows in, within the block
                let shown = listed
                    .layering
                    .columns
                    .map_or(block.rect(), |columns| columns_within(columns, block.rect()));

                if shown[2] == 0 {
                    continue;
                }
                stencil.scissor(pass, Some(shown));

                let repeated = if listed.layering.repeats { copies.len() } else { 0 };

                for copy in 0..=repeated {
                    let view = views.get(copy * ordinals + place).ok_or("a picking pass's views")?;

                    if let Some(part) = listed.resources.backend() {
                        host.draw(pass, part, Pass::Pick, view);
                        continue;
                    }

                    let encoding = Encoding {
                        pipelines: materials,
                        samples: 1,
                        clipped,
                        view,
                    };

                    encode_list(
                        pass,
                        &mut stencil,
                        (listed.list, listed.resources),
                        (Pass::Pick, &encoding),
                    )?;
                }
            }

            Ok(())
        })?;

        let read = target.read(memory, block);

        backend.submit(commands)?;

        Ok(read)
    }

    /// Runs `lists`' dispatches, before the frames drawn after them: each kernel with `view`'s uniforms, cut by `clip`
    /// when it reads the clipping volume
    ///
    /// # Errors
    ///
    /// A module or a kernel the backend does not make
    pub fn dispatch<V: Uniforms>(
        &mut self,
        backend: &B,
        (view, clip): (&V, &Clip),
        lists: &[(&DispatchList, &dyn Dispatched)],
    ) -> Result<(), String> {
        if lists.iter().all(|(list, _)| list.is_empty()) {
            return Ok(());
        }

        let cut = cuts(clip);

        self.kernels.make(backend.pipelines(), lists, cut)?;
        write_views(
            backend.memory(),
            &mut self.dispatch_views,
            [view.uniforms((0, false), clip)],
        );

        let mut commands = backend.commands()?;

        commands.compute(|pass| encode_dispatches(pass, lists, (&self.kernels, cut, &self.dispatch_views[0])))?;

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

    /// The pipelines of `effects`, each made the first time it is drawn, and the images they pass from one to the next
    fn prepare_effects(&mut self, backend: &B, effects: &[EffectDraw<'_>]) -> Result<(), String> {
        let (size, images) = &mut self.effect_images;

        if *size != backend.size() {
            *size = backend.size();
            images.clear();
        }
        // Those of effects taken off let go
        images.truncate(effects.len().min(2));
        while images.len() < effects.len().min(2) {
            images.push(backend.frame_image());
        }
        for draw in effects {
            if !self.effects.iter().any(|effect| effect.id == draw.id) {
                self.make_effect(backend, draw.id, draw.source)?;
            }
        }

        Ok(())
    }

    /// Makes the pipeline of effect `id` from its WGSL `source`, once: when the effect is added, for a backend that
    /// reports then what does not compile, or else the first time it is drawn
    ///
    /// # Errors
    ///
    /// A name of the engine's declared again, a module or a pipeline the backend does not make
    pub fn make_effect(&mut self, backend: &B, id: u32, source: &str) -> Result<(), String> {
        Shader::Effect(source).check_names()?;

        let pipelines = backend.pipelines();
        let module = pipelines.module(&Shader::Effect(source).source(), &effects::reflected(), &[])?;
        let screen = Vertices {
            buffers: &[],
            topology: Topology::Triangles,
            front: Winding::Counterclockwise,
            cull: false,
        };
        let attachments = Attachments {
            colors: &[ColorFormat::Frame],
            depth: None,
            samples: 1,
        };

        self.effects.push(Effect {
            id,
            pipeline: pipelines.pipeline(&module, screen, attachments, &effects::STEP)?,
            module,
        });

        Ok(())
    }

    /// Lets go of the pipeline of effect `id`, removed from the page
    pub fn forget_effect(&mut self, id: u32) {
        self.effects.retain(|effect| effect.id != id);
    }

    /// The `effects` in turn: each from the last one's image (the frame's for the first) into the other, the last one
    /// into the frame's output; each pass counted to the effects when the frame's parts are `timed`
    fn encode_effects<C: Commands<B::Pipelines>>(
        &self,
        commands: &mut C,
        effects: &[EffectDraw<'_>],
        (view, timed): (&Buffer, bool),
    ) -> Result<(), String> {
        let images = &self.effect_images.1;

        for (k, draw) in effects.iter().enumerate() {
            if timed {
                commands.time_next(TimedPart {
                    kind: graph::timed::EFFECTS,
                    item: None,
                });
            }

            let effect = self
                .effects
                .iter()
                .find(|effect| effect.id == draw.id)
                .ok_or("an effect's pipeline not made")?;
            let input = images[k % 2].object();

            if k + 1 == effects.len() {
                commands.output_pass(|pass| encode_effect(pass, effect, (view, draw), input))?;
            } else {
                let target = [&images[(k + 1) % 2]];

                commands.pass(&effects::pass_into(&target), |pass| {
                    encode_effect(pass, effect, (view, draw), input);
                })?;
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

/// Whether `list` draws colors in `pass` (in a picking pass: a layer's features, not the relief's depth alone): such a
/// list takes the next ordinal of the picking pass's views
#[must_use]
pub fn draws_colors(list: &DrawList, pass: Pass) -> bool {
    list.runs()
        .any(|(material, _)| material.steps(pass).iter().any(|step| step.colors))
}

/// Whether `listed` takes the next ordinal of a picking pass's views: a layer drawing colors there, or a part the host
/// draws there itself (`HostParts`); the relief's depth alone takes none
#[must_use]
pub fn takes_ordinal(listed: &Listed<'_>) -> bool {
    listed.resources.backend().is_some() || draws_colors(listed.list, Pass::Pick)
}

/// The part of `rect` (x, y, width, height, device pixels) in a layer's `columns` (from and to, device pixels from the
/// left: `Layering::columns`)
#[must_use]
pub fn columns_within([from, to]: [f32; 2], [x, y, width, height]: [u32; 4]) -> [u32; 4] {
    let left = x.max(from.max(0.0) as u32);
    let right = x.saturating_add(width).min(to.max(0.0) as u32);

    [left, y, right.saturating_sub(left), height]
}

/// One effect over the whole pass, reading `input`
fn encode_effect<P: Pipelines>(
    pass: &mut impl RenderPass<P>,
    effect: &Effect<P>,
    (view, draw): (&Buffer, &EffectDraw<'_>),
    input: isard_rhi::memory::Object,
) {
    pass.set_pipeline(&effect.pipeline);
    pass.bind(&effect.module, 0, &Group::new(view, &[]));
    pass.bind(&effect.module, 1, &draw.group(input));
    pass.draw((0, 3), 1);
}

/// Samples a pixel of `node`'s pass: one in a target, the frame's else
const fn samples<V>(node: &Drawn<'_, V>, frame: u32) -> u32 {
    if node.target.is_some() { 1 } else { frame }
}

/// `uniforms` written, each in a buffer of `buffers`, made when there are too few
fn write_views(memory: &dyn Gpu, buffers: &mut Vec<Buffer>, uniforms: impl IntoIterator<Item = ViewUniforms>) {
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

/// The uniforms of a picking pass drawn from each of `views` in turn: for each, one for each of `layers` layers with
/// its ordinal, from 1; one at least, the relief's depth's
fn write_pick_views<'v, V: Uniforms + 'v>(
    memory: &dyn Gpu,
    buffers: &mut Vec<Buffer>,
    (views, clip): (impl IntoIterator<Item = &'v V>, &Clip),
    layers: usize,
) -> Result<(), String> {
    let last = u8::try_from(layers.max(1)).map_err(|_| "more than 255 layers picked")?;

    write_views(
        memory,
        buffers,
        views
            .into_iter()
            .flat_map(|view| (1..=last).map(move |ordinal| view.uniforms((ordinal, false), clip))),
    );

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::renderer::draw::Bindings;
    use crate::renderer::stencil::tests::{Named, Written};
    use isard_rhi::memory::{BufferUse, Handle, Numbers};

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

    /// The ground's tiles over a grid: vertices, indices, instances and the ground's uniforms
    struct Ground {
        buffers: [Buffer; 4],
    }

    impl Resources for Ground {
        fn mesh(&self, _: &Draw) -> Option<Mesh<'_>> {
            Some(Mesh {
                vertices: Some(&self.buffers[0]),
                indices: Some(&self.buffers[1]),
                instances: Some(&self.buffers[2]),
                more: None,
                short: false,
            })
        }

        fn bindings(&self, _: &Draw) -> Option<Bindings<'_>> {
            Some(Bindings::Ground {
                ground: Group::new(&self.buffers[3], &[]),
            })
        }
    }

    fn ground(gpu: &Numbers) -> Ground {
        Ground {
            buffers: [
                gpu.buffer(BufferUse::Vertices, &[0; 16]),
                gpu.buffer(BufferUse::Indices, &[0; 16]),
                gpu.buffer(BufferUse::Instances, &[0; 16]),
                gpu.uniforms(16),
            ],
        }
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
        use crate::renderer::draw::{Passes, Placeholder};
        use crate::renderer::graph::{Drawn, Part};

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
            clip: crate::renderer::view::NO_CLIP,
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
