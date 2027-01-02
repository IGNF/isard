//! What the tests of the encoding draw with: pipelines made of nothing, a pass that writes down its commands, a ground
//! to draw.

use super::draw::{Bindings, Draw, Mesh, Resources};
use isard_rhi::encode::{Attachments, Pipelines, RenderPass};
use isard_rhi::memory::{Buffer, BufferUse, Gpu, Group, Numbers};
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

/// The ground's tiles over a grid: vertices, indices, instances and the ground's uniforms
pub(crate) struct Ground {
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

/// Such a ground in `gpu`'s memory, its buffers empty
pub(crate) fn ground(gpu: &Numbers) -> Ground {
    Ground {
        buffers: [
            gpu.buffer(BufferUse::Vertices, &[0; 16]),
            gpu.buffer(BufferUse::Indices, &[0; 16]),
            gpu.buffer(BufferUse::Instances, &[0; 16]),
            gpu.uniforms(16),
        ],
    }
}
