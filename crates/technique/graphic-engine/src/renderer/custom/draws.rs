//! What a layer an application draws with its own WGSL holds and draws: its material described at run time (`super`),
//! its vertices' and instances' attributes, its indices, its textures and its own uniforms written through the GPU's
//! memory, its draw listed each frame. Drawn by any backend from its list; solid, it casts the sun's shadows; picked as
//! its features. Where it stands is the caller's (`isard_layers::custom`): its frame's matrix given to `prepare`.

use super::inputs::{Inputs, Texels};
use super::{CustomAttribute, CustomMaterial, CustomRef, intern};
use crate::renderer::draw::{Bindings, Draw, DrawList, Mesh, Resources};
use crate::renderer::frame::LayerFrame;
use crate::renderer::view::matrix;
use glam::DMat4;
use isard_rhi::memory::{ArrayFormat, Buffer, BufferUse, Gpu, Group, Handle};

/// The engine's uniforms of a custom layer (`isard` in its shader): the matrix from its own frame to the view's
/// local frame, the canvas, the time (s), the pixel ratio, the zoom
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

/// A custom layer's draws: its material held, its buffers in the GPU's memory, its list. Its description grows as
/// the application gives it attributes and textures: a new one (or one of another kind) interns its material again,
/// the pipelines of the one before freed once no layer holds it
pub struct CustomDraws {
    /// Its material, held while the layer lives (its pipelines kept by the backends)
    held: CustomRef,
    /// Its description, which lays its attributes out (`CustomMaterial::interleave`)
    material: CustomMaterial,
    isard: Buffer,
    /// Its own uniforms (group 1, binding 1) and its textures (from 2)
    inputs: Inputs,
    /// Its attributes' numbers, in the material's order (kept: the vertices of a rate are written interleaved)
    arrays: Vec<Vec<f32>>,
    /// Its vertices' attributes interleaved and their count, its instances'
    vertices: Option<(Buffer, u32)>,
    instances: Option<(Buffer, u32)>,
    /// Its indices given, or the vertices' order (`sequence`: how many it holds), and their count
    indices: Option<(Buffer, u32)>,
    sequence: Option<u32>,
    /// Vertices and instances drawn when given (else as many as the attributes hold, one instance)
    counts: (Option<u32>, Option<u32>),
    /// Drawn at all
    pub visible: bool,
    list: DrawList,
}

impl CustomDraws {
    /// Of `material`, nothing to draw yet; its uniforms in `gpu`'s memory
    ///
    /// # Errors
    ///
    /// Its material not well described (`custom::intern`)
    pub fn new(gpu: &dyn Gpu, material: CustomMaterial) -> Result<Self, String> {
        let held = intern(material.clone())?;

        Ok(Self {
            inputs: Inputs::new(gpu, &material.uniforms, material.textures.len())?,
            arrays: material.attributes.iter().map(|_| Vec::new()).collect(),
            held,
            material,
            isard: gpu.uniforms(size_of::<IsardUniforms>() as u64),
            vertices: None,
            instances: None,
            indices: None,
            sequence: None,
            counts: (None, None),
            visible: true,
            list: DrawList::default(),
        })
    }

    /// Its attributes' numbers (one array an attribute, in the material's order), written interleaved: as many
    /// vertices and instances as their shortest arrays hold; without indices given, drawn in the vertices' order
    pub fn set_attributes(&mut self, gpu: &dyn Gpu, arrays: &[&[f32]]) {
        self.arrays = self
            .material
            .attributes
            .iter()
            .enumerate()
            .map(|(k, _)| arrays.get(k).map_or_else(Vec::new, |values| values.to_vec()))
            .collect();
        self.write_rate(gpu, false);
        self.write_rate(gpu, true);
    }

    /// Creates or replaces attribute `name`: `size` numbers (1 to 4) a vertex, or an instance (`instanced`). A new
    /// name, or another size or rate, makes its material again
    ///
    /// # Errors
    ///
    /// A name the material does not take (not WGSL's, the engine's), a size out of 1 to 4, too many attributes
    pub fn set_attribute(
        &mut self,
        gpu: &dyn Gpu,
        name: &str,
        values: &[f32],
        (size, instanced): (u8, bool),
    ) -> Result<(), String> {
        let attribute = CustomAttribute {
            name: name.to_owned(),
            size,
            instanced,
        };
        let at = self.material.attributes.iter().position(|a| a.name == name);
        let before = at.map(|k| self.material.attributes[k].instanced);

        if at.is_none_or(|k| self.material.attributes[k] != attribute) {
            let mut material = self.material.clone();

            match at {
                Some(k) => material.attributes[k] = attribute,
                None => material.attributes.push(attribute),
            }
            self.remake(material)?;
            if at.is_none() {
                self.arrays.push(Vec::new());
            }
        }

        let k = at.unwrap_or(self.arrays.len() - 1);

        self.arrays[k] = values.to_vec();
        self.write_rate(gpu, instanced);
        // Moved from the other rate: that one written again without it
        if before.is_some_and(|was| was != instanced) {
            self.write_rate(gpu, !instanced);
        }

        Ok(())
    }

