//! A render pass and a compute pass as the renderer records them, on any backend: the pipelines a module's steps and
//! kernels make (`Pipelines`), the commands of a render pass (`RenderPass`): a pipeline set, a group bound, vertex
//! buffers, draws, the stencil's reference and its clearing, the scissor of a layer's columns; and those of a compute
//! pass (`ComputePass`): a kernel set, a group bound, a dispatch. The renderer walks the lists and calls these
//! (`isard-graphic-engine::renderer`: `frame::nodes::encode_node`, `frame::nodes::encode_list`,
//! `pipelines::encode_dispatches`); each backend (`wgpu::encode`,
//! `metal::encode`) turns them into its API's commands. A frame is begun and sent by the backend itself (`Backend`).
//!
//! Systems level: it knows no layer, no material and no frame of the map, only modules (WGSL), descriptions of
//! pipelines (`pipeline`) and the GPU's memory by handle (`memory`).

use crate::memory::{Buffer, Gpu, Group, Image, TargetFormat};
use crate::pipeline::{Step, Vertices};

/// A color attachment's format: the frame's (the backend's own: a canvas's, a window's), or a target's of the memory
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorFormat {
    /// The frame's colors (a canvas's, a window's)
    Frame,
    /// Four channels of 8 bits, normalized (the renderer's picking pass writes a feature's number and its layer's
    /// ordinal in them)
    Rgba8,
    /// The same, blue first: a headset's layer may be
    Bgra8,
    /// Four half floats: a headset's layer may be
    Rgba16Float,
    /// A target's (`Gpu::target`)
    Target(TargetFormat),
}

/// What a pass does with its depth (and stencil): kept from the pass before or cleared, kept after it or let go
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DepthOps {
    /// Kept from the pass before (a vector layer's ground points, then each of its sublayers), else cleared
    pub load: bool,
    /// Kept after its pass, for a pass after to read or load
    pub keep: bool,
}

/// Where a pass into targets of the memory draws: a layer of each of its colors (an array's), kept from the pass
/// before (`load`: a raster mask's pool) or cleared, kept after it or let go (`keep_colors`); its depth (and stencil) as `DepthOps` say
#[derive(Clone, Copy, Debug)]
pub struct PassInto<'a> {
    /// Its colors, a layer of each
    pub colors: &'a [&'a Image],
    /// The layer of each color drawn into
    pub layer: u32,
    /// The colors kept from the pass before, else cleared transparent
    pub load: bool,
    /// The colors kept after the pass, else let go (what no pass after reads)
    pub keep_colors: bool,
    /// The part of the colors drawn into (x and y from the top left, width, height, in texels), clip space mapped onto
    /// it: an eye of an immersive session in its part of the session's layer. None: all of them
    pub viewport: Option<[f32; 4]>,
    /// Its depth and stencil, and what the pass does with them
    pub depth: Option<(&'a Image, DepthOps)>,
    /// The layers of its colors whose mipmaps are made after the pass, each from its first level, all at once: the
    /// pages composed this frame, given with the last one's pass (`Gpu::target_layers` mipmapped); nothing for a color
    /// of a single level
    pub mips: &'a [u32],
}

/// A part of a frame whose time on the GPU is measured, as the renderer numbers it: the backend gives it back with its
/// time and reads nothing in it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimedPart {
    /// What kind of part it is
    pub kind: u32,
    /// Which one of its kind (a layer's id), if there are several
    pub item: Option<u32>,
}

/// A GPU the frames are drawn on: its memory, its pipelines, and a frame's commands begun and sent. The renderer is
/// written once over it, compiled for each backend
pub trait Backend {
    /// Its pipelines
    type Pipelines: Pipelines;
    /// A frame's commands
    type Commands<'f>: Commands<Self::Pipelines>
    where
        Self: 'f;
    /// Where a frame goes: the canvas or the window, or a texture given (an immersive session's eye)
    type Output<'f>
    where
        Self: 'f;

    /// The GPU's memory
    fn memory(&self) -> &dyn Gpu;

    /// The pipelines' maker
    fn pipelines(&self) -> &Self::Pipelines;

    /// The size of the frames (device pixels)
    fn size(&self) -> (u32, u32);

    /// Samples a pixel of the frame's own pass
    fn samples(&self) -> u32;

    /// Whether the time of the frames' parts on the GPU is measured: the renderer then draws a frame's parts each in
    /// a pass of its own (`Commands::frame_pass`'s `timed`, `Commands::time_next`)
    fn timed(&self) -> bool {
        false
    }

    /// The size of the next frames (device pixels): their depth and samples made again when it changed
    fn resize_frame(&mut self, size: (u32, u32));

    /// An image of the frame's size, its colors in the frame's format (`ColorFormat::Frame`): what the page's effects
    /// read and draw (`Commands::frame_into`)
    fn frame_image(&self) -> Image;

