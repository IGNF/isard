//! What the page gives its own WGSL (the ground layers, the shader layers): its uniforms, declared with their types
//! when the layer is made and read as `u.<name>`, and its textures, globals by their names, sampled with
//! `isard_linear` or `isard_nearest` (or read with `textureLoad`). They take bindings 1 and up of the layer's group;
//! binding 0 is the layer's own (`isard`).

use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Textures a layer of the page's WGSL takes at most (with the raster pass's five, within the sixteen of WebGL2)
const MAX_TEXTURES: usize = 8;

/// The scalar a uniform's numbers are written as
#[derive(Clone, Copy, Debug, PartialEq)]
enum Scalar {
    F32,
    I32,
    U32,
}

/// A uniform's type: its scalar, its columns and rows (1 for a scalar or a vector's columns), as WGSL lays it out
#[derive(Clone, Copy, Debug, PartialEq)]
struct UniformType {
    scalar: Scalar,
    columns: usize,
    rows: usize,
}

impl UniformType {
    /// A type by its WGSL name (`f32`, `vec3f`, `vec2<u32>`, `mat4x4f`…); None for another
    fn parse(name: &str) -> Option<Self> {
        let name: String = name.chars().filter(|c| !c.is_whitespace()).collect();
        let scalar_of = |s: &str| match s {
            "f" | "f32" => Some(Scalar::F32),
            "i" | "i32" => Some(Scalar::I32),
            "u" | "u32" => Some(Scalar::U32),
            _ => None,
        };
        let dims = |s: &str| s.parse::<usize>().ok().filter(|n| (2..=4).contains(n));

        if let Some(scalar) = scalar_of(&name).filter(|_| name.len() == 3) {
            return Some(Self {
                scalar,
                columns: 1,
                rows: 1,
            });
        }
        if let Some(rest) = name.strip_prefix("vec") {
            let rows = dims(&rest[..1])?;
            let scalar = scalar_of(rest[1..].trim_start_matches('<').trim_end_matches('>'))?;

            return Some(Self {
                scalar,
                columns: 1,
                rows,
            });
        }

        let rest = name.strip_prefix("mat")?;
        let (columns, rows) = (dims(rest.get(..1)?)?, dims(rest.get(2..3)?)?);

        (rest.get(1..2)? == "x"
            && scalar_of(rest[3..].trim_start_matches('<').trim_end_matches('>')) == Some(Scalar::F32))
        .then_some(Self {
            scalar: Scalar::F32,
            columns,
            rows,
        })
    }

    /// Its WGSL name
    fn wgsl(self) -> String {
        let scalar = match self.scalar {
            Scalar::F32 => "f32",
            Scalar::I32 => "i32",
            Scalar::U32 => "u32",
        };

        match (self.columns, self.rows) {
            (1, 1) => scalar.to_owned(),
            (1, n) => format!("vec{n}<{scalar}>"),
            (c, r) => format!("mat{c}x{r}<{scalar}>"),
        }
    }

    /// Bytes between its columns (a vec3's column takes a vec4's), and its alignment
    fn column_stride(self) -> usize {
        if self.rows == 3 { 16 } else { self.rows * 4 }
    }

    fn align(self) -> usize {
        self.column_stride().max(4)
    }

    /// Its size in a uniform buffer
    fn size(self) -> usize {
        if self.columns == 1 {
            self.rows * 4
        } else {
            self.columns * self.column_stride()
        }
    }
}

/// The uniforms of the application's code: each by name, its type and offset, laid out as WGSL does
pub(crate) struct UniformLayout {
    fields: BTreeMap<String, (UniformType, usize)>,
    /// In declaration order
    order: Vec<String>,
    size: usize,
}

/// The declarations of a layer's inputs in its shader, in `group`: the uniforms of `layout` (`u`), the samplers, then
/// the textures' (`textures`)
pub(crate) fn declarations(layout: &UniformLayout, textures: &str, group: u32) -> String {
    format!(
        "{}@group({group}) @binding(2) var isard_linear: sampler;\n@group({group}) @binding(3) var isard_nearest: sampler;\n{textures}",
        layout.wgsl(group)
    )
}

