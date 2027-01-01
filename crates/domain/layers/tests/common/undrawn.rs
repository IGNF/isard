//! A map shown on a backend without a GPU, for the tests of its frame: its memory numbers its objects, and it refuses to
//! draw.

use isard_graphic_engine::renderer::ground::{Grid, Ground};
use isard_layers::backdrop::Backdrop;
use isard_layers::layered_map::LayeredMap;
use isard_layers::layered_map::view::MapView;
use isard_layers::xyz::native::Native;
use isard_map::map::Map;
use isard_rhi::encode::{Attachments, Backend, Commands, ComputePass, PassInto, Pipelines, RenderPass};
use isard_rhi::memory::{self, Buffer, Gpu, Group, Numbers};
use isard_rhi::pipeline::{Step, Vertices};
use std::rc::Rc;

/// The size of the canvas (device pixels)
pub const CANVAS: (u32, u32) = (800, 600);

/// A backend that keeps its objects' numbers and refuses to draw
#[derive(Default)]
pub struct Undrawn(pub Numbers);

/// What it never makes: a pipeline, a frame's commands, their passes
pub enum Never {}

fn refused<T>() -> Result<T, String> {
    Err("nothing is drawn here".into())
}

impl Backend for Undrawn {
    type Pipelines = Self;
    type Commands<'f> = Never;
    type Output<'f> = ();

    fn memory(&self) -> &dyn Gpu {
        &self.0
    }

    fn pipelines(&self) -> &Self {
        self
    }

    fn size(&self) -> (u32, u32) {
        CANVAS
    }

    fn samples(&self) -> u32 {
        1
    }

    fn resize_frame(&mut self, _: (u32, u32)) {}

    fn frame_image(&self) -> memory::Image {
        unreachable!("no effect reads the frame")
    }

    fn commands(&self) -> Result<Never, String> {
        refused()
    }

    fn begin(&self, (): ()) -> Result<Option<Never>, String> {
        Ok(None)
    }

    fn submit(&self, commands: Never) -> Result<(), String> {
        match commands {}
    }
}

impl Pipelines for Undrawn {
    type Module = ();
    type Pipeline = ();
    type Kernel = ();

    fn module(&self, _: &str, _: &isard_rhi::reflect::Reflected, _: &[(&str, f64)]) -> Result<(), String> {
        refused()
    }

    fn pipeline(&self, (): &(), _: Vertices, _: Attachments<'_>, _: &Step) -> Result<(), String> {
        refused()
    }

    fn kernel(&self, (): &(), _: &str) -> Result<(), String> {
        refused()
    }
}

impl Commands<Undrawn> for Never {
    type Pass<'p> = Self;
    type Compute<'p> = Self;

    fn pass<R>(&mut self, _: &PassInto<'_>, _: impl FnOnce(&mut Self) -> R) -> Result<R, String> {
        match *self {}
    }

    fn frame_pass<R>(
        &mut self,
        _: Option<[f64; 4]>,
        _: Option<isard_rhi::encode::TimedPart>,
        _: impl FnOnce(&mut Self) -> R,
    ) -> Result<R, String> {
        match *self {}
    }

    fn frame_into(&mut self, _: &memory::Image) -> Result<(), String> {
        match *self {}
    }

    fn output_pass<R>(&mut self, _: impl FnOnce(&mut Self) -> R) -> Result<R, String> {
        match *self {}
    }

    fn compute<R>(&mut self, _: impl FnOnce(&mut Self) -> R) -> Result<R, String> {
        match *self {}
    }
}

impl ComputePass<Undrawn> for Never {
    fn set_kernel(&mut self, (): &()) {
        match *self {}
    }

    fn bind(&mut self, (): &(), _: u32, _: &Group<'_>) {
        match *self {}
    }

    fn dispatch(&mut self, _: [u32; 3]) {
        match *self {}
    }
}

impl RenderPass<Undrawn> for Never {
    fn set_pipeline(&mut self, (): &()) {
        match *self {}
    }

    fn bind(&mut self, (): &(), _: u32, _: &Group<'_>) {
        match *self {}
    }

    fn vertex_buffer(&mut self, _: u32, _: &Buffer, _: u64) {
        match *self {}
    }

    fn draw_indexed(&mut self, _: (&Buffer, bool), _: (u32, u32), _: (u32, u32)) {
        match *self {}
    }

    fn draw(&mut self, _: (u32, u32), _: u32) {
        match *self {}
    }

    fn stencil_reference(&mut self, _: u32) {
        match *self {}
    }

    fn clear_stencil(&mut self) -> Result<(), String> {
        match *self {}
    }

    fn scissor(&mut self, _: Option<[u32; 4]>) {
        match *self {}
    }
}

/// A map over Paris on a canvas of `CANVAS`, its objects in `gpu`, its frames asked for by `redraw`
pub fn map_view(gpu: &dyn Gpu, redraw: Rc<dyn Fn()>) -> MapView<Undrawn, Native> {
    let grid = Rc::new(Grid::new(gpu));
    let layered = LayeredMap {
        map: Map {
            ground: Ground::new(grid.clone()),
            ..Map::default()
        },
        ..LayeredMap::default()
    };
    let mut map_view = MapView::new(layered, Backdrop::new(gpu, grid), redraw);
    let camera = &mut map_view.layered.map.nav.camera;

    (camera.width, camera.height) = (f64::from(CANVAS.0), f64::from(CANVAS.1));

    map_view
}