    /// Begins commands that draw no frame: passes into targets of the memory, compute passes
    ///
    /// # Errors
    ///
    /// When the backend cannot begin them
    fn commands(&self) -> Result<Self::Commands<'_>, String>;

    /// Begins a frame drawn into `output`; None when there is nothing to draw into now (a canvas or a
    /// window hidden): the frame is left out, a later one may be drawn
    ///
    /// # Errors
    ///
    /// When the backend cannot begin its commands, or what it draws into is lost for good
    fn begin<'f>(&'f self, output: Self::Output<'f>) -> Result<Option<Self::Commands<'f>>, String>;

    /// Sends `commands`, with the copies of what was asked of the memory (`Gpu::read`), and shows the frame they draw
    ///
    /// # Errors
    ///
    /// When the backend refuses them
    fn submit(&self, commands: Self::Commands<'_>) -> Result<(), String>;
}

/// A frame's commands on one backend: passes into targets of the memory and the frame's own pass, each drawn by the
/// renderer's walk (`isard-graphic-engine::renderer::frame::nodes`) then ended, and compute passes
pub trait Commands<P: Pipelines> {
    /// A pass as the renderer draws into it
    type Pass<'p>: RenderPass<P>;
    /// A compute pass as the renderer dispatches into it
    type Compute<'p>: ComputePass<P>;

    /// A pass into `into`, drawn by `draw`, then ended; what `draw` returns
    ///
    /// # Errors
    ///
    /// A target gone from the memory (freed this frame), or a pass the backend cannot begin
    fn pass<R>(
        &mut self,
        into: &PassInto<'_>,
        draw: impl for<'p> FnOnce(&mut Self::Pass<'p>) -> R,
    ) -> Result<R, String>;

    /// The next pass that is not the frame's own (`pass`, `compute`) is measured as `part`, in a frame whose parts are
    /// (`Backend::timed`); nothing otherwise
    fn time_next(&mut self, _part: TimedPart) {}

    /// The frame's own pass, into its output (`Backend::begin`), with its depth and stencil, drawn by `draw` then ended;
    /// what `draw` returns. Its colors are cleared to `clear` (RGBA, 0 to 1) and its depth to 1, or both kept from the
    /// frame's pass before (None); its stencil is always cleared.
    ///
    /// `timed`: this pass's time is measured as that part's. A frame measured is drawn in a pass a part, whose samples
    /// are kept for the next; a frame not measured is one pass, whose samples and depth may be let go: a GPU drawing by
    /// tiles then writes only the picture to memory
    ///
    /// # Errors
    ///
    /// Commands that are not a frame's, a second pass (`clear` None) after one not timed, or a pass the backend cannot
    /// begin
    fn frame_pass<R>(
        &mut self,
        clear: Option<[f64; 4]>,
        timed: Option<TimedPart>,
        draw: impl for<'p> FnOnce(&mut Self::Pass<'p>) -> R,
    ) -> Result<R, String>;

    /// The frame's own pass draws into `picture` from now on (`Backend::frame_image`), its output left to `output_pass`
    ///
    /// # Errors
    ///
    /// Commands that are not a frame's, or an image gone from the memory
    fn frame_into(&mut self, picture: &Image) -> Result<(), String>;

    /// A pass into the frame's output over all of it, single sampled and without a depth, drawn by `draw` then ended:
    /// the page's last effect, over the picture `frame_into` gave
    ///
    /// # Errors
    ///
    /// Commands that are not a frame's, or a pass the backend cannot begin
    fn output_pass<R>(&mut self, draw: impl for<'p> FnOnce(&mut Self::Pass<'p>) -> R) -> Result<R, String>;

    /// A compute pass, its dispatches recorded by `dispatch`, then ended; what `dispatch` returns
    ///
    /// # Errors
    ///
    /// A pass the backend cannot begin
    fn compute<R>(&mut self, dispatch: impl for<'p> FnOnce(&mut Self::Compute<'p>) -> R) -> Result<R, String>;
}

/// What a pipeline draws into: its colors in order, a depth (and stencil) or none, the samples of a pixel
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attachments<'a> {
    /// The formats of its color attachments, in order
    pub colors: &'a [ColorFormat],
    /// Its depth attachment's format, if any: the frame's and the scenes' depths `TargetFormat::Depth` (a depth and its
    /// stencil), a layer's own off the frame its own (`TargetFormat::DepthAlone`)
    pub depth: Option<TargetFormat>,
    /// Samples a pixel: the frame's (4), a target's (1)
    pub samples: u32,
}

/// The pipelines of a backend: a module made from its WGSL and its overrides, a step's pipeline from its description
pub trait Pipelines {
    /// A module as the backend keeps it (translated, compiled, its groups' layouts)
    type Module;
    /// A step's pipeline: its state, depth and stencil
    type Pipeline;
    /// A compute kernel's pipeline
    type Kernel;

