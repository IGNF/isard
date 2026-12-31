//! A layer's draw list encoded into a render pass, on any backend of `isard-rhi` (`encode::RenderPass`): each run of
//! one material with its pipelines in the pass (`MaterialPipelines`, made from the material's description: its WGSL,
//! its vertices, its steps), the stencil prepared for each step (`StencilUse`), each draw with its view, its groups,
//! its vertex buffers and its spans. The layers' dispatches likewise into a compute pass (`encode::ComputePass`): each
//! with its kernel's pipeline (`KernelPipelines`), the view and its groups, its workgroups (`encode_dispatches`).
//!
//! Technique level: it knows the materials, the kernels and the lists, not the layers nor a GPU API; the backend turns
//! the commands into its own (`isard_rhi::wgpu::encode`, `isard_rhi::metal::encode`).

use super::compute::{DispatchList, Dispatched, Kernel};
use super::draw::{Draw, DrawList, Material, Mesh, Pass, Resources};
use super::{custom, draw};
use crate::shaders::Shader;
use isard_rhi::encode::{Attachments, ColorFormat, ComputePass, Pipelines, RenderPass};
use isard_rhi::memory::{Buffer, Group, TargetFormat};
use isard_rhi::pipeline::Stencil;

/// A material's module and its pipelines in a pass, into attachments of `samples` a pixel, cut or not
struct Made<P: Pipelines> {
    material: Material,
    pass: Pass,
    samples: u32,
    clipped: bool,
    module: P::Module,
    /// A pipeline per step, in turn
    pipelines: Vec<(Stencil, P::Pipeline)>,
}

/// The pipelines of the materials drawn so far, each made the first time it is drawn in a pass
pub struct MaterialPipelines<P: Pipelines> {
    made: Vec<Made<P>>,
}

impl<P: Pipelines> Default for MaterialPipelines<P> {
    fn default() -> Self {
        Self { made: Vec::new() }
    }
}

impl<P: Pipelines> MaterialPipelines<P> {
    /// `material`'s pipelines in `pass`, into attachments of `samples` a pixel, cut by the clipping volume when `clip`
    /// and its module reads it, made on `backend` unless made before
    ///
    /// # Errors
    ///
    /// A module the backend does not take, or a pipeline it does not make
    pub fn make(
        &mut self,
        backend: &P,
        (material, pass): (Material, Pass),
        (samples, clip): (u32, bool),
    ) -> Result<(), String> {
        let clipped = clip && material.clipped();

        if self.find(material, pass, (samples, clipped)).is_some() {
            return Ok(());
        }

        let constants: Vec<(&str, f64)> = material
            .constants()
            .iter()
            .copied()
            .chain(
                material
                    .clipped()
                    .then_some(("CLIPPED", if clipped { 1.0 } else { 0.0 })),
            )
            .collect();
        let module = backend.module(&material.shader().source(), &material.reflected(), &constants)?;
        // A layer's targets off the frame: its colors and its depth or none (`Material::offscreen`); a scene's depth
        // its depth packed in a color (`view.wgsl`'s `fragment_depth`), the picking pass its features' numbers, the
        // frame its colors; each over a depth and its stencil
        let (colors, depth): (Vec<ColorFormat>, Option<TargetFormat>) = match pass {
            Pass::Offscreen => {
                let offscreen = material.offscreen();

                (offscreen.colors.to_vec(), offscreen.depth)
            }
            Pass::Depth => (
                vec![ColorFormat::Target(TargetFormat::Packed)],
                Some(TargetFormat::Depth),
            ),
            Pass::Pick => (vec![ColorFormat::Rgba8], Some(TargetFormat::Depth)),
            Pass::Color | Pass::Lights => (vec![ColorFormat::Frame], Some(TargetFormat::Depth)),
        };
        let attachments = Attachments {
            colors: &colors,
            depth,
            samples,
        };
        let pipelines = material
            .steps(pass)
            .iter()
            .map(|step| {
                Ok((
                    step.stencil,
                    backend.pipeline(&module, material.vertices(), attachments, step)?,
                ))
            })
            .collect::<Result<_, String>>()?;

        self.made.push(Made {
            material,
            pass,
            samples,
            clipped,
            module,
            pipelines,
        });

        Ok(())
    }

    /// Lets go the pipelines of the custom materials no layer holds any more (`custom::in_use`), made again if one
    /// comes back
    pub fn sweep_custom(&mut self) {
        self.made.retain(|made| match made.material {
            Material::Custom(id) => custom::in_use(id),
            _ => true,
        });
    }

