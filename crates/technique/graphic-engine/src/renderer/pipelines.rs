//! The pipelines of what the renderer draws, kept from one frame to the next: a material's in each pass
//! (`MaterialPipelines`, made from the material's description: its WGSL, its vertices, its steps), a compute kernel's
//! (`KernelPipelines`). The layers' dispatches are encoded here, each with its kernel's pipeline, the view and its
//! groups, its workgroups (`encode_dispatches`).

use super::compute::{DispatchList, Dispatched, Kernel};
use super::custom;
use super::draw::{Material, Pass};
use crate::shaders::Shader;
use isard_rhi::encode::{Attachments, ColorFormat, ComputePass, Pipelines};
use isard_rhi::memory::{Buffer, Group, TargetFormat};
use isard_rhi::pipeline::Stencil;

/// A material's module and its pipelines in a pass, into attachments of `samples` a pixel, cut or not
pub(crate) struct Made<P: Pipelines> {
    material: Material,
    pass: Pass,
    samples: u32,
    clipped: bool,
    /// Its module, as the passes bind its groups
    pub(crate) module: P::Module,
    /// A pipeline per step, in turn
    pub(crate) pipelines: Vec<(Stencil, P::Pipeline)>,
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

    /// `material`'s pipelines in `pass`, into attachments of `samples` a pixel, cut or not; None when they were not made
    pub(crate) fn find(&self, material: Material, pass: Pass, (samples, clipped): (u32, bool)) -> Option<&Made<P>> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::renderer::stencil::tests::Named;
    use isard_rhi::memory::{Gpu, Handle, Numbers};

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
}
