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
    /// Its uniforms as its WGSL declares them: their layout, their bytes, their buffer once one was written
    layout: UniformLayout,
    bytes: Vec<u8>,
    uniforms: Option<Buffer>,
    /// Its textures, in the material's order: none until its texels are given
    textures: Vec<Option<Texture>>,
}

/// The texels an application gives for a texture, checked: their format, their size (width, height, and layers: 0
/// for a 2D texture, else a 2D array), the bytes of a layer, the texels row after row, layer after layer (none: an
/// empty texture)
pub struct Texels<'a> {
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
    pub fn new(name: &str, format: ArrayFormat, size: (u32, u32, u32), data: Option<&'a [u8]>) -> Result<Self, String> {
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
            format,
            size,
            layer_bytes,
            data,
        })
    }

    /// How a material describes the texture they fill, named `name`
    #[must_use]
    pub fn described(&self, name: &str) -> CustomTexture {
        CustomTexture {
            name: name.to_owned(),
            format: self.format,
            array: self.size.2 > 0,
        }
    }
}

/// `textures` with `texture` in place of the one of its name, or after them all: None when it is there already, alike
/// (the material stays as it is)
#[must_use]
pub fn described_with(textures: &[CustomTexture], texture: CustomTexture) -> Option<Vec<CustomTexture>> {
    let at = textures.iter().position(|t| t.name == texture.name);

    if at.is_some_and(|k| textures[k] == texture) {
        return None;
    }

    let mut textures = textures.to_vec();

    match at {
        Some(k) => textures[k] = texture,
        None => textures.push(texture),
    }

    Some(textures)
}

impl Inputs {
    /// Of a material declaring `uniforms` (each a name and its WGSL type) and as many textures as `textures`, none
    /// given yet
    ///
    /// # Errors
    ///
    /// A uniform's name not WGSL's, or a type it does not take
    pub fn new(uniforms: &[(String, String)], textures: usize) -> Result<Self, String> {
        let layout = UniformLayout::new(uniforms)?;

        Ok(Self {
            bytes: vec![0; layout.size],
            layout,
            uniforms: None,
            textures: (0..textures).map(|_| None).collect(),
        })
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

    /// Makes its texture `k` (in the material's order; one past the last: a new one) of `texels`
    ///
    /// # Errors
    ///
    /// No image of that size
    pub fn set_texture(&mut self, gpu: &dyn Gpu, k: usize, texels: &Texels<'_>) -> Result<(), String> {
        let (width, height, layers) = texels.size;
        let image = gpu.atlas(texels.format, (width, height), (layers > 0).then_some(layers))?;

        if let Some(data) = texels.data {
            for (layer, bytes) in data.chunks(texels.layer_bytes).take(layers.max(1) as usize).enumerate() {
                gpu.write_region(&image, layer as u32, (0, 0), (width, height), bytes);
            }
        }
        if k == self.textures.len() {
            self.textures.push(None);
        }
        self.textures[k] = Some((image, texels.size));

        Ok(())
    }

    /// A region of its texture `k`, which its material describes as `described`: `size` texels at `origin` of layer
    /// `layer`, `data` its texels row after row
    ///
    /// # Errors
    ///
    /// The texture not made yet, a region out of its bounds, or `data` shorter than its texels
    pub fn update_texture(
        &self,
        gpu: &dyn Gpu,
        (k, described): (usize, &CustomTexture),
        (origin, size, layer): ((u32, u32), (u32, u32), u32),
        data: &[u8],
    ) -> Result<(), String> {
        let name = &described.name;
        let (image, (width, height, layers)) = self
            .textures
            .get(k)
            .and_then(Option::as_ref)
            .ok_or_else(|| format!("no texture {name}"))?;
        let inside = origin.0 + size.0 <= *width && origin.1 + size.1 <= *height && layer < (*layers).max(1);
        let needed = size.0 as usize * size.1 as usize * described.format.bytes();

        if !inside {
            return Err(format!("texture {name}: a region out of its bounds"));
        }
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