    fn find(&self, material: Material, pass: Pass, (samples, clipped): (u32, bool)) -> Option<&Made<P>> {
        self.made
            .iter()
            .find(|m| m.material == material && m.pass == pass && m.samples == samples && m.clipped == clipped)
    }
}

/// The compute kernels' modules and pipelines made so far, each made the first time it is dispatched, plain or cut by
/// the clipping volume (`Kernel::clipped`); the kernels of one module share it
pub struct KernelPipelines<P: Pipelines> {
    /// Each module, by its shader and whether it is cut
    modules: Vec<(Shader<'static>, bool, P::Module)>,
    /// Each kernel's pipeline, whether it is cut, and its module's place in `modules`
    kernels: Vec<(Kernel, bool, usize, P::Kernel)>,
}

impl<P: Pipelines> Default for KernelPipelines<P> {
    fn default() -> Self {
        Self {
            modules: Vec::new(),
            kernels: Vec::new(),
        }
    }
}

impl<P: Pipelines> KernelPipelines<P> {
    /// The pipelines of `lists`' kernels, cut by the clipping volume when `clip` and the kernel reads it, made on
    /// `backend` unless made before
    ///
    /// # Errors
    ///
    /// A module the backend does not take, or a kernel it does not make
    pub fn make(&mut self, backend: &P, lists: &[(&DispatchList, &dyn Dispatched)], clip: bool) -> Result<(), String> {
        for dispatch in lists.iter().flat_map(|(list, _)| list.iter()) {
            let kernel = dispatch.kernel;
            let clipped = clip && kernel.clipped();

            if self.find(kernel, clipped).is_some() {
                continue;
            }

            let shader = kernel.shader();
            let made = self.modules.iter().position(|(s, c, _)| *s == shader && *c == clipped);
            let module = if let Some(module) = made {
                module
            } else {
                let reflected = crate::shaders::reflected::reflected(&shader)
                    .unwrap_or_else(|| unreachable!("a kernel's module is in shaders/reflected.rs"));
                let constants = [("CLIPPED", if clipped { 1.0 } else { 0.0 })];
                let module = backend.module(&shader.source(), &reflected, &constants)?;

                self.modules.push((shader, clipped, module));
                self.modules.len() - 1
            };
            let pipeline = backend.kernel(&self.modules[module].2, kernel.entry())?;

            self.kernels.push((kernel, clipped, module, pipeline));
        }

        Ok(())
    }

    /// `kernel`'s module and pipeline, plain or cut
    fn find(&self, kernel: Kernel, clipped: bool) -> Option<(&P::Module, &P::Kernel)> {
        self.kernels
            .iter()
            .find(|(k, c, ..)| *k == kernel && *c == clipped)
            .map(|(_, _, module, pipeline)| (&self.modules[*module].2, pipeline))
    }
}

/// `lists`' dispatches into `pass` in turn: each with its kernel's pipeline (made beforehand: `KernelPipelines::make`,
/// cut when `clipped` and the kernel reads the clipping volume), the view's uniforms `view` at group 0, its groups from
/// 1 (`Dispatched::groups`), its workgroups. A dispatch whose kernel was not made or whose groups are gone is left out
pub fn encode_dispatches<P: Pipelines>(
    pass: &mut impl ComputePass<P>,
    lists: &[(&DispatchList, &dyn Dispatched)],
    (kernels, clipped, view): (&KernelPipelines<P>, bool, &Buffer),
) {
    for (list, dispatched) in lists {
        for dispatch in list.iter() {
            let kernel = dispatch.kernel;
            let (Some((module, pipeline)), Some(groups)) = (
                kernels.find(kernel, clipped && kernel.clipped()),
                dispatched.groups(dispatch),
            ) else {
                continue;
            };

            pass.set_kernel(pipeline);
            pass.bind(module, 0, &Group::new(view, &[]));
            for (index, group) in (1..).zip(&groups) {
                pass.bind(module, index, group);
            }
            pass.dispatch(dispatch.workgroups);
        }
    }
}

/// What a pass has done with its stencil: whether references marked it (`Stencil::Once`), and the last given
#[derive(Clone, Copy, Debug, Default)]
pub struct StencilUse {
    marked: bool,
    reference: u32,
    /// The part of the target the pass draws into (None: all of it), and the part its layer does (`scissor`)
    whole: Option<[u32; 4]>,
    scissor: Option<[u32; 4]>,
}

impl StencilUse {
    /// The stencil of a pass drawing into `block` alone
    #[must_use]
    pub fn within(block: [u32; 4]) -> Self {
        Self {
            whole: Some(block),
            scissor: Some(block),
            ..Self::default()
        }
    }

