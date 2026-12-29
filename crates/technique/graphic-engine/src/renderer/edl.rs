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
use super::refusal::Refusal;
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

/// How a view's depth, 0 to 1, spreads over the distances it shows
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DepthRange {
    /// Its near plane (units of the view's local frame)
    pub near: f64,
    /// Its far plane
    pub far: f64,
    /// Seen through parallel rays: the depth goes evenly from one to the other, else as a perspective's
    pub orthographic: bool,
}

impl DepthRange {
    /// The terms x, y, z and w of the distance of a depth d, (x + y d) / (z + w d): one formula for both projections,
    /// so that the shader has no case to tell apart
    fn distance_of_depth(self) -> [f32; 4] {
        let Self {
            near,
            far,
            orthographic,
        } = self;

        if orthographic {
            [near, far - near, 1.0, 0.0]
        } else {
            [near * far, 0.0, far, near - far]
        }
        .map(|term| term as f32)
    }
}

/// The targets the lit draws go into, at the canvas's size: their colors and their depth packed, a depth
struct LitTargets {
    colors: [Image; 2],
    depth: Image,
    size: (u32, u32),
}

/// A layer's Eye-Dome Lighting: its uniforms (how the view's depth gives a distance, the strength, the radius), its
/// targets while the layer asks for it
pub struct EyeDomeLighting {
    uniforms: Buffer,
    targets: Option<LitTargets>,
    refused: Refusal,
}

impl EyeDomeLighting {
    /// Its uniforms in `gpu`'s memory, no target until a frame asks for it (`prepare`)
    #[must_use]
    pub fn new(gpu: &dyn Gpu) -> Self {
        Self {
            uniforms: gpu.uniforms(32),
            targets: None,
            refused: Refusal::default(),
        }
    }

    /// Sets the frame's lighting: with `shading`, its uniforms written for a view of depth range `depth` and its
    /// targets made at the `canvas`'s size (kept while it keeps that size); without, its targets let go. Whether the
    /// targets are there: the layer then draws lit into them (a canvas past the GPU's largest texture: drawn unlit, and
    /// said by the layer: `refusal`)
    pub fn prepare(&mut self, gpu: &dyn Gpu, canvas: (u32, u32), depth: DepthRange, shading: Option<Shading>) -> bool {
        let Some(shading) = shading else {
            self.targets = None;

            return false;
        };

        let uniforms = [
            depth.distance_of_depth(),
            [shading.strength as f32, shading.radius_px as f32, 0.0, 0.0],
        ];

        gpu.write(&self.uniforms, 0, bytemuck::cast_slice(&uniforms));
        if self.targets.as_ref().is_none_or(|targets| targets.size != canvas) {
            self.targets = None;
            self.targets = self.refused.make(canvas, || make_targets(gpu, canvas));
        }

        self.targets.is_some()
    }

    /// Why its targets could not be made, given once
    pub fn refusal(&mut self) -> Option<String> {
        self.refused.take()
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

    /// The group of the draw laying them over the frame (0, `Material::Edl`): its uniforms, the lit colors and the
    /// depth packed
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
    use glam::{DMat4, DVec3, dcamera::rh::proj::opengl};
    use isard_rhi::memory::Numbers;

    const DEPTH: DepthRange = DepthRange {
        near: 1.0,
        far: 100.0,
        orthographic: false,
    };
    const SHADING: Shading = Shading {
        strength: 1.0,
        radius_px: 1.4,
    };

    #[test]
    fn a_depth_gives_the_distance_it_was_drawn_at_in_both_projections() {
        let (near, far) = (12.0, 1500.0);
        // The depth buffer holds from 0 to 1 what the projection gives from -1 to 1
        let depth_at =
            |projection: DMat4, distance: f64| 0.5 * projection.project_point3(DVec3::new(0.0, 0.0, -distance)).z + 0.5;

        for (projection, orthographic) in [
            (opengl::perspective(0.6, 1.5, near, far), false),
            (opengl::orthographic(-300.0, 300.0, -200.0, 200.0, near, far), true),
        ] {
            let range = DepthRange {
                near,
                far,
                orthographic,
            };
            let [x, y, z, w] = range.distance_of_depth().map(f64::from);

            for distance in [12.0, 600.0, 610.0, 1499.0] {
                let d = depth_at(projection, distance);
                let read = (x + y * d) / (z + w * d);

                assert!((read - distance).abs() < 0.01, "{orthographic}: {read} for {distance}");
            }
        }
    }

    #[test]
    fn asked_its_targets_are_made_and_kept_at_the_canvas_size() {
        let gpu = Numbers::default();
        let mut edl = EyeDomeLighting::new(&gpu);

        assert!(edl.prepare(&gpu, (64, 32), DEPTH, Some(SHADING)));

        let first = edl.target().map(|t| t.colors[0].id());

        assert_eq!(
            edl.target().map(|t| t.colors.len()),
            Some(super::super::draw::OFFSCREEN.0)
        );
        assert!(edl.group().is_some());
        assert!(edl.prepare(&gpu, (64, 32), DEPTH, Some(SHADING)));
        assert_eq!(edl.target().map(|t| t.colors[0].id()), first);
        assert!(edl.prepare(&gpu, (128, 32), DEPTH, Some(SHADING)));
        assert_ne!(edl.target().map(|t| t.colors[0].id()), first);
    }

    #[test]
    fn not_asked_its_targets_are_let_go() {
        let gpu = Numbers::default();
        let mut edl = EyeDomeLighting::new(&gpu);

        edl.prepare(&gpu, (64, 32), DEPTH, Some(SHADING));

        assert!(!edl.prepare(&gpu, (64, 32), DEPTH, None));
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
