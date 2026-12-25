//! An eye of an immersive session (`WebXR`) laid into the session's layer: the eye's image, drawn as any frame is, over
//! the whole viewport (`Material::Eye`), then the controllers' rays over it (`Material::EyeRays`), with no depth: always
//! seen, as a pointer is. The layer is the headset's, in a format of its own (`material::EyeLayer`); the caller sets
//! the eye's viewport in it.

use super::draw::{Bindings, Draw, DrawList, Material, Mesh, Pass, Passes, Resources, Span};
use super::graph::Listed;
use super::material::{EyeLayer, RAY_VERTEX_BYTES};
use isard_rhi::memory::{Buffer, BufferUse, Gpu, Group, Handle, Image, Object};

/// The draws of its list
const EYE: Handle = Handle(0);
const RAYS: Handle = Handle(1);

/// An eye to lay: its image, the rays' vertices, the list of their draws
#[derive(Default)]
pub struct LaidEye {
    image: Option<Object>,
    rays: Option<Buffer>,
    list: DrawList,
}

impl LaidEye {
    /// The eye's `image` to lay into a layer of `format`, `rays` over it: triangles, eight numbers a vertex (its
    /// position in clip space, its color)
    pub fn prepare(&mut self, gpu: &dyn Gpu, image: &Image, format: EyeLayer, rays: &[f32]) {
        let rays: &[u8] = bytemuck::cast_slice(rays);
        let vertices = u32::try_from(rays.len()).unwrap_or(0) / RAY_VERTEX_BYTES;

        self.image = Some(image.object());
        self.rays = (vertices > 0).then(|| gpu.buffer(BufferUse::Vertices, rays));
        self.list.clear(Passes::NONE.with(Pass::Offscreen));
        self.list
            .push_spans(Material::Eye { format }, (EYE, EYE), [Span::instances((0, 1), (0, 3))]);
        if vertices > 0 {
            self.list.push_spans(
                Material::EyeRays { format },
                (RAYS, RAYS),
                [Span::instances((0, 1), (0, vertices))],
            );
        }
    }

    /// Its list and what its handles name
    #[must_use]
    pub fn listed(&self) -> Listed<'_> {
        (&self.list, self as &dyn Resources).into()
    }
}

impl Resources for LaidEye {
    fn mesh(&self, draw: &Draw) -> Option<Mesh<'_>> {
        Some(Mesh {
            // The eye is over the viewport, no buffers
            vertices: if draw.mesh == RAYS {
                Some(self.rays.as_ref()?)
            } else {
                None
            },
            indices: None,
            instances: None,
            more: None,
            short: false,
        })
    }

    fn bindings(&self, draw: &Draw) -> Option<Bindings<'_>> {
        if draw.bindings == RAYS {
            return Some(Bindings::None);
        }

        Some(Bindings::Own {
            group: Group::tables(&[Some(self.image?)]),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_rhi::memory::Numbers;

    #[test]
    fn the_rays_are_drawn_over_the_eye_when_there_are_some() {
        let gpu = Numbers::default();
        let image = gpu.image(&[0; 4], (1, 1), false).unwrap();
        let format = EyeLayer::Rgba8;
        let mut eye = LaidEye::default();
        let drawn = |eye: &LaidEye| eye.list.runs().map(|(material, _)| material).collect::<Vec<_>>();

        // A ray's ribbon: two triangles
        eye.prepare(&gpu, &image, format, &[0.0; 6 * 8]);
        assert_eq!(drawn(&eye), [Material::Eye { format }, Material::EyeRays { format }]);

        eye.prepare(&gpu, &image, format, &[]);
        assert_eq!(drawn(&eye), [Material::Eye { format }]);
    }
}
