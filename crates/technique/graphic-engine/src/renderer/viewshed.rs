//! A viewshed drawn: what can be seen from points, tinted over the frame. Its caller declares the passes as plain data
//! (`Passes`: the observers, their ranges, the colors; `isard_analysis::visibility::viewshed` fills it); here their
//! targets, their uniforms and their lists of the frame, the same for every backend.
//!
//! The passes, in the frame's order, what each reads and what it produces:
//!
//! 1. For each observer in turn, the solid scene's depth from its eye, six times: reads the scene, produces the six
//!    layers of the cube of depths (`face_targets`, drawn by the frame's walk as a projector's depth is).
//! 2. Then that observer's comparison (`Material::ViewshedCompare`, `compare.wgsl`): reads the camera's depth of the
//!    solid scene and the cube, produces the accumulation, the larger of it and of the observers before kept (how much
//!    of a pixel lies within one's reach, how much one sees). One cube serves all the observers: an observer's
//!    comparison is drawn before the next observer's faces.
//! 3. Over the frame once its layers are drawn, the tint (`Material::ViewshedTint`), then the coverage volume if asked
//!    (`Material::ViewshedVolume`): both read the accumulation and produce the frame's colors, each a fill of the hook
//!    `filter_color` (`shaders/shared/filter.wgsl`).
//!
//! The cones' outline is drawn with the other outlines (`outlines`).

use super::draw::{Bindings, Draw, DrawList, Material, Mesh, Pass, Passes as DrawPasses, Resources, Span};
use super::frame::Lists;
use super::graph::Target;
use super::refusal::Refusal;
use super::view::{clip_matrix, matrix};
use glam::{DMat4, DVec3};
use isard_rhi::memory::{Buffer, Gpu, Group, Handle, Image, Object, TargetFormat};

/// Pixels of a side of a face of the cube
const CUBE: u32 = 1024;
/// Bytes between the observers' uniforms in their buffer (`CompareUniforms`, 576 bytes, each read at its offset: a
/// multiple of the 256 bytes WebGPU aligns such offsets to)
const SLOT: u64 = 768;
/// The handle of the tint's and the volume's bindings; an observer's comparison's is its rank
const OVER: Handle = Handle(u32::MAX);

/// An observer as its comparison reads it, in the camera's local frame
#[derive(Clone, Debug)]
pub struct Observed {
    /// Its eye
    pub eye: DVec3,
    /// How far it sees
    pub range: f64,
    /// The near and far planes of its cube
    pub planes: (f64, f64),
    /// The local frame's units per metre there
    pub per_metre: f64,
    /// The local frame to the clip space of each face of its cube: +x, -x, +y, -y, +z, -z
    pub faces: [DMat4; 6],
    /// Looking one way only: the cone's axes (right, up, forward) and the tangents of its half angles across and up;
    /// None: all around
    pub cone: Option<([DVec3; 3], (f64, f64))>,
}

/// What the observers' sight is compared on
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Coverage {
    /// The scene's surfaces
    Surfaces,
    /// The plane at this height of the local frame (a coverage at an altitude, the map flat)
    Plane(f64),
    /// The shell of this center and radius in the local frame (a coverage at an altitude round the globe)
    Shell(DVec3, f64),
}

/// A viewshed's passes of a frame as plain data: who looks, on what, and the colors of the result
#[derive(Clone, Debug)]
pub struct Passes {
    /// The observers, each compared in turn
    pub observers: Vec<Observed>,
    /// The camera's clip space (z from -1 to 1) to the local frame
    pub inverse: DMat4,
    /// Whether the ground is the plane z = 0 where nothing was drawn (no relief, no globe)
    pub flat: bool,
    /// What is compared
    pub coverage: Coverage,
    /// Whether the space the observers reach is drawn as a haze
    pub volume: bool,
    /// What some observer sees is tinted with this color (RGB 0-1)
    pub visible: [f32; 3],
    /// What is hidden from all those that reach it with this one
    pub hidden: [f32; 3],
    /// The tint's opacity (0-1)
    pub opacity: f32,
}