    /// The next draws in `rect` of the pass's target alone (a layer in its columns of the swipe); None: all of it
    pub fn scissor<P: Pipelines>(&mut self, pass: &mut impl RenderPass<P>, rect: Option<[u32; 4]>) {
        pass.scissor(rect);
        self.scissor = rect;
    }

    /// The stencil prepared for a run of `stencil`'s step: a reference of its own for `Stencil::Once` (the stencil
    /// cleared after 255 of them)
    fn prepare<P: Pipelines>(&mut self, pass: &mut impl RenderPass<P>, stencil: Stencil) -> Result<(), String> {
        match stencil {
            Stencil::Once => {
                if self.reference == 255 {
                    self.clear(pass)?;
                }
                self.reference += 1;
                self.marked = true;
                pass.stencil_reference(self.reference);
            }
            Stencil::None | Stencil::Clear => pass.stencil_reference(0),
            // Each draw's reference (`Draw::reference`), the stencil the layer's own (`own`) or its pass's
            Stencil::Level
            | Stencil::Leveled
            | Stencil::Mark
            | Stencil::Marked
            | Stencil::MaskCount
            | Stencil::MaskJoin
            | Stencil::MaskCleared => {}
        }

        Ok(())
    }

    /// A clear stencil for a layer leaving its own values in it (`Stencil::Level`: the finest level of 3D Tiles drawn
    /// at each pixel): the next layer asking for the stencil gets it cleared
    fn own<P: Pipelines>(&mut self, pass: &mut impl RenderPass<P>) -> Result<(), String> {
        if self.marked {
            self.clear(pass)?;
        }
        self.marked = true;
        // The next `Stencil::Once` clears it again
        self.reference = 255;

        Ok(())
    }