impl UniformLayout {
    pub(crate) fn new(declarations: &[(String, String)]) -> Result<Self, String> {
        let mut fields = BTreeMap::new();
        let mut order = Vec::new();
        let mut size = 0usize;

        for (name, kind) in declarations {
            if !is_wgsl_name(name) {
                return Err(format!("uniform {name:?}: not a WGSL name"));
            }

            let uniform_type =
                UniformType::parse(kind).ok_or_else(|| format!("uniform {name}: unknown type {kind}"))?;
            let offset = size.next_multiple_of(uniform_type.align());

            size = offset + uniform_type.size();
            fields.insert(name.clone(), (uniform_type, offset));
            order.push(name.clone());
        }

        Ok(Self {
            fields,
            order,
            size: size.max(4).next_multiple_of(16),
        })
    }

    /// The WGSL of the struct (`u` in the shader, binding 1 of `group`), padded to its buffer's size (a multiple of
    /// 16 bytes, as WebGL2 binds it); a placeholder member when there is none
    fn wgsl(&self, group: u32) -> String {
        let end = self
            .fields
            .values()
            .map(|(uniform_type, offset)| offset + uniform_type.size())
            .max()
            .unwrap_or(0);
        let declared = self.order.iter().fold(String::new(), |mut out, name| {
            let _ = writeln!(out, "  {name}: {},", self.fields[name].0.wgsl());

            out
        });
        let members = (0..(self.size - end) / 4).fold(declared, |mut out, pad| {
            let _ = writeln!(out, "  isard_pad{pad}: f32,");

            out
        });

        format!("struct Uniforms {{\n{members}}}\n@group({group}) @binding(1) var<uniform> u: Uniforms;\n")
    }

    /// Writes `values` (column major for matrices, the vec3 columns padded) as uniform `name` into `bytes`
    fn write(&self, bytes: &mut [u8], name: &str, values: &[f64]) -> Result<(), String> {
        let &(uniform_type, offset) = self
            .fields
            .get(name)
            .ok_or_else(|| format!("no uniform {name} declared"))?;
        let (columns, rows) = (uniform_type.columns, uniform_type.rows);

        if values.len() != columns * rows {
            return Err(format!(
                "uniform {name}: {} numbers, {} expected",
                values.len(),
                columns * rows
            ));
        }
        for (index, &value) in values.iter().enumerate() {
            let at = offset + (index / rows) * uniform_type.column_stride() + (index % rows) * 4;
            let word = match uniform_type.scalar {
                Scalar::F32 => (value as f32).to_le_bytes(),
                Scalar::I32 => (value as i32).to_le_bytes(),
                Scalar::U32 => (value as u32).to_le_bytes(),
            };

            bytes[at..at + 4].copy_from_slice(&word);
        }

        Ok(())
    }
}

/// A texture format the page's WGSL takes: its name, the format, its WGSL sample type and bytes per texel, whether it
/// can be filtered
struct TexelFormat {
    name: &'static str,
    format: wgpu::TextureFormat,
    sample: &'static str,
    bytes: u32,
    filterable: bool,
}

impl TexelFormat {
    const fn new(
        name: &'static str,
        format: wgpu::TextureFormat,
        sample: &'static str,
        bytes: u32,
        filterable: bool,
    ) -> Self {
        Self {
            name,
            format,
            sample,
            bytes,
            filterable,
        }
    }
}

/// The texture formats the page's WGSL takes
static FORMATS: [TexelFormat; 12] = [
    TexelFormat::new("r8", wgpu::TextureFormat::R8Unorm, "f32", 1, true),
    TexelFormat::new("r8ui", wgpu::TextureFormat::R8Uint, "u32", 1, false),
    TexelFormat::new("r16ui", wgpu::TextureFormat::R16Uint, "u32", 2, false),
    TexelFormat::new("r16i", wgpu::TextureFormat::R16Sint, "i32", 2, false),
    TexelFormat::new("r32ui", wgpu::TextureFormat::R32Uint, "u32", 4, false),
    TexelFormat::new("r32f", wgpu::TextureFormat::R32Float, "f32", 4, false),
    TexelFormat::new("rg16ui", wgpu::TextureFormat::Rg16Uint, "u32", 4, false),
    TexelFormat::new("rg32f", wgpu::TextureFormat::Rg32Float, "f32", 8, false),
    TexelFormat::new("rgba8", wgpu::TextureFormat::Rgba8Unorm, "f32", 4, true),
    TexelFormat::new("rgba8ui", wgpu::TextureFormat::Rgba8Uint, "u32", 4, false),
    TexelFormat::new("rgba16ui", wgpu::TextureFormat::Rgba16Uint, "u32", 8, false),
    TexelFormat::new("rgba32f", wgpu::TextureFormat::Rgba32Float, "f32", 16, false),
];