/// An observer's comparison's uniforms (`compare.wgsl`'s `Compare`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CompareUniforms {
    inverse: [f32; 16],
    faces: [[f32; 16]; 6],
    observer: [f32; 4],
    range: [f32; 4],
    axes: [[f32; 4]; 3],
    cone: [f32; 4],
    size: [f32; 4],
    plane: [f32; 4],
}

/// The filters' uniforms (`accumulation.wgsl`'s `Tint`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct TintUniforms {
    visible: [f32; 4],
    hidden: [f32; 4],
}

/// The viewshed on the GPU: the cube, the accumulation, the uniforms, the frame's lists
pub struct Viewshed {
    /// The cube's six layers of depths in colors, and the depth each face is drawn with in turn; None when the GPU
    /// makes no such target: nothing drawn
    cube: Option<(Image, Image)>,
    /// The accumulation and the canvas's size it was made at: red seen, green within reach (blue and alpha: the
    /// volume's)
    accumulation: Option<(Image, (u32, u32))>,
    /// The cube and the accumulation the GPU refused
    refused: [Refusal; 2],
    /// A slot of `SLOT` bytes per observer
    compare_uniforms: Buffer,
    tint_uniforms: Buffer,
    /// The camera's depth of the solid scene this frame
    camera_depth: Option<Object>,
    /// A list per observer of the frame: its comparison
    comparisons: Vec<DrawList>,
    /// The tint, then the volume
    over: DrawList,
}

impl Viewshed {
    /// Its uniforms in `gpu`'s memory for `observers` at most; its targets are made by the first frame
    #[must_use]
    pub fn new(gpu: &dyn Gpu, observers: usize) -> Self {
        Self {
            cube: None,
            accumulation: None,
            refused: Default::default(),
            compare_uniforms: gpu.uniforms(SLOT * observers as u64),
            tint_uniforms: gpu.uniforms(size_of::<TintUniforms>() as u64),
            camera_depth: None,
            comparisons: Vec::new(),
            over: DrawList::default(),
        }
    }

    /// The frame's `passes` on a canvas of `canvas` device pixels, reading `camera_depth` (the camera's depth of the
    /// solid scene packed in a color): the targets made (the accumulation again when the canvas changed), the uniforms
    /// written, the lists. Without observers, without the camera's depth or when a target cannot be made, nothing is
    /// drawn
    pub fn prepare(&mut self, gpu: &dyn Gpu, canvas: (u32, u32), camera_depth: Option<Object>, passes: &Passes) {
        self.comparisons.clear();
        self.over.clear(DrawPasses::NONE.with(Pass::Color));
        self.camera_depth = camera_depth;
        if passes.observers.is_empty() || camera_depth.is_none() || !self.make_targets(gpu, canvas) {
            return;
        }

        for (rank, observed) in passes.observers.iter().enumerate() {
            let written = compare_uniforms(passes, observed, canvas);
            let mut list = DrawList::default();

            gpu.write(&self.compare_uniforms, rank as u64 * SLOT, bytemuck::bytes_of(&written));
            list.clear(DrawPasses::NONE.with(Pass::Offscreen));
            list.push_spans(
                Material::ViewshedCompare,
                (Handle(0), Handle(rank as u32)),
                [Span::instances((0, 1), (0, 3))],
            );
            self.comparisons.push(list);
        }

        let [visible_red, visible_green, visible_blue] = passes.visible;
        let [hidden_red, hidden_green, hidden_blue] = passes.hidden;
        let written = TintUniforms {
            visible: [visible_red, visible_green, visible_blue, 0.0],
            hidden: [hidden_red, hidden_green, hidden_blue, passes.opacity],
        };
        let filters = [Material::ViewshedTint]
            .into_iter()
            .chain(passes.volume.then_some(Material::ViewshedVolume));

        gpu.write(&self.tint_uniforms, 0, bytemuck::bytes_of(&written));
        for material in filters {
            self.over
                .push_spans(material, (Handle(0), OVER), [Span::instances((0, 1), (0, 3))]);
        }
    }

