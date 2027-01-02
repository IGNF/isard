//! What the tests of the encoding draw on: pipelines made of nothing, and a pass that writes down its commands.

use isard_rhi::encode::{Attachments, Pipelines, RenderPass};
use isard_rhi::memory::{Buffer, Group};
use isard_rhi::reflect::Reflected;

/// Pipelines that are their step's entry points, made of nothing
pub(crate) struct Named;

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

/// A pass that writes down its commands
#[derive(Default)]
pub(crate) struct Written(pub(crate) Vec<String>);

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
