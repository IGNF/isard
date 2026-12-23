//! A layer an application draws with its own WGSL (a native shader layer: the web's `addShaderLayer` as any host's,
//! #538): its material described at run time (`isard_graphic_engine::renderer::custom`), its vertices' and instances' attributes,
//! its indices and its own uniforms written through the GPU's memory, placed at an anchor (metres east, north, up
//! there). Drawn by any backend from its list; solid, it casts the sun's shadows; picked as its features.

use crate::Frame;
use glam::DVec3;
use isard_graphic_engine::renderer::custom::{CustomAttribute, CustomMaterial, CustomRef, CustomTexture, intern};
use isard_graphic_engine::renderer::draw::{Bindings, Draw, DrawList, Mesh, Passes, Resources};
use isard_graphic_engine::shaders::inputs::UniformLayout;
use isard_rhi::memory::{ArrayFormat, Buffer, BufferUse, Gpu, Image};
use isard_rhi::memory::{Group, Handle};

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

/// A texture of a layer: its image, its size (texels; layers, 0 for a 2D texture)
type Texture = (Image, (u32, u32, u32));

/// A custom layer: its material held, its buffers in the GPU's memory, its anchor, its list. Its description grows as
/// the application gives it attributes and textures: a new one (or one of another kind) interns its material again,
/// the pipelines of the one before freed once no layer holds it
pub struct CustomLayer {
    /// Its material, held while the layer lives (its pipelines kept by the backends)
    held: CustomRef,
    /// Its description, which lays its attributes out (`CustomMaterial::interleave`)
    material: CustomMaterial,
    isard: Buffer,
    /// Its own uniforms, as its WGSL declares them (group 1, binding 1): their layout, their bytes, their buffer
    layout: UniformLayout,
    own_bytes: Vec<u8>,
    own: Option<Buffer>,
    /// Its attributes' numbers, in the material's order (kept: the vertices of a rate are written interleaved)
    arrays: Vec<Vec<f32>>,
    /// Its textures, in the material's order, and their sizes (texels; layers, 0 for a 2D texture)
    textures: Vec<Option<Texture>>,
    /// Its vertices' attributes interleaved and their count, its instances'
    vertices: Option<(Buffer, u32)>,
    instances: Option<(Buffer, u32)>,
    /// Its indices given, or the vertices' order (`sequence`: how many it holds), and their count
    indices: Option<(Buffer, u32)>,
    sequence: Option<u32>,
    /// Vertices and instances drawn when given (else as many as the attributes hold, one instance)
    counts: (Option<u32>, Option<u32>),
    /// The anchor: longitude, latitude (degrees), altitude (metres above the ellipsoid)
    anchor: DVec3,
    /// Drawn at all
    pub visible: bool,
    list: DrawList,
}