    /// Clears the stencil wherever the pass draws, not in the columns of the layer asking for it alone: the next layer,
    /// in others, takes it as clear
    fn clear<P: Pipelines>(&mut self, pass: &mut impl RenderPass<P>) -> Result<(), String> {
        let narrowed = self.scissor != self.whole;

        if narrowed {
            pass.scissor(self.whole);
        }
        pass.clear_stencil()?;
        if narrowed {
            pass.scissor(self.scissor);
        }
        self.marked = false;
        self.reference = 0;

        Ok(())
    }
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
pub fn takes_ordinal(listed: &super::graph::Listed<'_>) -> bool {
    listed.resources.backend().is_some() || draws_colors(listed.list, Pass::Pick)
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

/// The part of `rect` (x, y, width, height, device pixels) in a layer's `columns` (from and to, device pixels from the
/// left: `Layering::columns`)
#[must_use]
pub fn columns_within([from, to]: [f32; 2], [x, y, width, height]: [u32; 4]) -> [u32; 4] {
    let left = x.max(from.max(0.0) as u32);
    let right = x.saturating_add(width).min(to.max(0.0) as u32);

    [left, y, right.saturating_sub(left), height]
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
    node: &super::graph::Drawn<'_, View>,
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
                    clipped: super::view::cuts(&node.clip),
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

#[cfg(test)]
mod tests {
    use super::*;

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

    use crate::renderer::draw::{Bindings, Draw, Mesh, Resources};
    use isard_rhi::memory::{BufferUse, Gpu, Handle, Numbers};
    use isard_rhi::reflect::Reflected;

    /// Pipelines that are their step's entry points, made of nothing
    struct Named;

    impl Pipelines for Named {
        type Module = ();
        type Pipeline = String;
        type Kernel = String;

        fn module(&self, _: &str, _: &Reflected, _: &[(&str, f64)]) -> Result<(), String> {
            Ok(())
        }

        fn pipeline(
            &self,
            (): &(),
            _: isard_rhi::pipeline::Vertices,
            _: Attachments<'_>,
            step: &isard_rhi::pipeline::Step,
        ) -> Result<String, String> {
            Ok(format!("{}/{}", step.vertex, step.fragment))
        }

        fn kernel(&self, (): &(), entry: &str) -> Result<String, String> {
            Ok(entry.to_owned())
        }
    }

    /// A compute pass that writes down its commands
    #[derive(Default)]
    struct Recorded(Vec<String>);

    impl ComputePass<Named> for Recorded {
        fn set_kernel(&mut self, kernel: &String) {
            self.0.push(format!("kernel {kernel}"));
        }

        fn bind(&mut self, (): &(), index: u32, _: &Group<'_>) {
            self.0.push(format!("bind {index}"));
        }

        fn dispatch(&mut self, [x, y, z]: [u32; 3]) {
            self.0.push(format!("dispatch {x} {y} {z}"));
        }
    }

    /// A layer's dispatches binding one buffer in each of their groups, except those of handle 1 (gone)
    struct Splats {
        buffer: Buffer,
    }

    impl Dispatched for Splats {
        fn groups(
            &self,
            dispatch: &crate::renderer::compute::Dispatch,
        ) -> Option<[Group<'_>; crate::renderer::compute::KERNEL_GROUPS]> {
            (dispatch.bindings != Handle(1)).then(|| std::array::from_fn(|_| Group::new(&self.buffer, &[])))
        }
    }

    /// A pass that writes down its commands
    #[derive(Default)]
    struct Written(Vec<String>);

    impl RenderPass<Named> for Written {
        fn set_pipeline(&mut self, pipeline: &String) {
            self.0.push(format!("pipeline {pipeline}"));
        }

        fn bind(&mut self, (): &(), index: u32, _: &Group<'_>) {
            self.0.push(format!("bind {index}"));
        }

        fn vertex_buffer(&mut self, slot: u32, _: &Buffer, offset: u64) {
            self.0.push(format!("buffer {slot} at {offset}"));
        }

        fn draw_indexed(&mut self, _: (&Buffer, bool), (first, end): (u32, u32), (base, count): (u32, u32)) {
            self.0.push(format!("indices {first}..{end}, instances {base}+{count}"));
        }

        fn draw(&mut self, (first, end): (u32, u32), count: u32) {
            self.0.push(format!("vertices {first}..{end} x{count}"));
        }

        fn stencil_reference(&mut self, reference: u32) {
            self.0.push(format!("reference {reference}"));
        }

        fn clear_stencil(&mut self) -> Result<(), String> {
            self.0.push("clear stencil".to_owned());
            Ok(())
        }

        fn scissor(&mut self, rect: Option<[u32; 4]>) {
            self.0.push(format!("scissor {rect:?}"));
        }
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
    fn a_layer_in_its_columns_of_the_swipe_clears_the_stencil_of_the_whole_frame() {
        let (left, right) = ([0, 0, 50, 100], [50, 0, 50, 100]);
        let mut pass = Written::default();
        let mut stencil = StencilUse::default();

        // 3D Tiles on the left leave their levels in the stencil, translucent lines on the right ask for it clear
        stencil.scissor(&mut pass, Some(left));
        stencil.own(&mut pass).unwrap();
        stencil.scissor(&mut pass, Some(right));
        stencil.prepare(&mut pass, Stencil::Once).unwrap();

        let cleared = pass.0.iter().position(|c| c.contains("clear")).expect("cleared");

        assert_eq!(pass.0[cleared - 1], "scissor None");
        assert_eq!(pass.0[cleared + 1], format!("scissor {:?}", Some(right)));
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
    fn a_dispatch_binds_the_view_then_its_groups_and_one_whose_groups_are_gone_is_left_out() {
        let gpu = Numbers::default();
        let view = gpu.uniforms(16);
        let splats = Splats {
            buffer: gpu.uniforms(16),
        };
        let mut list = DispatchList::default();
        let mut kernels = KernelPipelines::default();

        list.push(Kernel::SplatsCount, Handle(0), [3, 1, 1]);
        list.push(Kernel::SplatsProject, Handle(1), [3, 1, 1]);
        list.push(Kernel::SplatsProject, Handle(2), [2, 1, 1]);

        let lists: [(&DispatchList, &dyn Dispatched); 1] = [(&list, &splats)];

        kernels.make(&Named, &lists, true).expect("its kernels");

        let mut pass = Recorded::default();

        encode_dispatches(&mut pass, &lists, (&kernels, true, &view));

        // The kernels of one module share it: one made for the sort's, one cut for the projection's
        assert_eq!(kernels.modules.len(), 2);
        assert_eq!(
            pass.0,
            [
                "kernel count",
                "bind 0",
                "bind 1",
                "bind 2",
                "bind 3",
                "dispatch 3 1 1",
                "kernel project",
                "bind 0",
                "bind 1",
                "bind 2",
                "bind 3",
                "dispatch 2 1 1",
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