    /// The cube and the accumulation at the `canvas`'s size, made when they are not there; whether they are
    fn make_targets(&mut self, gpu: &dyn Gpu, canvas: (u32, u32)) -> bool {
        if self.cube.is_none() {
            let side = (CUBE, CUBE);

            self.cube = self.refused[0].make(side, || {
                Ok((
                    gpu.target_layers(TargetFormat::Packed, side, 6, false)?,
                    gpu.target(TargetFormat::Depth, side)?,
                ))
            });
        }
        if self.accumulation.as_ref().is_none_or(|(_, size)| *size != canvas) {
            self.accumulation = None;
            self.accumulation =
                self.refused[1].make(canvas, || Ok((gpu.target(TargetFormat::Colors, canvas)?, canvas)));
        }

        self.cube.is_some() && self.accumulation.is_some()
    }

    /// Why its targets could not be made, given once: nothing is then drawn
    pub fn refusal(&mut self) -> Option<String> {
        self.refused.iter_mut().find_map(Refusal::take)
    }

    /// The targets the frame's walk draws the observers' depths into (`SceneAnalyses::observer_depths`, its caller
    /// giving each its face's view): the cube's layer of each face, the observers in turn, six faces each
    #[must_use]
    pub fn face_targets(&self) -> Vec<Target<'_>> {
        let Some((colors, depth)) = &self.cube else {
            return Vec::new();
        };

        self.comparisons
            .iter()
            .flat_map(|_| 0..6)
            .map(|face| Target {
                colors: vec![colors],
                depth: Some(depth),
                layer: face,
                load_colors: false,
                viewport: None,
                clear_when_empty: false,
                keep_colors: true,
                depth_ops: isard_rhi::encode::DepthOps {
                    load: false,
                    keep: false,
                },
                mips: &[],
            })
            .collect()
    }

    /// Each observer's comparison, drawn off the frame after its six faces (`SceneAnalyses::comparisons`)
    #[must_use]
    pub fn comparisons(&self) -> Lists<'_> {
        self.comparisons
            .iter()
            .map(|list| (list, self as &dyn Resources).into())
            .collect()
    }

    /// The tint and the volume laid over the frame (`SceneAnalyses::tints`); none when nothing was compared
    #[must_use]
    pub fn over(&self) -> Lists<'_> {
        if self.comparisons.is_empty() {
            return Vec::new();
        }

        vec![(&self.over, self as &dyn Resources).into()]
    }
}

/// The uniforms of `observed`'s comparison on a canvas of `canvas` device pixels
fn compare_uniforms(passes: &Passes, observed: &Observed, canvas: (u32, u32)) -> CompareUniforms {
    let wide = |v: DVec3, w: f32| [v.x as f32, v.y as f32, v.z as f32, w];
    let flag = |on: bool| if on { 1.0 } else { 0.0 };
    let (axes, tangents, one_way) = match observed.cone {
        Some((axes, tangents)) => (axes, tangents, true),
        None => ([DVec3::ZERO; 3], (0.0, 0.0), false),
    };
    // Its kind as the module reads it (0 none, 1 the plane, 2 the shell), then the plane's height or the shell
    let (kind, plane) = match passes.coverage {
        Coverage::Surfaces => (0.0, [0.0; 4]),
        Coverage::Plane(height) => (1.0, [0.0, 0.0, 0.0, height as f32]),
        Coverage::Shell(center, radius) => (2.0, wide(center, radius as f32)),
    };

    CompareUniforms {
        inverse: matrix(&passes.inverse),
        faces: observed.faces.each_ref().map(clip_matrix),
        observer: wide(observed.eye, flag(passes.flat)),
        range: [
            observed.range as f32,
            observed.planes.0 as f32,
            observed.planes.1 as f32,
            observed.per_metre as f32,
        ],
        axes: axes.map(|axis| wide(axis, 0.0)),
        cone: [tangents.0 as f32, tangents.1 as f32, flag(one_way), flag(passes.volume)],
        size: [canvas.0 as f32, canvas.1 as f32, CUBE as f32, kind],
        plane,
    }
}

