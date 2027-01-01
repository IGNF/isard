//! The stencil of a render pass, shared by the lists drawn into it: each step that marks it gets a reference of its own,
//! and it is cleared when a layer's own values would be read by the next (`StencilUse`).

use isard_rhi::encode::{Pipelines, RenderPass};
use isard_rhi::pipeline::Stencil;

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
    pub(crate) fn prepare<P: Pipelines>(
        &mut self,
        pass: &mut impl RenderPass<P>,
        stencil: Stencil,
    ) -> Result<(), String> {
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
    pub(crate) fn own<P: Pipelines>(&mut self, pass: &mut impl RenderPass<P>) -> Result<(), String> {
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use isard_rhi::encode::Attachments;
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
}
