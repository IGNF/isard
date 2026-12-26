//! Eye-Dome Lighting (EDL, `shaders/layers/points/edl.wgsl`): a layer's draws shaded by the depth of their neighbours
//! on screen. The layer draws them lit into targets of its own before the frame (`Pass::Offscreen`: their colors and
//! their depth packed, `draw::OFFSCREEN`), then one draw lays those targets over the frame with their depth
//! (`Material::Edl`), still hidden by the relief and the buildings.
//!
//! One `EyeDomeLighting` per layer that asks for it, set by that layer (its strength and radius), as Cesium shades
//! each tileset (`PointCloudEyeDomeLighting`). It knows nothing of what is drawn into its targets: a point cloud's
//! points today, a 3D tile's points could ask for it the same way.

use super::draw::{DrawList, Material, Span};
use super::graph::Target;
use isard_rhi::memory::{Buffer, Gpu, Group, Handle, Image, TargetFormat};

/// The handle of the draw laying the targets over the frame (`Material::Edl`); the layer's own draws keep the others
pub const EDL: Handle = Handle(u32::MAX);

/// How strongly the draws are shaded
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shading {
    /// How dark a draw behind its neighbours gets (0: not at all)
    pub strength: f64,
    /// How far the neighbours are (device pixels)
    pub radius_px: f64,
}

/// The targets the lit draws go into, at the canvas's size: their colors and their depth packed, a depth
struct LitTargets {
    colors: [Image; 2],
    depth: Image,
    size: (u32, u32),
}

/// A layer's Eye-Dome Lighting: its uniforms (the view's near and far, the strength, the radius), its targets while
/// the layer asks for it
pub struct EyeDomeLighting {
    uniforms: Buffer,
    targets: Option<LitTargets>,
}

impl EyeDomeLighting {
    /// Its uniforms in `gpu`'s memory, no target until a frame asks for it (`prepare`)
    #[must_use]
    pub fn new(gpu: &dyn Gpu) -> Self {
        Self {
            uniforms: gpu.uniforms(16),
            targets: None,
        }
    }

    /// Sets the frame's lighting: with `shading`, its uniforms written for a view from `near` to `far` (metres) and its
    /// targets made at the `canvas`'s size (kept while it keeps that size); without, its targets let go. Whether the
    /// targets are there: the layer then draws lit into them (a canvas past the GPU's largest texture: drawn unlit)
    pub fn prepare(
        &mut self,
        gpu: &dyn Gpu,
        canvas: (u32, u32),
        (near, far): (f64, f64),
        shading: Option<Shading>,
    ) -> bool {
        let Some(shading) = shading else {
            self.targets = None;

            return false;
        };

        gpu.write(
            &self.uniforms,
            0,
            bytemuck::cast_slice(&[
                near as f32,
                far as f32,
                shading.strength as f32,
                shading.radius_px as f32,
            ]),
        );
        if self.targets.as_ref().is_none_or(|targets| targets.size != canvas) {
            self.targets = make_targets(gpu, canvas).ok();
        }

        self.targets.is_some()
    }

    /// The targets the lit draws go into (`Pass::Offscreen`, `Resources::offscreen`), while the layer asks for it
    #[must_use]
    pub fn target(&self) -> Option<Target<'_>> {
        self.targets.as_ref().map(|targets| Target {
            colors: targets.colors.iter().collect(),
            depth: Some(&targets.depth),
            layer: 0,
            load_colors: false,
            viewport: None,
            clear_when_empty: false,
            keep_colors: true,
            depth_ops: isard_rhi::encode::DepthOps::default(),
            mips: &[],
        })
    }

    /// The group of the draw laying them over the frame (0, `Material::Edl`): its uniforms, the lit colors and the depth
    /// packed
    #[must_use]
    pub fn group(&self) -> Option<Group<'_>> {
        let targets = self.targets.as_ref()?;

        Some(Group::new(
            &self.uniforms,
            &[Some(targets.colors[0].object()), Some(targets.colors[1].object())],
        ))
    }
}

/// Adds to `list` the draw laying a layer's targets over the frame (`Material::Edl`, handle `EDL`): a triangle over
/// the screen
pub fn list_draw(list: &mut DrawList) {
    list.push_spans(Material::Edl, (EDL, EDL), [Span::instances((0, 1), (0, 3))]);
}

/// The targets at `size`: two colors (`TargetFormat::Packed`) and a depth
fn make_targets(gpu: &dyn Gpu, size: (u32, u32)) -> Result<LitTargets, String> {
    Ok(LitTargets {
        colors: [
            gpu.target(TargetFormat::Packed, size)?,
            gpu.target(TargetFormat::Packed, size)?,
        ],
        depth: gpu.target(TargetFormat::DepthAlone, size)?,
        size,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_rhi::memory::Numbers;

    const SHADING: Shading = Shading {
        strength: 1.0,
        radius_px: 1.4,
    };

    #[test]
    fn asked_its_targets_are_made_and_kept_at_the_canvas_size() {
        let gpu = Numbers::default();
        let mut edl = EyeDomeLighting::new(&gpu);

        assert!(edl.prepare(&gpu, (64, 32), (1.0, 100.0), Some(SHADING)));

        let first = edl.target().map(|t| t.colors[0].id());

        assert_eq!(
            edl.target().map(|t| t.colors.len()),
            Some(super::super::draw::OFFSCREEN.0)
        );
        assert!(edl.group().is_some());
        assert!(edl.prepare(&gpu, (64, 32), (1.0, 100.0), Some(SHADING)));
        assert_eq!(edl.target().map(|t| t.colors[0].id()), first);
        assert!(edl.prepare(&gpu, (128, 32), (1.0, 100.0), Some(SHADING)));
        assert_ne!(edl.target().map(|t| t.colors[0].id()), first);
    }

    #[test]
    fn not_asked_its_targets_are_let_go() {
        let gpu = Numbers::default();
        let mut edl = EyeDomeLighting::new(&gpu);

        edl.prepare(&gpu, (64, 32), (1.0, 100.0), Some(SHADING));

        assert!(!edl.prepare(&gpu, (64, 32), (1.0, 100.0), None));
        assert!(edl.target().is_none() && edl.group().is_none());
    }

    #[test]
    fn its_draw_covers_the_screen_once() {
        let mut list = DrawList::default();

        list_draw(&mut list);

        assert_eq!(list.count(), 1);
        assert_eq!(list.draws()[0].material, Material::Edl);
        assert_eq!(list.draws()[0].bindings, EDL);
    }
}
