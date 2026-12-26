//! What an application gives the WGSL of its custom material to read, in the GPU's memory: its own uniforms
//! (`u.<name>`) and its textures, in the material's order. Held by what draws the material (`draws`, `ground`), which
//! binds them in the material's group: the uniforms its first object, the textures after.

use super::CustomTexture;
use crate::shaders::inputs::UniformLayout;
use isard_rhi::memory::{ArrayFormat, Buffer, GROUP_OBJECTS, Gpu, Image, Object};

/// A texture of a layer: its image, its size (texels; layers, 0 for a 2D texture)
type Texture = (Image, (u32, u32, u32));

/// A custom material's uniforms and textures
pub struct Inputs {
    /// Its uniforms as its WGSL declares them: their layout, their bytes, their buffer (none without uniforms)
    layout: UniformLayout,
    bytes: Vec<u8>,
    uniforms: Option<Buffer>,
    /// Its textures, in the material's order: none until its texels are given
    textures: Vec<Option<Texture>>,
}

/// The texels an application gives for a texture, checked: its name in the shader, their format, their size (width, height, and layers: 0
/// for a 2D texture, else a 2D array), the bytes of a layer, the texels row after row, layer after layer (none: an
/// empty texture)
pub struct Texels<'a> {
    name: &'a str,
    format: ArrayFormat,
    size: (u32, u32, u32),
    layer_bytes: usize,
    data: Option<&'a [u8]>,
}

impl<'a> Texels<'a> {
    /// The texels of texture `name`
    ///
    /// # Errors
    ///
    /// A size of 0, or `data` shorter than the texels
    pub fn new(
        name: &'a str,
        format: ArrayFormat,
        size: (u32, u32, u32),
        data: Option<&'a [u8]>,
    ) -> Result<Self, String> {
        let (width, height, layers) = size;

        if width == 0 || height == 0 {
            return Err(format!("texture {name}: a size of 0"));
        }

        let layer_bytes = width as usize * height as usize * format.bytes();
        let needed = layer_bytes * layers.max(1) as usize;

        if data.is_some_and(|data| data.len() < needed) {
            return Err(format!("texture {name}: {needed} bytes expected"));
        }

        Ok(Self {
            name,
            format,
            size,
            layer_bytes,
            data,
        })
    }

    /// How a material describes the texture they fill
    fn described(&self) -> CustomTexture {
        CustomTexture {
            name: self.name.to_owned(),
            format: self.format,
            array: self.size.2 > 0,
        }
    }

    /// A texture of the GPU filled with them
    fn image(&self, gpu: &dyn Gpu) -> Result<Image, String> {
        let (width, height, layers) = self.size;
        let image = gpu.atlas(self.format, (width, height), (layers > 0).then_some(layers))?;

        if let Some(data) = self.data {
            for (layer, bytes) in data.chunks(self.layer_bytes).take(layers.max(1) as usize).enumerate() {
                gpu.write_region(&image, layer as u32, (0, 0), (width, height), bytes);
            }
        }

        Ok(image)
    }
}

impl Inputs {
    /// Of a material declaring `uniforms` (each a name and its WGSL type), all 0 until they
    /// are set, and as many textures as `textures`, none given yet
    ///
    /// # Errors
    ///
    /// A uniform's name not WGSL's, or a type it does not take
    pub fn new(gpu: &dyn Gpu, uniforms: &[(String, String)], textures: usize) -> Result<Self, String> {
        let layout = UniformLayout::new(uniforms)?;

        let bytes = vec![0; layout.size];
        let mut inputs = Self {
            layout,
            bytes: Vec::new(),
            uniforms: None,
            textures: (0..textures).map(|_| None).collect(),
        };

        // Without its buffer the whole group would be missing, and the layer not drawn, until a uniform is set
        if !uniforms.is_empty() {
            inputs.set_uniforms(gpu, &bytes);
        }
        inputs.bytes = bytes;

        Ok(inputs)
    }

