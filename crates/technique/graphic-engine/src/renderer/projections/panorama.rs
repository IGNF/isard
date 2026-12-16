//! A panorama's images: the oriented images of a street-level panorama projected onto the scene. A pass over the
//! screen, once the layers are drawn, puts each pixel back in the local frame from the camera's depth of the solid
//! scene and samples the cameras' images there (`panorama.wgsl`). The images arrive one by one, a layer each of an
//! array at the size of the first. Where the panorama stands, how it is turned and its cameras' calibration:
//! `isard_layers::imagery::panorama`.

use crate::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh, Pass, Passes, Resources, Span};
use crate::renderer::graph::Listed;
use crate::renderer::view::matrix;
use glam::{DMat4, DVec3};
use isard_rhi::memory::{ArrayFormat, Buffer, Gpu, Group, Handle, Image, ImageSource, Object};

/// Cameras of a panorama at most (the pass's uniforms hold as many)
pub const CAMERAS: usize = 8;

/// The pass's uniforms (`panorama.wgsl`'s `Panorama`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PanoramaUniforms {
    inverse: [f32; 16],
    center: [f32; 4],
    reach: [f32; 4],
    size: [f32; 4],
    cameras: [[f32; 16]; CAMERAS],
    intrinsics: [[f32; 4]; CAMERAS],
    sizes: [[f32; 4]; CAMERAS],
    distortions: [[f32; 4]; CAMERAS],
    limits: [[f32; 4]; CAMERAS],
}

/// A camera as the pass reads it: from the local frame to its own, its intrinsics and distortion (as
/// `isard_layers::imagery::panorama::Camera` holds them)
pub struct CameraFrame {
    /// From the view's local frame to the camera's (x right, y down, z forward)
    pub matrix: DMat4,
    /// Focal x, y, center x, y (pixels); a focal of 0: a 360° camera
    pub intrinsics: [f32; 4],
    /// Skew, width, height
    pub size: [f32; 3],
    /// Principal point of the distortion x, y, its r³ and r⁵ coefficients
    pub distortion: [f32; 4],
    /// The r⁷ coefficient and the square of the distortion's limit
    pub limits: [f32; 2],
}

/// What the pass reads of a frame, in the camera's local frame
pub struct PanoramaFrame<'a> {
    /// The camera's view's inverse (clip to local)
    pub inverse: DMat4,
    /// Where the panorama stands
    pub center: DVec3,
    /// Its backdrop sphere's radius and how far its images color the scene (local frame's pixels)
    pub reach: (f64, f64),
    /// Whether the images reach the backdrop (the camera at street level)
    pub backdrop: bool,
    /// The canvas's size (device pixels)
    pub canvas: (u32, u32),
    /// The images' opacity
    pub opacity: f32,
    /// Its cameras, in the order of their images (`CAMERAS` at most)
    pub cameras: &'a [CameraFrame],
    /// The camera's depth of the solid scene (`graph::Resource::SceneDepth`)
    pub camera_depth: Object,
}

/// A panorama's images on the GPU: the pass's uniforms, the cameras' images and which have arrived, the camera's depth
/// it reads this frame, its list of the frame
pub struct PanoramaImages {
    uniforms: Buffer,
    /// The cameras' images, a layer each, at the size of the first to arrive (the images of a panorama share one: a
    /// reduced set of them, smaller than their calibration, is read as well)
    images: Option<Image>,
    /// Images received, by camera
    loaded: Vec<bool>,
    camera_depth: Option<Object>,
    list: DrawList,
}

impl PanoramaImages {
    /// Its uniforms in `gpu`'s memory for `cameras` cameras (`CAMERAS` at most), no image yet (nothing drawn)
    #[must_use]
    pub fn new(gpu: &dyn Gpu, cameras: usize) -> Self {
        Self {
            uniforms: gpu.uniforms(size_of::<PanoramaUniforms>() as u64),
            images: None,
            loaded: vec![false; cameras.min(CAMERAS)],
            camera_depth: None,
            list: DrawList::default(),
        }
    }

    /// Copies the image of camera `index` (`size` texels): the images' array made at the size of the first. False for
    /// a camera it does not have
    ///
    /// # Errors
    ///
    /// When the array passes the GPU's largest texture, or the GPU copies no image of its kind
    pub fn set_image(
        &mut self,
        gpu: &dyn Gpu,
        index: usize,
        source: ImageSource<'_>,
        (width, height): (u32, u32),
    ) -> Result<bool, String> {
        if index >= self.loaded.len() {
            return Ok(false);
        }
        if self.images.is_none() {
            let size = (width.max(1), height.max(1));

            self.images = Some(gpu.atlas(ArrayFormat::Rgba8, size, Some(self.loaded.len() as u32))?);
        }
        if let Some(images) = &self.images {
            gpu.copy_image(source, images, index as u32)?;
            self.loaded[index] = true;
        }

        Ok(true)
    }

    /// Whether an image has arrived: the camera's depth of the solid scene is then drawn
    #[must_use]
    pub fn shown(&self) -> bool {
        self.loaded.contains(&true)
    }

    /// Its frame: its uniforms from `frame`, its list; empty until an image has arrived
    pub fn prepare(&mut self, gpu: &dyn Gpu, frame: &PanoramaFrame<'_>) {
        self.list.clear(Passes::NONE.with(Pass::Color));
        self.camera_depth = None;
        if !self.shown() {
            return;
        }

        let center = frame.center.as_vec3();
        let (radius, reach) = frame.reach;
        let mut uniforms = PanoramaUniforms {
            inverse: matrix(&frame.inverse),
            center: [center.x, center.y, center.z, radius as f32],
            reach: [
                reach as f32,
                if frame.backdrop { 1.0 } else { 0.0 },
                self.loaded.len() as f32,
                frame.opacity,
            ],
            size: [frame.canvas.0 as f32, frame.canvas.1 as f32, 0.0, 0.0],
            ..bytemuck::Zeroable::zeroed()
        };

        for (layer, camera) in frame.cameras.iter().enumerate().take(self.loaded.len()) {
            // A camera whose image has not arrived: its layer -1, left out
            let image = if self.loaded[layer] { layer as f32 } else { -1.0 };

            uniforms.cameras[layer] = matrix(&camera.matrix);
            uniforms.intrinsics[layer] = camera.intrinsics;
            uniforms.sizes[layer] = [camera.size[0], camera.size[1], camera.size[2], image];
            uniforms.distortions[layer] = camera.distortion;
            uniforms.limits[layer] = [camera.limits[0], camera.limits[1], 0.0, 0.0];
        }
        gpu.write(&self.uniforms, 0, bytemuck::bytes_of(&uniforms));
        self.camera_depth = Some(frame.camera_depth);
        self.list.push_spans(
            Material::Panorama,
            (Handle(0), Handle(0)),
            [Span::instances((0, 1), (0, 3))],
        );
    }

    /// Its list and what its handles name, as the frame takes them
    #[must_use]
    pub fn listed(&self) -> Listed<'_> {
        (&self.list, self as &dyn Resources).into()
    }
}

impl Resources for PanoramaImages {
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
        let images = self.images.as_ref()?;

        Some(Bindings::Projected {
            image: Group::new(&self.uniforms, &[self.camera_depth, Some(images.object())]),
        })
    }
}
