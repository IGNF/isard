//! A quad: an image (a video's frames, a photo) laid on four corners in space, drawn in the frame's pass once the
//! layers are drawn, behind what stands before it (the frame's depth tested, not written). Its corners are given in
//! the view's local frame at each frame; its texture coordinates are projective (`projective`, `quads.wgsl`), the image
//! laid as the plane in perspective.

use super::{Picture, projective};
use crate::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh, Pass, Passes, Resources, Span};
use crate::renderer::graph::Listed;
use glam::DVec3;
use isard_rhi::memory::{Buffer, Gpu, Group, Handle, ImageSource};

/// Its uniforms (`quads.wgsl`'s `Quad`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct QuadUniforms {
    /// Each corner in the local frame, and its projective `q`
    corners: [[f32; 4]; 4],
    /// The opacity
    style: [f32; 4],
}

/// A quad's image on the GPU: its uniforms, the page's image, its list of the frame
pub struct QuadImage {
    uniforms: Buffer,
    picture: Option<Picture>,
    list: DrawList,
}

impl QuadImage {
    /// Its uniforms in `gpu`'s memory, no image yet (nothing drawn)
    #[must_use]
    pub fn new(gpu: &dyn Gpu) -> Self {
        Self {
            uniforms: gpu.uniforms(size_of::<QuadUniforms>() as u64),
            picture: None,
            list: DrawList::default(),
        }
    }

    /// Copies the page's image now (`size` texels): a video's current frame, called again at each new one, or a photo
    ///
    /// # Errors
    ///
    /// As `Picture::copy`
    pub fn set_image(&mut self, gpu: &dyn Gpu, source: ImageSource<'_>, size: (u32, u32)) -> Result<(), String> {
        Picture::copy(gpu, &mut self.picture, source, size)
    }

    /// Whether it has an image to show
    #[must_use]
    pub fn shown(&self) -> bool {
        self.picture.is_some()
    }

    /// Its frame: its `corners` in the view's local frame, from the image's top left, clockwise, at `opacity`; its
    /// list empty without an image
    pub fn prepare(&mut self, gpu: &dyn Gpu, corners: [DVec3; 4], opacity: f32) {
        self.list.clear(Passes::NONE.with(Pass::Color));
        if self.picture.is_none() {
            return;
        }

        let q = projective(corners);
        let uniforms = QuadUniforms {
            corners: std::array::from_fn(|i| {
                let p = corners[i];

                [p.x as f32, p.y as f32, p.z as f32, q[i] as f32]
            }),
            style: [opacity, 0.0, 0.0, 0.0],
        };

        gpu.write(&self.uniforms, 0, bytemuck::bytes_of(&uniforms));
        self.list.push_spans(
            Material::Quad,
            (Handle(0), Handle(0)),
            [Span::instances((0, 1), (0, 4))],
        );
    }

    /// Its list and what its handles name, as the frame takes them
    #[must_use]
    pub fn listed(&self) -> Listed<'_> {
        (&self.list, self as &dyn Resources).into()
    }
}

impl Resources for QuadImage {
    fn mesh(&self, _: &Draw) -> Option<Mesh<'_>> {
        // Its corners from their number alone, no buffers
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
            image: Group::new(&self.uniforms, &[Some(picture.image().object())]),
        })
    }
}