    /// The module of `wgsl`, its resources `reflected` (what its WGSL declares, `crate::reflect`), its overrides set to
    /// `constants`
    ///
    /// # Errors
    ///
    /// A module the backend does not take
    fn module(
        &self,
        wgsl: &str,
        reflected: &crate::reflect::Reflected,
        constants: &[(&str, f64)],
    ) -> Result<Self::Module, String>;

    /// The pipeline of `step` from `module`, its `vertices`, into `attachments`
    ///
    /// # Errors
    ///
    /// An entry point the module does not have, or a state the backend refuses
    fn pipeline(
        &self,
        module: &Self::Module,
        vertices: Vertices,
        attachments: Attachments<'_>,
        step: &Step,
    ) -> Result<Self::Pipeline, String>;

    /// The pipeline of the compute entry point `entry` of `module`
    ///
    /// # Errors
    ///
    /// An entry point the module does not have, or one the backend refuses
    fn kernel(&self, module: &Self::Module, entry: &str) -> Result<Self::Kernel, String>;
}

/// The commands of a compute pass being recorded: each dispatch sees what the ones before it wrote (a sort's clear,
/// count, scan, place)
pub trait ComputePass<P: Pipelines> {
    /// Runs `kernel` from now on
    fn set_kernel(&mut self, kernel: &P::Kernel);

    /// Binds `group` as group `index` of `module`, as `RenderPass::bind` does
    fn bind(&mut self, module: &P::Module, index: u32, group: &Group<'_>);

    /// Runs the kernel set over `workgroups` (along x, y, z)
    fn dispatch(&mut self, workgroups: [u32; 3]);
}

/// The commands of a render pass being recorded
pub trait RenderPass<P: Pipelines> {
    /// Draws with `pipeline` from now on (its state, its depth and stencil, its faces)
    fn set_pipeline(&mut self, pipeline: &P::Pipeline);

    /// Binds `group` as group `index` of `module` (its uniforms at its offset, its objects at their bindings, the
    /// backend's samplers and empty objects where the group leaves a binding empty)
    fn bind(&mut self, module: &P::Module, index: u32, group: &Group<'_>);

    /// Binds `buffer` from `offset` (bytes) as the pipeline's vertex buffer `slot`
    fn vertex_buffer(&mut self, slot: u32, buffer: &Buffer, offset: u64);

    /// Draws the indices `range` (first, end) of `indices` and whether they are 16 bits, `instances` (first, count)
    fn draw_indexed(&mut self, indices: (&Buffer, bool), range: (u32, u32), instances: (u32, u32));

    /// Draws the vertices `range` (first, end), `count` instances from the first bound
    fn draw(&mut self, range: (u32, u32), count: u32);

    /// The stencil's reference of the next draws
    fn stencil_reference(&mut self, reference: u32);

    /// The stencil cleared, the colors and depth drawn so far kept, the viewport and the scissor too: it is cleared
    /// within them alone. The pipeline and the stencil's reference are to be set again
    ///
    /// # Errors
    ///
    /// A pass the backend has no pipeline to clear the stencil of
    fn clear_stencil(&mut self) -> Result<(), String>;

    /// Draws only within `rect` of the pass's target (device pixels: its first column and row, its width and height,
    /// cut to the target, as `scissor_within` cuts it); None, all of it
    fn scissor(&mut self, rect: Option<[u32; 4]>);
}

/// The scissor `rect` cut to a target of `size` (device pixels: first column and row, width and height), all of the
/// target without it: one rule for every backend
#[must_use]
pub fn scissor_within(rect: Option<[u32; 4]>, (columns, rows): (u32, u32)) -> [u32; 4] {
    let [x, y, width, height] = rect.unwrap_or([0, 0, columns, rows]);
    let (x, y) = (x.min(columns), y.min(rows));

    [x, y, width.min(columns - x), height.min(rows - y)]
}

#[cfg(test)]
mod tests {
    use super::scissor_within;

    #[test]
    fn a_scissor_is_cut_to_its_target_and_is_the_whole_target_without_a_rect() {
        assert_eq!(scissor_within(None, (800, 600)), [0, 0, 800, 600]);
        // A layer's columns over every row
        assert_eq!(
            scissor_within(Some([100, 0, 200, u32::MAX]), (800, 600)),
            [100, 0, 200, 600]
        );
        // A picking block past the corner
        assert_eq!(scissor_within(Some([790, 590, 21, 21]), (800, 600)), [790, 590, 10, 10]);
        assert_eq!(scissor_within(Some([900, 0, 10, 10]), (800, 600)), [800, 0, 0, 10]);
    }
}