    /// Its uniform `name` (as its material declares it: `u.<name>`), its numbers (column major for a matrix)
    ///
    /// # Errors
    ///
    /// No uniform of that name, or numbers not of its type
    pub fn set_uniform(&mut self, gpu: &dyn Gpu, name: &str, values: &[f64]) -> Result<(), String> {
        let mut bytes = std::mem::take(&mut self.bytes);
        let written = self.layout.write(&mut bytes, name, values);

        if written.is_ok() {
            self.set_uniforms(gpu, &bytes);
        }
        self.bytes = bytes;
        written
    }

    /// Its uniforms whole, as its WGSL lays them out
    pub fn set_uniforms(&mut self, gpu: &dyn Gpu, bytes: &[u8]) {
        match &self.uniforms {
            Some(uniforms) if uniforms.size() >= bytes.len() as u64 => gpu.write(uniforms, 0, bytes),
            _ => {
                let uniforms = gpu.uniforms(bytes.len().next_multiple_of(16) as u64);

                gpu.write(&uniforms, 0, bytes);
                self.uniforms = Some(uniforms);
            }
        }
    }

    /// Creates or replaces the texture `texels` are for, among those its material describes, `described`. A new name, or
    /// another format or kind, needs its material made again: `describe` is given its textures, and what it
    /// makes is returned. Nothing changes when any of it fails
    ///
    /// # Errors
    ///
    /// No image of that size, or the error of `describe`
    pub fn set_texture<M>(
        &mut self,
        gpu: &dyn Gpu,
        described: &[CustomTexture],
        texels: &Texels<'_>,
        describe: impl FnOnce(Vec<CustomTexture>) -> Result<M, String>,
    ) -> Result<Option<M>, String> {
        let image = texels.image(gpu)?;
        let texture = texels.described();
        let at = described.iter().position(|t| t.name == texture.name);
        let made = if at.is_some_and(|k| described[k] == texture) {
            None
        } else {
            let mut textures = described.to_vec();

            match at {
                Some(k) => textures[k] = texture,
                None => textures.push(texture),
            }

            Some(describe(textures)?)
        };
        let given = Some((image, texels.size));

        match at {
            Some(k) => self.textures[k] = given,
            None => self.textures.push(given),
        }

        Ok(made)
    }

    /// A region of its texture `name`, among those its material describes, `described`: `size` texels at `origin` of
    /// layer `layer`, `data` its texels row after row
    ///
    /// # Errors
    ///
    /// No texture of that name, a region empty or out of its bounds, or `data` shorter than its texels
    pub fn update_texture(
        &self,
        gpu: &dyn Gpu,
        (described, name): (&[CustomTexture], &str),
        (origin, size, layer): ((u32, u32), (u32, u32), u32),
        data: &[u8],
    ) -> Result<(), String> {
        let missing = || format!("no texture {name}");
        let k = described.iter().position(|t| t.name == name).ok_or_else(missing)?;
        let (image, (width, height, layers)) = self.textures[k].as_ref().ok_or_else(missing)?;
        let within = |from: u32, count: u32, all: u32| from.checked_add(count).is_some_and(|end| end <= all);

        if size.0 == 0 || size.1 == 0 {
            return Err(format!("texture {name}: an empty region"));
        }
        if !within(origin.0, size.0, *width) || !within(origin.1, size.1, *height) || layer >= (*layers).max(1) {
            return Err(format!("texture {name}: a region out of its bounds"));
        }

        let needed = size.0 as usize * size.1 as usize * described[k].format.bytes();

        if data.len() < needed {
            return Err(format!("texture {name}: {needed} bytes expected"));
        }
        gpu.write_region(image, layer, origin, size, &data[..needed]);

        Ok(())
    }

    /// The objects of the material's group: its uniforms at binding 1, its textures from 2. On the stack: asked for
    /// every draw of every frame
    #[must_use]
    pub fn objects(&self) -> [Option<Object>; GROUP_OBJECTS] {
        let mut objects = [None; GROUP_OBJECTS];

        objects[0] = self.uniforms.as_ref().map(Buffer::object);
        for (object, texture) in objects[1..].iter_mut().zip(&self.textures) {
            *object = texture.as_ref().map(|(image, _)| image.object());
        }

        objects
    }
}
