//! Outlines drawn in space over the frame: segments, each a band a few pixels wide on screen (`outline.wgsl`), faint
//! where the scene hides it and solid where nothing does. The lines of sight are drawn with them. What the segments
//! are and their colors is their caller's (`isard_analysis::visibility`); here only their vertices, their uniforms and
//! their list of the frame.

use super::draw::{Bindings, Draw, DrawList, Material, Mesh, Pass, Passes, Resources, Span};
use super::graph::Listed;
use super::view::clip_matrix;
use glam::{DMat4, DVec3};
use isard_rhi::memory::{Buffer, BufferUse, Gpu, Group, Handle};

/// A band's uniforms (`outline.wgsl`'s `Outline`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct OutlineUniforms {
    matrix: [f32; 16],
    color: [f32; 4],
    size: [f32; 4],
}

/// Vertices of a segment: two triangles
const SEGMENT_VERTICES: u32 = 6;

/// A segment's vertices, each its corner of the band: along the segment (0, 1) and across it (-1, 1)
const CORNERS: [[f32; 2]; SEGMENT_VERTICES as usize] = [
    [0.0, -1.0],
    [1.0, -1.0],
    [1.0, 1.0],
    [0.0, -1.0],
    [1.0, 1.0],
    [0.0, 1.0],
];

/// Segments drawn in one color and one width
pub struct Band {
    /// Their ends, in the camera's local frame
    pub segments: Vec<[DVec3; 2]>,
    /// RGB, 0 to 1
    pub color: [f32; 3],
    /// Device pixels across
    pub width: f32,
}

/// The outlines on the GPU: the bands' vertices in one buffer, a band's uniforms each, their list of the frame
#[derive(Default)]
pub struct Outlines {
    /// The vertices of all the bands, and the numbers they hold: made again only when a segment moved
    vertices: Option<(Buffer, Vec<f32>)>,
    /// A band's uniforms each, kept from a frame to the next
    uniforms: Vec<Buffer>,
    list: DrawList,
}

impl Outlines {
    /// The frame's `bands` seen through `view_proj` (the camera's local frame to clip space) on a canvas of `canvas`
    /// device pixels: their vertices, their uniforms, their list (every band faint behind the scene, then every band
    /// solid in front of it); empty without a segment
    pub fn prepare(&mut self, gpu: &dyn Gpu, view_proj: &DMat4, canvas: (u32, u32), bands: &[Band]) {
        self.list.clear(Passes::NONE.with(Pass::Color));

        let numbers: Vec<f32> = bands
            .iter()
            .flat_map(|band| &band.segments)
            .flat_map(band_vertices)
            .collect();

        if numbers.is_empty() {
            self.vertices = None;

            return;
        }
        if self.vertices.as_ref().is_none_or(|(_, written)| *written != numbers) {
            let buffer = gpu.buffer(BufferUse::Vertices, bytemuck::cast_slice(&numbers));

            self.vertices = Some((buffer, numbers));
        }
        while self.uniforms.len() < bands.len() {
            self.uniforms.push(gpu.uniforms(size_of::<OutlineUniforms>() as u64));
        }

        for (band, uniforms) in bands.iter().zip(&self.uniforms) {
            let [red, green, blue] = band.color;
            let written = OutlineUniforms {
                matrix: clip_matrix(view_proj),
                color: [red, green, blue, 1.0],
                size: [canvas.0 as f32, canvas.1 as f32, band.width, 0.0],
            };

            gpu.write(uniforms, 0, bytemuck::bytes_of(&written));
        }

        for faint in [true, false] {
            let mut first = 0;

            for (index, band) in bands.iter().enumerate() {
                let end = first + band.segments.len() as u32 * SEGMENT_VERTICES;

                self.list.push_spans(
                    Material::Outline { faint },
                    (Handle(0), Handle(index as u32)),
                    (end > first).then_some(Span::instances((0, 1), (first, end))),
                );
                first = end;
            }
        }
    }

    /// Their list and what its handles name, as the frame takes them
    #[must_use]
    pub fn listed(&self) -> Listed<'_> {
        (&self.list, self as &dyn Resources).into()
    }
}

/// The numbers of a segment's six vertices: each the segment's two ends, then its corner
fn band_vertices([from, to]: &[DVec3; 2]) -> impl Iterator<Item = f32> {
    let (from, to) = (from.as_vec3(), to.as_vec3());

    CORNERS
        .into_iter()
        .flat_map(move |[along, across]| [from.x, from.y, from.z, to.x, to.y, to.z, along, across])
}

impl Resources for Outlines {
    fn mesh(&self, _: &Draw) -> Option<Mesh<'_>> {
        let (vertices, _) = self.vertices.as_ref()?;

        Some(Mesh {
            vertices: Some(vertices),
            indices: None,
            instances: None,
            more: None,
            short: false,
        })
    }

    fn bindings(&self, draw: &Draw) -> Option<Bindings<'_>> {
        let uniforms = self.uniforms.get(draw.bindings.0 as usize)?;

        Some(Bindings::Own {
            group: Group::new(uniforms, &[]),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_segment_is_six_vertices_holding_both_its_ends() {
        let numbers: Vec<f32> = band_vertices(&[DVec3::new(1.0, 2.0, 3.0), DVec3::new(4.0, 5.0, 6.0)]).collect();

        assert_eq!(numbers.len(), 6 * 8);
        assert_eq!(numbers[..8], [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 0.0, -1.0]);
        assert_eq!(numbers[40..], [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 0.0, 1.0]);
    }
}
