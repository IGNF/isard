//! A layer an application draws with its own WGSL (a native shader layer: the web's `addShaderLayer` as any host's,
//! #538): its material described at run time (`isard_core::draw::custom`), its vertices' and instances' attributes,
//! its indices and its own uniforms written through the GPU's memory, placed at an anchor (metres east, north, up
//! there). Drawn by any backend from its list; solid, it casts the sun's shadows; picked as its features.

use crate::Frame;
use glam::DVec3;
use isard_core::draw::custom::{CustomMaterial, CustomRef, intern};
use isard_core::draw::gpu::{Buffer, BufferUse, Gpu};
use isard_core::draw::{Bindings, Draw, DrawList, Group, Handle, Mesh, Passes, Resources};

/// The engine's uniforms of a custom layer (`isard` in its shader): the matrix from the frame at its anchor to the
/// view's local frame, the canvas, the time (s), the pixel ratio, the zoom
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct IsardUniforms {
    local: [f32; 16],
    size: [f32; 2],
    time: f32,
    pixel_ratio: f32,
    zoom: f32,
    pad: [f32; 3],
}

/// A custom layer: its material held, its buffers in the GPU's memory, its anchor, its list
pub struct CustomLayer {
    /// Its material, held while the layer lives (its pipelines kept by the backends)
    held: CustomRef,
    /// Its description, which lays its attributes (`CustomMaterial::interleave`)
    material: CustomMaterial,
    isard: Buffer,
    /// Its own uniforms, as its WGSL declares them (group 1, binding 1)
    own: Option<Buffer>,
    /// Its vertices' attributes interleaved, its instances', its indices and their counts
    vertices: Option<Buffer>,
    instances: Option<(Buffer, u32)>,
    indices: Option<(Buffer, u32)>,
    /// The anchor: longitude, latitude (degrees), altitude (metres above the ellipsoid)
    anchor: DVec3,
    /// Drawn at all
    pub visible: bool,
    list: DrawList,
}

impl CustomLayer {
    /// A layer of `material` at `anchor` (longitude, latitude, altitude), nothing to draw yet; its uniforms in `gpu`'s
    /// memory
    #[must_use]
    pub fn new(gpu: &dyn Gpu, material: CustomMaterial, anchor: DVec3) -> Self {
        Self {
            held: intern(material.clone()),
            material,
            isard: gpu.uniforms(size_of::<IsardUniforms>() as u64),
            own: None,
            vertices: None,
            instances: None,
            indices: None,
            anchor,
            visible: true,
            list: DrawList::default(),
        }
    }

    /// Its attributes' numbers (one array an attribute, in the material's order), written interleaved: as many
    /// vertices and instances as their shortest arrays hold; without indices given, drawn in the vertices' order
    pub fn set_attributes(&mut self, gpu: &dyn Gpu, arrays: &[&[f32]]) {
        let (vertices, instances) = (
            self.material.interleave(arrays, false),
            self.material.interleave(arrays, true),
        );
        let stride = |instanced: bool| -> usize {
            self.material
                .attributes
                .iter()
                .filter(|a| a.instanced == instanced)
                .map(|a| usize::from(a.size.clamp(1, 4)))
                .sum()
        };
        let count = |values: &[f32], instanced| (values.len() / stride(instanced).max(1)) as u32;
        let buffer = |usage, values: &[f32]| gpu.buffer(usage, bytemuck::cast_slice(values));

        self.instances =
            (!instances.is_empty()).then(|| (buffer(BufferUse::Instances, &instances), count(&instances, true)));
        if vertices.is_empty() {
            self.vertices = None;
        } else {
            let n = count(&vertices, false);

            self.vertices = Some(buffer(BufferUse::Vertices, &vertices));
            // Drawn in the vertices' order until indices are given
            if self.indices.is_none() {
                self.set_indices(gpu, &(0..n).collect::<Vec<u32>>());
            }
        }
    }

    /// Its indices, the vertices' order its primitives take
    pub fn set_indices(&mut self, gpu: &dyn Gpu, indices: &[u32]) {
        self.indices = (!indices.is_empty()).then(|| {
            (
                gpu.buffer(BufferUse::Indices, bytemuck::cast_slice(indices)),
                indices.len() as u32,
            )
        });
    }

    /// Its own uniforms, as its WGSL lays them out (group 1, binding 1)
    pub fn set_uniforms(&mut self, gpu: &dyn Gpu, bytes: &[u8]) {
        match &self.own {
            Some(own) if own.size() >= bytes.len() as u64 => gpu.write(own, 0, bytes),
            _ => {
                let own = gpu.uniforms(bytes.len().next_multiple_of(16) as u64);

                gpu.write(&own, 0, bytes);
                self.own = Some(own);
            }
        }
    }

    /// Its anchor: longitude, latitude (degrees), altitude (metres above the ellipsoid)
    pub fn set_anchor(&mut self, anchor: DVec3) {
        self.anchor = anchor;
    }

    /// Writes the engine's uniforms for the frame and lists its draw: its indices, as many instances as it has (one
    /// without); nothing hidden or without vertices
    pub fn prepare(&mut self, frame: &Frame) {
        self.list.clear(self.held.material().passes());
        if !self.visible || self.vertices.is_none() {
            return;
        }

        let Some((_, count)) = &self.indices else {
            return;
        };
        let uniforms = IsardUniforms {
            local: frame.view.enu_matrix(self.anchor).as_mat4().to_cols_array(),
            size: [frame.canvas.0 as f32, frame.canvas.1 as f32],
            time: (frame.now / 1000.0) as f32,
            pixel_ratio: frame.pixel_ratio as f32,
            zoom: frame.camera.zoom as f32,
            pad: [0.0; 3],
        };
        let instances = self.instances.as_ref().map_or(1, |(_, n)| *n);

        frame.gpu.write(&self.isard, 0, bytemuck::bytes_of(&uniforms));
        self.list.push_instanced(
            self.held.material(),
            (Handle(0), Handle(0)),
            (0, *count),
            (0, instances),
        );
    }

    /// Its list of the frame
    #[must_use]
    pub fn list(&self) -> &DrawList {
        &self.list
    }

    /// Whether it writes the depth (casts the sun's shadows, hides what stands behind it)
    #[must_use]
    pub fn solid(&self) -> bool {
        self.material.solid
    }

    /// The passes it takes part in
    #[must_use]
    pub fn passes(&self) -> Passes {
        self.held.material().passes()
    }
}

impl Resources for CustomLayer {
    fn mesh(&self, _: &Draw) -> Option<Mesh<'_>> {
        Some(Mesh {
            vertices: self.vertices.as_ref(),
            indices: self.indices.as_ref().map(|(buffer, _)| buffer),
            instances: self.instances.as_ref().map(|(buffer, _)| buffer),
            more: None,
            short: false,
        })
    }

    fn bindings(&self, _: &Draw) -> Option<Bindings<'_>> {
        Some(Bindings::Custom {
            group: Group::new(&self.isard, &[self.own.as_ref().map(Buffer::object)]),
        })
    }
}