    /// Its indices, the vertices' order its primitives take; None: drawn in the vertices' order
    pub fn set_indices(&mut self, gpu: &dyn Gpu, indices: Option<&[u32]>) {
        self.sequence = None;
        self.indices = indices.map(|indices| {
            // A buffer of at least one index: an empty one cannot be bound
            let contents: &[u32] = if indices.is_empty() { &[0] } else { indices };

            (
                gpu.buffer(BufferUse::Indices, bytemuck::cast_slice(contents)),
                indices.len() as u32,
            )
        });
    }

    /// The vertices and instances it draws (None: as many as its attributes hold, one instance without). No more
    /// instances are drawn than its instances' attributes hold
    pub fn set_counts(&mut self, vertices: Option<u32>, instances: Option<u32>) {
        self.counts = (vertices, instances);
    }

    /// Its uniform `name` (as its material declares it: `u.<name>`), its numbers (column major for a matrix)
    ///
    /// # Errors
    ///
    /// No uniform of that name, or numbers not of its type
    pub fn set_uniform(&mut self, gpu: &dyn Gpu, name: &str, values: &[f64]) -> Result<(), String> {
        self.inputs.set_uniform(gpu, name, values)
    }

    /// Creates or replaces its texture `name`: `format`, `size` texels (width, height, and its layers: 0 for a 2D
    /// texture, else a 2D array), filled with `data` if given (its texels row after row, layer after layer). A new
    /// name, or another format or kind, makes its material again
    ///
    /// # Errors
    ///
    /// A name WGSL does not take, a size of 0, `data` shorter than the texels, too many textures, or no image of that
    /// size
    pub fn set_texture(
        &mut self,
        gpu: &dyn Gpu,
        name: &str,
        format: ArrayFormat,
        size: (u32, u32, u32),
        data: Option<&[u8]>,
    ) -> Result<(), String> {
        let texels = Texels::new(name, format, size, data)?;

        let made = self
            .inputs
            .set_texture(gpu, &self.material.textures, &texels, |textures| {
                let material = CustomMaterial {
                    textures,
                    ..self.material.clone()
                };

                Ok((intern(material.clone())?, material))
            })?;

        if let Some((held, material)) = made {
            (self.held, self.material) = (held, material);
        }

        Ok(())
    }

    /// A region of its texture `name`: `size` texels at `origin` of layer `layer`, `data` its texels row after row
    ///
    /// # Errors
    ///
    /// No texture of that name, a region empty or out of its bounds, or `data` shorter than its texels
    pub fn update_texture(
        &self,
        gpu: &dyn Gpu,
        name: &str,
        region: ((u32, u32), (u32, u32), u32),
        data: &[u8],
    ) -> Result<(), String> {
        self.inputs
            .update_texture(gpu, (&self.material.textures, name), region, data)
    }

    /// Its own uniforms whole, as its WGSL lays them out (group 1, binding 1)
    pub fn set_uniforms(&mut self, gpu: &dyn Gpu, bytes: &[u8]) {
        self.inputs.set_uniforms(gpu, bytes);
    }

    /// Its material made again from `material`, held in place of the one before (freed once no layer holds it)
    fn remake(&mut self, material: CustomMaterial) -> Result<(), String> {
        self.held = intern(material.clone())?;
        self.material = material;

        Ok(())
    }

    /// Writes the attributes of a rate (the instances', `instanced`) interleaved, as many as their shortest holds
    fn write_rate(&mut self, gpu: &dyn Gpu, instanced: bool) {
        let arrays: Vec<&[f32]> = self.arrays.iter().map(Vec::as_slice).collect();
        let values = self.material.interleave(&arrays, instanced);
        let stride: usize = self
            .material
            .attributes
            .iter()
            .filter(|a| a.instanced == instanced)
            .map(|a| usize::from(a.size.clamp(1, 4)))
            .sum();
        let written = (!values.is_empty()).then(|| {
            let usage = if instanced {
                BufferUse::Instances
            } else {
                BufferUse::Vertices
            };

            (
                gpu.buffer(usage, bytemuck::cast_slice(&values)),
                (values.len() / stride.max(1)) as u32,
            )
        });

        if instanced {
            self.instances = written;
        } else {
            self.vertices = written;
        }
    }