impl Resources for Viewshed {
    fn mesh(&self, _: &Draw) -> Option<Mesh<'_>> {
        // Over the screen, no buffers
        Some(Mesh {
            vertices: None,
            indices: None,
            instances: None,
            more: None,
            short: false,
        })
    }

    fn bindings(&self, draw: &Draw) -> Option<Bindings<'_>> {
        let (accumulation, _) = self.accumulation.as_ref()?;
        let group = if draw.bindings == OVER {
            Group::new(&self.tint_uniforms, &[Some(accumulation.object())])
        } else {
            let (cube, _) = self.cube.as_ref()?;
            let objects = [Some(self.camera_depth?), Some(cube.object())];

            Group::new(&self.compare_uniforms, &objects).at(draw.bindings.0 * SLOT as u32)
        };

        Some(Bindings::Own { group })
    }

    fn offscreen(&self, list: &DrawList) -> Option<Target<'_>> {
        let (accumulation, _) = self.accumulation.as_ref()?;
        let rank = self.comparisons.iter().position(|own| std::ptr::eq(own, list))?;

        // Cleared by the first observer, then the larger of each observer's and of those before kept
        Some(Target {
            load_colors: rank > 0,
            ..Target::new(vec![accumulation], None)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_rhi::memory::Numbers;

    fn passes(observers: usize, volume: bool) -> Passes {
        let observed = Observed {
            eye: DVec3::new(1.0, 2.0, 3.0),
            range: 500.0,
            planes: (0.5, 600.0),
            per_metre: 1.0,
            faces: [DMat4::IDENTITY; 6],
            cone: None,
        };

        Passes {
            observers: vec![observed; observers],
            inverse: DMat4::IDENTITY,
            flat: true,
            coverage: Coverage::Surfaces,
            volume,
            visible: [0.0, 1.0, 0.0],
            hidden: [1.0, 0.0, 0.0],
            opacity: 0.5,
        }
    }

    #[test]
    fn each_observer_has_six_faces_then_its_comparison_the_first_clearing_the_accumulation() {
        let gpu = Numbers::default();
        let mut viewshed = Viewshed::new(&gpu, 16);
        let camera_depth = gpu
            .target(TargetFormat::Packed, (8, 8))
            .map(|image| image.object())
            .ok();

        viewshed.prepare(&gpu, (640, 480), camera_depth, &passes(2, false));

        let faces = viewshed.face_targets();
        let layers: Vec<u32> = faces.iter().map(|target| target.layer).collect();
        let loads: Vec<bool> = viewshed
            .comparisons
            .iter()
            .filter_map(|list| viewshed.offscreen(list))
            .map(|target| target.load_colors)
            .collect();

        assert_eq!(layers, [0, 1, 2, 3, 4, 5, 0, 1, 2, 3, 4, 5]);
        assert_eq!(loads, [false, true]);
    }

    #[test]
    fn the_volume_is_a_second_filter_over_the_frame_and_nothing_is_drawn_without_the_cameras_depth() {
        let gpu = Numbers::default();
        let mut viewshed = Viewshed::new(&gpu, 16);
        let camera_depth = gpu
            .target(TargetFormat::Packed, (8, 8))
            .map(|image| image.object())
            .ok();

        viewshed.prepare(&gpu, (640, 480), camera_depth, &passes(1, true));
        assert_eq!(viewshed.over.count(), 2);

        viewshed.prepare(&gpu, (640, 480), camera_depth, &passes(1, false));
        assert_eq!(viewshed.over.count(), 1);

        viewshed.prepare(&gpu, (640, 480), None, &passes(1, false));
        assert!(viewshed.over().is_empty());
        assert!(viewshed.face_targets().is_empty());
    }

    #[test]
    fn an_observers_uniforms_hold_its_coverage_and_its_cone() {
        let mut declared = passes(1, true);

        declared.coverage = Coverage::Shell(DVec3::new(0.0, 0.0, -10.0), 12.0);
        declared.observers[0].cone = Some(([DVec3::X, DVec3::Y, DVec3::Z], (0.5, 0.25)));

        let written = compare_uniforms(&declared, &declared.observers[0], (640, 480));

        assert_eq!(written.observer, [1.0, 2.0, 3.0, 1.0]);
        assert_eq!(written.cone, [0.5, 0.25, 1.0, 1.0]);
        assert_eq!(written.size, [640.0, 480.0, 1024.0, 2.0]);
        assert_eq!(written.plane, [0.0, 0.0, -10.0, 12.0]);
        assert_eq!(size_of::<CompareUniforms>(), 576);
    }
}
