//! A frame's compute work, said in plain types as the draws are (`DrawList`): the kernels a layer dispatches before
//! the frame's passes (a tile's Gaussian splats sorted back to front, then projected), each with the groups it binds
//! (after the view's, group 0) and its workgroups. A backend encodes the list with the pipelines of its kernels, made
//! from the same WGSL (`Kernel::shader`, `Kernel::entry`); `Renderer::dispatch` runs the lists.

use super::frame::{Renderer, write_views};
use super::pipelines::encode_dispatches;
use super::view::{Clip, Uniforms, cuts};
use crate::shaders::Shader;
use isard_rhi::encode::{Backend, Commands};
use isard_rhi::memory::{Group, Handle};

/// The invocations of a kernel's workgroup (`@workgroup_size` of every kernel here)
pub const WORKGROUP: u32 = 256;

/// A compute kernel: a shader's entry point
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kernel {
    /// A tile's splats' bins emptied (`sort.wgsl`'s `clear`)
    SplatsClear,
    /// Each splat's bin (its depth along the view) counted (`count`)
    SplatsCount,
    /// The bins' counts turned into their first places (`scan`: one workgroup)
    SplatsScan,
    /// Each splat at its bin's next place: their order back to front (`place`)
    SplatsPlace,
    /// Each splat projected once, in the order drawn (`splats.wgsl`'s `project`)
    SplatsProject,
}

impl Kernel {
    /// Every kernel
    pub const ALL: [Self; 5] = [
        Self::SplatsClear,
        Self::SplatsCount,
        Self::SplatsScan,
        Self::SplatsPlace,
        Self::SplatsProject,
    ];

    /// Its module
    #[must_use]
    pub const fn shader(self) -> Shader<'static> {
        Shader::Tiles3d { projected: true }
    }

    /// Its entry point
    #[must_use]
    pub const fn entry(self) -> &'static str {
        match self {
            Self::SplatsClear => "clear",
            Self::SplatsCount => "count",
            Self::SplatsScan => "scan",
            Self::SplatsPlace => "place",
            Self::SplatsProject => "project",
        }
    }

    /// Whether it reads the clipping volume (its variant cut by it: the `CLIPPED` constant)
    #[must_use]
    pub const fn clipped(self) -> bool {
        matches!(self, Self::SplatsProject)
    }
}

/// One dispatch: a kernel, the bindings of its groups (a handle the layer resolves), its workgroups
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dispatch {
    /// What it runs
    pub kernel: Kernel,
    /// Its groups' bindings (`Dispatched::groups`)
    pub bindings: Handle,
    /// Its workgroups along x, y, z
    pub workgroups: [u32; 3],
}

/// A layer's dispatches for a frame, in order: cleared and filled again each frame, its memory kept
#[derive(Clone, Debug, Default)]
pub struct DispatchList {
    dispatches: Vec<Dispatch>,
}

impl DispatchList {
    /// Emptied for a new frame
    pub fn clear(&mut self) {
        self.dispatches.clear();
    }

    /// Adds a dispatch of `kernel` over `workgroups`, its groups those of `bindings`
    pub fn push(&mut self, kernel: Kernel, bindings: Handle, workgroups: [u32; 3]) {
        if workgroups.contains(&0) {
            return;
        }
        self.dispatches.push(Dispatch {
            kernel,
            bindings,
            workgroups,
        });
    }

    /// Its dispatches, in order
    pub fn iter(&self) -> impl Iterator<Item = &Dispatch> {
        self.dispatches.iter()
    }

    /// Whether it has none
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.dispatches.is_empty()
    }
}

/// What a layer's dispatches bind: the groups of each, from group 1 (the view's at 0); None when they are gone (the
/// dispatch left out)
pub trait Dispatched {
    /// The groups of `dispatch`, from group 1 (no allocation a dispatch)
    fn groups(&self, dispatch: &Dispatch) -> Option<[Group<'_>; KERNEL_GROUPS]>;
}

/// The groups a kernel binds past the view's: the layer's at 1, the kernel's own at 2, its data at 3
pub const KERNEL_GROUPS: usize = 3;

/// The workgroups of `count` invocations, one each: as many along x as a dispatch takes (65,535), the rest along y
#[must_use]
pub const fn workgroups_of(count: u32) -> [u32; 3] {
    let groups = count.div_ceil(WORKGROUP);

    if groups <= 65_535 {
        [groups, 1, 1]
    } else {
        [65_535, groups.div_ceil(65_535), 1]
    }
}

impl<B: Backend> Renderer<B> {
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_dispatch_is_left_out() {
        let mut list = DispatchList::default();

        list.push(Kernel::SplatsCount, Handle(0), [0, 1, 1]);
        list.push(Kernel::SplatsScan, Handle(0), [1, 1, 1]);

        assert_eq!(list.iter().count(), 1);
    }

    #[test]
    fn workgroups_spill_into_y() {
        assert_eq!(workgroups_of(1), [1, 1, 1]);
        assert_eq!(workgroups_of(256 * 65_535), [65_535, 1, 1]);
        assert_eq!(workgroups_of(256 * 65_535 + 1), [65_535, 2, 1]);
    }
}
