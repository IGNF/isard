//! A projector: a camera's image (a video's frames, a photo) thrown onto the scene from where it stood. The solid scene
//! is drawn from the projector into a target of depths (packed in colors, as a viewshed's face: the backend's, into
//! `ProjectorImage::depth_target`); a pass over the screen, in the frame once the layers are drawn, puts each pixel back
//! in the local frame from the camera's depth of the solid scene, and where the projector sees it lays the image's
//! color there (`projectors.wgsl`). Where it stands and looks: `isard_layers::imagery::projector`.

use super::Picture;
use crate::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh, Pass, Passes, Resources, Span};
use crate::renderer::graph::{Listed, Target};
use crate::renderer::view::{clip_matrix, matrix};
use glam::{DMat4, DVec3};
use isard_rhi::memory::{Buffer, Gpu, Group, Handle, Image, ImageSource, Object, TargetFormat};

/// Pixels of a side of a projector's depth
pub const SIDE: u32 = 1024;

/// Its uniforms (`projectors.wgsl`'s `Project`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ProjectUniforms {
    inverse: [f32; 16],
    matrix: [f32; 16],
    eye: [f32; 4],
    range: [f32; 4],
    size: [f32; 4],
}

/// What a projector's pass reads of a frame, in the camera's local frame
pub struct ProjectorFrame {
    /// The camera's view's inverse (clip to local)
    pub inverse: DMat4,
    /// The projector's view and projection (local to clip)
    pub view_proj: DMat4,
    /// Where it stands
    pub eye: DVec3,
    /// Whether the scene is flat (no relief, no globe)
    pub flat: bool,
    /// Its range, its view's near and far (metres), the local frame's pixels a metre at its eye
    pub reach: (f64, f64, f64, f64),
    /// The canvas's size (device pixels)
    pub canvas: (u32, u32),
    /// Its image's opacity
    pub opacity: f32,
    /// The camera's depth of the solid scene (`graph::Resource::SceneDepth`)
    pub camera_depth: Object,
}

/// A projector's image on the GPU: its depth of the scene, the page's image, its uniforms, the camera's depth it reads
/// this frame, its list of the frame
pub struct ProjectorImage {
    uniforms: Buffer,
    depth: Image,
    picture: Option<Picture>,
    camera_depth: Option<Object>,
    list: DrawList,
}

impl ProjectorImage {
    /// Its uniforms and its depth in `gpu`'s memory, no image yet (nothing drawn)
    ///
    /// # Errors
    ///
    /// When its depth passes the GPU's largest texture
    pub fn new(gpu: &dyn Gpu) -> Result<Self, String> {
        Ok(Self {
            uniforms: gpu.uniforms(size_of::<ProjectUniforms>() as u64),
            depth: gpu.target(TargetFormat::Packed, (SIDE, SIDE))?,
            picture: None,
            camera_depth: None,
            list: DrawList::default(),
        })
    }

    /// Copies the page's image now (`size` texels): a video's current frame, called again at each new one, or a photo
    ///
    /// # Errors
    ///
    /// As `Picture::copy`
    pub fn set_image(&mut self, gpu: &dyn Gpu, source: ImageSource<'_>, size: (u32, u32)) -> Result<(), String> {
        Picture::copy(gpu, &mut self.picture, source, size)
    }

    /// Whether it has an image to throw
    #[must_use]
    pub fn shown(&self) -> bool {
        self.picture.is_some()
    }

    /// Its frame: its uniforms from `frame`, its list; empty without an image
    pub fn prepare(&mut self, gpu: &dyn Gpu, frame: &ProjectorFrame) {
        self.list.clear(Passes::NONE.with(Pass::Color));
        self.camera_depth = None;
        if self.picture.is_none() {
            return;
        }

        let (range, near, far, per_metre) = frame.reach;
        let eye = frame.eye.as_vec3();
        let uniforms = ProjectUniforms {
            inverse: matrix(&frame.inverse),
            matrix: clip_matrix(&frame.view_proj),
            eye: [eye.x, eye.y, eye.z, if frame.flat { 1.0 } else { 0.0 }],
            range: [range as f32, near as f32, far as f32, per_metre as f32],
            size: [frame.canvas.0 as f32, frame.canvas.1 as f32, SIDE as f32, frame.opacity],
        };

        gpu.write(&self.uniforms, 0, bytemuck::bytes_of(&uniforms));
        self.camera_depth = Some(frame.camera_depth);
        self.list.push_spans(
            Material::Projector,
            (Handle(0), Handle(0)),
            [Span::instances((0, 1), (0, 3))],
        );
    }

    /// The target its depth of the solid scene is drawn into before the frame, with `depth` (`TargetFormat::Depth`,
    /// `SIDE` texels a side, shared by the projectors in turn): cleared, its colors kept for the frame
    #[must_use]
    pub fn depth_target<'a>(&'a self, depth: &'a Image) -> Target<'a> {
        Target {
            colors: vec![&self.depth],
            depth: Some(depth),
            layer: 0,
            load_colors: false,
            viewport: None,
            clear_when_empty: false,
            keep_colors: true,
            depth_ops: isard_rhi::encode::DepthOps {
                load: false,
                keep: false,
            },
            mips: &[],
        }
    }

    /// Its list and what its handles name, as the frame takes them
    #[must_use]
    pub fn listed(&self) -> Listed<'_> {
        (&self.list, self as &dyn Resources).into()
    }
}

impl Resources for ProjectorImage {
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

    fn bindings(&self, _: &Draw) -> Option<Bindings<'_>> {
        let picture = self.picture.as_ref()?;

        Some(Bindings::Projected {
            image: Group::new(
                &self.uniforms,
                &[
                    self.camera_depth,
                    Some(self.depth.object()),
                    Some(picture.image().object()),
                ],
            ),
        })
    }
}