/// A texture format by name
fn format(name: &str) -> Option<&'static TexelFormat> {
    FORMATS.iter().find(|format| format.name == name)
}

/// Whether the application's name of a uniform or a texture can be a WGSL identifier
fn is_wgsl_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The view of a texture of `depth` (0 for a 2D texture, else the layers of a 2D array)
fn view_dimension(depth: u32) -> wgpu::TextureViewDimension {
    if depth > 0 {
        wgpu::TextureViewDimension::D2Array
    } else {
        wgpu::TextureViewDimension::D2
    }
}

/// A texture of the page's WGSL: its format and size (texels; `depth` 0 for a 2D texture, else the layers of a 2D
/// array)
struct Texture {
    handle: wgpu::Texture,
    view: wgpu::TextureView,
    format: &'static TexelFormat,
    size: (u32, u32, u32),
}

impl Texture {
    /// Its declaration in the shader
    fn wgsl(&self, name: &str, group: u32, binding: u32) -> String {
        let kind = if self.size.2 > 0 {
            "texture_2d_array"
        } else {
            "texture_2d"
        };

        format!(
            "@group({group}) @binding({binding}) var {name}: {kind}<{}>;\n",
            self.format.sample
        )
    }

    /// Its entry in the layout of the layer's group
    fn layout_entry(&self, binding: u32, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
        wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Texture {
                sample_type: match self.format.sample {
                    "u32" => wgpu::TextureSampleType::Uint,
                    "i32" => wgpu::TextureSampleType::Sint,
                    _ => wgpu::TextureSampleType::Float {
                        filterable: self.format.filterable,
                    },
                },
                view_dimension: view_dimension(self.size.2),
                multisampled: false,
            },
            count: None,
        }
    }
}

/// A region of a texture of the page's WGSL, texels: `width` × `height` at (`x`, `y`) of layer `layer` (0 for a 2D
/// texture)
#[derive(Clone, Copy)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub layer: u32,
    pub width: u32,
    pub height: u32,
}

/// Writes `layers` layers of texels into a region of a texture
fn write_region(queue: &wgpu::Queue, texture: &Texture, region: Region, layers: u32, data: &[u8]) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture.handle,
            mip_level: 0,
            origin: wgpu::Origin3d {
                x: region.x,
                y: region.y,
                z: region.layer,
            },
            aspect: wgpu::TextureAspect::All,
        },
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(region.width * texture.format.bytes),
            rows_per_image: Some(region.height),
        },
        wgpu::Extent3d {
            width: region.width,
            height: region.height,
            depth_or_array_layers: layers,
        },
    );
}

/// The page's uniforms and textures of a layer: their declarations, their values, their buffer and textures, and the
/// stages reading them
pub struct Inputs {
    layout: UniformLayout,
    /// The uniforms as written to their buffer
    values: Vec<u8>,
    buffer: wgpu::Buffer,
    samplers: (wgpu::Sampler, wgpu::Sampler),
    textures: BTreeMap<String, Texture>,
    visibility: wgpu::ShaderStages,
}