impl CustomLayer {
    /// A layer of `material` at `anchor` (longitude, latitude, altitude), nothing to draw yet; its uniforms in `gpu`'s
    /// memory
    ///
    /// # Errors
    ///
    /// Its material not well described (`custom::intern`)
    pub fn new(gpu: &dyn Gpu, material: CustomMaterial, anchor: DVec3) -> Result<Self, String> {
        let held = intern(material.clone())?;
        let layout = UniformLayout::new(&material.uniforms)?;

        Ok(Self {
            own_bytes: vec![0; layout.size],
            layout,
            arrays: material.attributes.iter().map(|_| Vec::new()).collect(),
            textures: material.textures.iter().map(|_| None).collect(),
            held,
            material,
            isard: gpu.uniforms(size_of::<IsardUniforms>() as u64),
            own: None,
            vertices: None,
            instances: None,
            indices: None,
            sequence: None,
            counts: (None, None),
            anchor,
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

    /// The vertices and instances it draws (None: as many as its attributes hold, one instance without)
    pub fn set_counts(&mut self, vertices: Option<u32>, instances: Option<u32>) {
        self.counts = (vertices, instances);
    }

    /// Its uniform `name` (as its material declares it: `u.<name>`), its numbers (column major for a matrix)
    ///
    /// # Errors
    ///
    /// No uniform of that name, or numbers not of its type
    pub fn set_uniform(&mut self, gpu: &dyn Gpu, name: &str, values: &[f64]) -> Result<(), String> {
        let mut bytes = std::mem::take(&mut self.own_bytes);
        let written = self.layout.write(&mut bytes, name, values);

        if written.is_ok() {
            self.set_uniforms(gpu, &bytes);
        }
        self.own_bytes = bytes;
        written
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
        (width, height, layers): (u32, u32, u32),
        data: Option<&[u8]>,
    ) -> Result<(), String> {
        if width == 0 || height == 0 {
            return Err(format!("texture {name}: a size of 0"));
        }

        let texel_bytes = width as usize * height as usize * format.bytes();
        let needed = texel_bytes * layers.max(1) as usize;

        if data.is_some_and(|data| data.len() < needed) {
            return Err(format!("texture {name}: {needed} bytes expected"));
        }

        let texture = CustomTexture {
            name: name.to_owned(),
            format,
            array: layers > 0,
        };
        let at = self.material.textures.iter().position(|t| t.name == name);

        if at.is_none_or(|k| self.material.textures[k] != texture) {
            let mut material = self.material.clone();

            match at {
                Some(k) => material.textures[k] = texture,
                None => material.textures.push(texture),
            }
            self.remake(material)?;
            if at.is_none() {
                self.textures.push(None);
            }
        }

        let image = gpu.atlas(format, (width, height), (layers > 0).then_some(layers))?;

        if let Some(data) = data {
            for (layer, bytes) in data.chunks(texel_bytes).take(layers.max(1) as usize).enumerate() {
                gpu.write_region(&image, layer as u32, (0, 0), (width, height), bytes);
            }
        }

        let k = at.unwrap_or(self.textures.len() - 1);

        self.textures[k] = Some((image, (width, height, layers)));

        Ok(())
    }

    /// A region of its texture `name`: `size` texels at `origin` of layer `layer`, `data` its texels row after row
    ///
    /// # Errors
    ///
    /// No texture of that name, a region out of its bounds, or `data` shorter than its texels
    pub fn update_texture(
        &self,
        gpu: &dyn Gpu,
        name: &str,
        (origin, size, layer): ((u32, u32), (u32, u32), u32),
        data: &[u8],
    ) -> Result<(), String> {
        let k = self
            .material
            .textures
            .iter()
            .position(|t| t.name == name)
            .ok_or_else(|| format!("no texture {name}"))?;
        let (image, (width, height, layers)) = self.textures[k].as_ref().ok_or_else(|| format!("no texture {name}"))?;
        let inside = origin.0 + size.0 <= *width && origin.1 + size.1 <= *height && layer < (*layers).max(1);
        let needed = size.0 as usize * size.1 as usize * self.material.textures[k].format.bytes();

        if !inside {
            return Err(format!("texture {name}: a region out of its bounds"));
        }
        if data.len() < needed {
            return Err(format!("texture {name}: {needed} bytes expected"));
        }
        gpu.write_region(image, layer, origin, size, &data[..needed]);

        Ok(())
    }

    /// Its own uniforms whole, as its WGSL lays them out (group 1, binding 1)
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

    /// Writes the engine's uniforms for the frame and lists its draw: its indices (the vertices' order without), as
    /// many instances as given or as its instances' attributes hold (one without); nothing hidden or empty
    pub fn prepare(&mut self, frame: &Frame) {
        self.list.clear(self.held.material().passes());
        if !self.visible {
            return;
        }

        let count = self.vertex_count();
        let instances = self
            .counts
            .1
            .unwrap_or_else(|| self.instances.as_ref().map_or(1, |(_, n)| *n));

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
            local: frame.view.enu_matrix(self.anchor).as_mat4().to_cols_array(),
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

    /// The passes it takes part in
    #[must_use]
    pub fn passes(&self) -> Passes {
        self.held.material().passes()
    }
}

impl isard_map::map::layer::Layer for CustomLayer {
    type Altitudes = isard_layers::relief::kept::KeptAltitudes;

    // Its uniforms written and its draw listed: it asks for no other frame
    fn update(&mut self, frame: &isard_layers::Frame<'_>, _loading: &isard_map::map::update::FrameLoading<'_>) -> bool {
        Self::prepare(self, frame);

        false
    }

    fn list(
        &self,
    ) -> Option<(
        &isard_graphic_engine::renderer::draw::DrawList,
        &dyn isard_graphic_engine::renderer::draw::Resources,
    )> {
        Some((Self::list(self), self))
    }

    fn solid(&self) -> bool {
        Self::solid(self)
    }

    // Its frame is at the anchor's copy of the world nearest the view's center
    fn repeats(&self) -> bool {
        false
    }

    fn scene_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn scene(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    fn pickable(&self) -> bool {
        CustomLayer::pickable(self)
    }
}

impl Resources for CustomLayer {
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
        // Its uniforms at 1, its textures from 2: on the stack, asked for every draw of every frame
        let mut objects = [None; isard_rhi::memory::GROUP_OBJECTS];

        objects[0] = self.own.as_ref().map(Buffer::object);
        for (object, texture) in objects[1..].iter_mut().zip(&self.textures) {
            *object = texture.as_ref().map(|(image, _)| image.object());
        }

        Some(Bindings::Custom {
            material: self.held.id(),
            group: Group::new(&self.isard, &objects),
        })
    }
}