    /// The vertices of its draw: its indices', the count given, or as many as its vertices' attributes hold
    fn vertex_count(&self) -> u32 {
        match (&self.indices, self.sequence) {
            (Some((_, count)), None) => *count,
            _ => self
                .counts
                .0
                .unwrap_or_else(|| self.vertices.as_ref().map_or(0, |(_, n)| *n)),
        }
    }

    /// The instances of its draw: the count given, no more than its instances' attributes hold (WebGPU refuses the
    /// whole draw past them), all of them when not given, one without attributes
    fn instance_count(&self) -> u32 {
        let held = self.instances.as_ref().map(|(_, held)| *held);

        match (self.counts.1, held) {
            (Some(given), Some(held)) => given.min(held),
            (given, held) => given.or(held).unwrap_or(1),
        }
    }

    /// Writes the engine's uniforms for the frame (`local`: its own frame to the view's) and lists its draw: its
    /// indices (the vertices' order without), its instances (`instance_count`); nothing hidden or empty
    pub fn prepare<View, Altitudes: ?Sized>(&mut self, frame: &LayerFrame<'_, View, Altitudes>, local: &DMat4) {
        self.list.clear(self.held.material().passes());
        if !self.visible {
            return;
        }

        let count = self.vertex_count();
        let instances = self.instance_count();

        if count == 0 || instances == 0 {
            return;
        }
        // Drawn in the vertices' order: indices of as many, made again when their count changes
        if (self.indices.is_none() || self.sequence.is_some()) && self.sequence != Some(count) {
            let sequence: Vec<u32> = (0..count).collect();

            self.indices = Some((
                frame.gpu.buffer(BufferUse::Indices, bytemuck::cast_slice(&sequence)),
                count,
            ));
            self.sequence = Some(count);
        }

        let uniforms = IsardUniforms {
            local: matrix(local),
            size: [frame.canvas.0 as f32, frame.canvas.1 as f32],
            time: (frame.now / 1000.0) as f32,
            pixel_ratio: frame.pixel_ratio as f32,
            zoom: frame.camera.zoom as f32,
            pad: [0.0; 3],
        };

        frame.gpu.write(&self.isard, 0, bytemuck::bytes_of(&uniforms));
        self.list
            .push_instanced(self.held.material(), (Handle(0), Handle(0)), (0, count), (0, instances));
    }

    /// Its list of the frame
    #[must_use]
    pub fn list(&self) -> &DrawList {
        &self.list
    }

    /// Whether it writes the depth (casts the sun's shadows, hides what stands behind it), shown
    #[must_use]
    pub fn solid(&self) -> bool {
        self.material.solid && self.visible
    }

    /// Whether it is picked, shown
    #[must_use]
    pub fn pickable(&self) -> bool {
        self.material.pickable && self.visible
    }
}

impl Resources for CustomDraws {
    fn mesh(&self, _: &Draw) -> Option<Mesh<'_>> {
        Some(Mesh {
            vertices: self.vertices.as_ref().map(|(buffer, _)| buffer),
            indices: self.indices.as_ref().map(|(buffer, _)| buffer),
            instances: self.instances.as_ref().map(|(buffer, _)| buffer),
            more: None,
            short: false,
        })
    }

    fn bindings(&self, _: &Draw) -> Option<Bindings<'_>> {
        Some(Bindings::Custom {
            material: self.held.id(),
            group: Group::new(&self.isard, &self.inputs.objects()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::CustomDraws;
    use crate::renderer::custom::{CustomAttribute, CustomBlend, CustomMaterial, CustomTopology};
    use isard_rhi::memory::Numbers;

    #[test]
    fn no_more_instances_are_drawn_than_the_attributes_hold() {
        let gpu = Numbers::default();
        let attribute = |name: &str, instanced| CustomAttribute {
            name: name.to_owned(),
            size: 2,
            instanced,
        };
        let mut draws = CustomDraws::new(
            &gpu,
            CustomMaterial {
                code: String::new(),
                uniforms: Vec::new(),
                textures: Vec::new(),
                attributes: vec![attribute("corner", false), attribute("place", true)],
                topology: CustomTopology::Triangles,
                blend: CustomBlend::Alpha,
                solid: false,
                cull: false,
                pickable: false,
            },
        )
        .unwrap();

        draws.set_attributes(&gpu, &[&[0.0; 6], &[0.0; 10]]);
        assert_eq!(draws.instance_count(), 5);
        draws.set_counts(None, Some(8));
        assert_eq!(draws.instance_count(), 5);
        draws.set_counts(None, Some(2));
        assert_eq!(draws.instance_count(), 2);
    }
}