impl Inputs {
    /// `uniforms`: their names and WGSL types (`f32`, `vec2f`, `vec4<u32>`, `mat4x4f`…), read in `visibility`
    pub fn new(
        device: &wgpu::Device,
        uniforms: &[(String, String)],
        visibility: wgpu::ShaderStages,
    ) -> Result<Self, String> {
        let layout = UniformLayout::new(uniforms)?;
        let sampler = |filter| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("page inputs"),
                mag_filter: filter,
                min_filter: filter,
                ..Default::default()
            })
        };

        Ok(Self {
            values: vec![0; layout.size],
            buffer: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("page uniforms"),
                size: layout.size as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            layout,
            samplers: (sampler(wgpu::FilterMode::Linear), sampler(wgpu::FilterMode::Nearest)),
            textures: BTreeMap::new(),
            visibility,
        })
    }

    /// A uniform; numbers for any type (matrices column major)
    pub fn set_uniform(&mut self, name: &str, values: &[f64]) -> Result<(), String> {
        self.layout.write(&mut self.values, name, values)
    }

    /// Writes the uniforms to their buffer
    pub fn write(&self, queue: &wgpu::Queue) {
        queue.write_buffer(&self.buffer, 0, &self.values);
    }

    /// Creates (or replaces) texture `name`: `depth` 0 for a 2D texture, else the layers of a 2D array; `data`
    /// (optional): its texels, row after row, layer after layer. The layer's pipeline is to be made again: the shader
    /// declares it
    pub fn set_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        name: &str,
        format_name: &str,
        (width, height, depth): (u32, u32, u32),
        data: Option<&[u8]>,
    ) -> Result<(), String> {
        let format = format(format_name).ok_or_else(|| format!("unknown texture format {format_name}"))?;

        if !is_wgsl_name(name) {
            return Err(format!("texture {name:?}: not a WGSL name"));
        }
        if !self.textures.contains_key(name) && self.textures.len() >= MAX_TEXTURES {
            return Err(format!("too many textures ({MAX_TEXTURES} at most)"));
        }

        let expected = u64::from(width) * u64::from(height) * u64::from(depth.max(1)) * u64::from(format.bytes);

        if width == 0 || height == 0 {
            return Err(format!("texture {name}: bad size {width} × {height} × {depth}"));
        }
        if data.is_some_and(|d| (d.len() as u64) < expected) {
            return Err(format!(
                "texture {name}: {} bytes, {expected} expected",
                data.map_or(0, <[u8]>::len)
            ));
        }

        let layers = if depth > 0 {
            crate::render::array_layers(depth)
        } else {
            1
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(name),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: layers,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: format.format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(view_dimension(depth)),
            ..Default::default()
        });
        let texture = Texture {
            handle: texture,
            view,
            format,
            size: (width, height, depth),
        };

        if let Some(data) = data {
            let whole = Region {
                x: 0,
                y: 0,
                layer: 0,
                width,
                height,
            };

            write_region(queue, &texture, whole, depth.max(1), &data[..expected as usize]);
        }
        self.textures.insert(name.to_owned(), texture);

        Ok(())
    }

    /// Replaces a region of texture `name` with `data` (its texels, row after row)
    pub fn update_texture(&self, queue: &wgpu::Queue, name: &str, region: Region, data: &[u8]) -> Result<(), String> {
        let texture = self.textures.get(name).ok_or_else(|| format!("no texture {name}"))?;
        let expected = u64::from(region.width) * u64::from(region.height) * u64::from(texture.format.bytes);
        let (width, height, depth) = texture.size;
        let fits = region.x.checked_add(region.width).is_some_and(|x| x <= width)
            && region.y.checked_add(region.height).is_some_and(|y| y <= height)
            && region.layer < depth.max(1);

        if (data.len() as u64) < expected || !fits || region.width == 0 || region.height == 0 {
            return Err(format!("texture {name}: region out of its bounds or too few bytes"));
        }
        write_region(queue, texture, region, 1, &data[..expected as usize]);

        Ok(())
    }

    /// Their declarations in the shader, in `group`: the uniforms (`u`), the samplers, the textures
    pub fn wgsl(&self, group: u32) -> String {
        let textures: String = (4..)
            .zip(&self.textures)
            .map(|(binding, (name, texture))| texture.wgsl(name, group, binding))
            .collect();

        declarations(&self.layout, &textures, group)
    }

    /// Their entries in the layout of the layer's group (bindings 1 and up)
    pub fn layout_entries(&self) -> Vec<wgpu::BindGroupLayoutEntry> {
        let sampler = |binding, kind| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: self.visibility,
            ty: wgpu::BindingType::Sampler(kind),
            count: None,
        };

        [
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: self.visibility,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            sampler(2, wgpu::SamplerBindingType::Filtering),
            sampler(3, wgpu::SamplerBindingType::NonFiltering),
        ]
        .into_iter()
        .chain(
            (4..)
                .zip(self.textures.values())
                .map(|(binding, texture)| texture.layout_entry(binding, self.visibility)),
        )
        .collect()
    }

    /// Their entries in the layer's group (bindings 1 and up)
    pub fn group_entries(&self) -> Vec<wgpu::BindGroupEntry<'_>> {
        [
            wgpu::BindGroupEntry {
                binding: 1,
                resource: self.buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(&self.samplers.0),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::Sampler(&self.samplers.1),
            },
        ]
        .into_iter()
        .chain(
            (4..)
                .zip(self.textures.values())
                .map(|(binding, texture)| wgpu::BindGroupEntry {
                    binding,
                    resource: wgpu::BindingResource::TextureView(&texture.view),
                }),
        )
        .collect()
    }
}
