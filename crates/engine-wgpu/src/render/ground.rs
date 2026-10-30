//! Ground layer: a fragment shader of the application's, run over the ground itself: the tiles the raster pass just
//! drew are drawn once more with it, so it lies on the relief exactly as the basemap does, at any tilt, and costs one
//! fragment per pixel of ground where it shows. For fields the application computes and the GPU draws: water depth
//! from a terrain grid and levels per section, a heat map…
//!
//! The application gives a WGSL function `fn ground(offset: vec2f) -> vec4f`: the color (premultiplied alpha) of the
//! ground at `offset`, the Mercator offset of the pixel from the layer's anchor, exact to the millimetre (worked out
//! from the position relative to the camera, never from absolute f32 coordinates). Its uniforms are declared with
//! their types when the layer is made and read as `u.<name>`; its textures are globals by their names, sampled with
//! `isard_linear` or `isard_nearest` (or read with `textureLoad`); `isard.zoom`, `isard.pixel_ratio` and
//! `ISARD_CIRCUMFERENCE` come with them. Only the ground tiles that meet the layer's bounds are drawn.

use crate::engine::Engine;
use crate::layer::{Encode, Frame, FramePass, Layer};
use crate::render::raster::VERTEX;
use crate::render::view;
use glam::DVec2;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::ops::Range;
use wasm_bindgen::prelude::*;

/// Textures a ground layer takes at most (with the raster pass's five, within the sixteen of WebGL2)
const MAX_TEXTURES: usize = 8;

/// What follows the application's code: the fragment shader, its bounds and fog
const MAIN: &str = r"
// Mercator offset of this pixel from the layer's anchor, on the copy of the world its bounds start on: drawn on the
// copy nearest the camera's center, a layer across the antimeridian vanished once the center crossed it
fn isard_offset(plane: vec2<f32>) -> vec2<f32> {
  var offset = isard.anchor_offset + plane / view.up.w;
  offset.x = isard.bounds.x + (offset.x - isard.bounds.x - floor(offset.x - isard.bounds.x));
  return offset;
}

@fragment
fn isard_fragment(in: Out) -> @location(0) vec4<f32> {
  let offset = isard_offset(in.plane);
  var c = ground(offset);
  if (any(offset < isard.bounds.xy) || any(offset > isard.bounds.zw) || c.a <= 0.0) {
    discard;
  }
  if (isard.range.y > 0.0) {
    c = vec4<f32>(mix(c.rgb, isard.fog.rgb * c.a, smoothstep(isard.range.x, isard.range.y, in.distance)), c.a);
  }
  return c;
}
";

/// The engine's uniforms of a ground layer (`isard` in its shader)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct IsardUniforms {
    anchor_offset: [f32; 2],
    zoom: f32,
    pixel_ratio: f32,
    bounds: [f32; 4],
    fog: [f32; 4],
    range: [f32; 4],
}

const ISARD_STRUCT: &str = "struct Isard {
  anchor_offset: vec2<f32>,
  zoom: f32,
  pixel_ratio: f32,
  bounds: vec4<f32>,
  fog: vec4<f32>,
  range: vec4<f32>,
}
@group(2) @binding(0) var<uniform> isard: Isard;
@group(2) @binding(2) var isard_linear: sampler;
@group(2) @binding(3) var isard_nearest: sampler;
";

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
struct UniformLayout {
    fields: BTreeMap<String, (UniformType, usize)>,
    /// In declaration order
    order: Vec<String>,
    size: usize,
}

impl UniformLayout {
    fn new(declarations: &[(String, String)]) -> Result<Self, String> {
        let mut fields = BTreeMap::new();
        let mut order = Vec::new();
        let mut size = 0usize;

        for (name, kind) in declarations {
            if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') || name.is_empty() {
                return Err(format!("ground uniform {name:?}: not a WGSL name"));
            }

            let t = UniformType::parse(kind).ok_or_else(|| format!("ground uniform {name}: unknown type {kind}"))?;
            let offset = size.next_multiple_of(t.align());

            size = offset + t.size();
            fields.insert(name.clone(), (t, offset));
            order.push(name.clone());
        }

        Ok(Self {
            fields,
            order,
            size: size.max(4).next_multiple_of(16),
        })
    }

    /// The WGSL of the struct (`u` in the shader); a placeholder member when there is none
    fn wgsl(&self) -> String {
        let members: String = if self.order.is_empty() {
            "  isard_none: f32,\n".to_owned()
        } else {
            self.order.iter().fold(String::new(), |mut out, name| {
                let _ = writeln!(out, "  {name}: {},", self.fields[name].0.wgsl());

                out
            })
        };

        format!("struct Uniforms {{\n{members}}}\n@group(2) @binding(1) var<uniform> u: Uniforms;\n")
    }

    /// Writes `values` (column major for matrices, the vec3 columns padded) as uniform `name` into `bytes`
    fn write(&self, bytes: &mut [u8], name: &str, values: &[f64]) -> Result<(), String> {
        let &(t, offset) = self
            .fields
            .get(name)
            .ok_or_else(|| format!("no uniform {name} declared for the ground shader"))?;

        if values.len() != t.columns * t.rows {
            return Err(format!(
                "ground uniform {name}: {} numbers, {} expected",
                values.len(),
                t.columns * t.rows
            ));
        }
        for (k, &v) in values.iter().enumerate() {
            let at = offset + (k / t.rows) * t.column_stride() + (k % t.rows) * 4;
            let word = match t.scalar {
                Scalar::F32 => (v as f32).to_le_bytes(),
                Scalar::I32 => (v as i32).to_le_bytes(),
                Scalar::U32 => (v as u32).to_le_bytes(),
            };

            bytes[at..at + 4].copy_from_slice(&word);
        }

        Ok(())
    }
}

/// A texture format by name: the format, its WGSL sample type and bytes per texel, whether it can be filtered
fn format(name: &str) -> Option<(wgpu::TextureFormat, &'static str, u32, bool)> {
    use wgpu::TextureFormat as F;

    Some(match name {
        "r8" => (F::R8Unorm, "f32", 1, true),
        "r8ui" => (F::R8Uint, "u32", 1, false),
        "r16ui" => (F::R16Uint, "u32", 2, false),
        "r16i" => (F::R16Sint, "i32", 2, false),
        "r32ui" => (F::R32Uint, "u32", 4, false),
        "r32f" => (F::R32Float, "f32", 4, false),
        "rg16ui" => (F::Rg16Uint, "u32", 4, false),
        "rg32f" => (F::Rg32Float, "f32", 8, false),
        "rgba8" => (F::Rgba8Unorm, "f32", 4, true),
        "rgba8ui" => (F::Rgba8Uint, "u32", 4, false),
        "rgba16ui" => (F::Rgba16Uint, "u32", 8, false),
        "rgba32f" => (F::Rgba32Float, "f32", 16, false),
        _ => return None,
    })
}

/// A texture of a ground layer: its format and size (texels; `depth` 0 for a 2D texture, else the layers of a 2D
/// array)
struct Texture {
    handle: wgpu::Texture,
    view: wgpu::TextureView,
    format: &'static str,
    size: (u32, u32, u32),
}

impl Texture {
    /// Its declaration in the shader
    fn wgsl(&self, name: &str, binding: usize) -> String {
        let (_, sample, _, _) = format(self.format).unwrap_or((wgpu::TextureFormat::R8Unorm, "f32", 1, true));
        let kind = if self.size.2 > 0 {
            "texture_2d_array"
        } else {
            "texture_2d"
        };

        format!("@group(2) @binding({binding}) var {name}: {kind}<{sample}>;\n")
    }

    /// Its entry in the layout of the layer's group
    fn layout_entry(&self, binding: u32) -> wgpu::BindGroupLayoutEntry {
        let (_, sample, _, filterable) = format(self.format).unwrap_or((wgpu::TextureFormat::R8Unorm, "f32", 1, true));

        wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: match sample {
                    "u32" => wgpu::TextureSampleType::Uint,
                    "i32" => wgpu::TextureSampleType::Sint,
                    _ => wgpu::TextureSampleType::Float { filterable },
                },
                view_dimension: if self.size.2 > 0 {
                    wgpu::TextureViewDimension::D2Array
                } else {
                    wgpu::TextureViewDimension::D2
                },
                multisampled: false,
            },
            count: None,
        }
    }
}

/// A region of a ground layer's texture, texels: `width` × `height` at (`x`, `y`) of layer `layer` (0 for a 2D
/// texture)
#[derive(Clone, Copy)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub layer: u32,
    pub width: u32,
    pub height: u32,
}

/// What draws the layer: its pipeline and group, made again when its textures change or the relief comes or goes
struct Pipeline {
    render: wgpu::RenderPipeline,
    group: wgpu::BindGroup,
    /// Made for a ground in relief (its depth tested)
    lifted: bool,
}

/// A ground layer: the application's WGSL `ground(offset)` over the ground's tiles, its own uniforms and textures,
/// inside its Mercator bounds
pub struct GroundLayer {
    code: String,
    circumference: f64,
    layout: UniformLayout,
    /// The application's uniforms as written to their buffer
    values: Vec<u8>,
    isard: wgpu::Buffer,
    uniforms: wgpu::Buffer,
    samplers: (wgpu::Sampler, wgpu::Sampler),
    textures: BTreeMap<String, Texture>,
    /// None until made, and again when the textures change
    pipeline: Option<Pipeline>,
    /// Mercator anchor of the offsets, and bounds (Mercator)
    anchor: DVec2,
    min: DVec2,
    max: DVec2,
    /// Drawn at all (the application's toggle)
    pub visible: bool,
    /// This frame's runs of ground tiles in its bounds
    runs: Vec<Range<u32>>,
}

impl GroundLayer {
    /// `circumference`: the body's, in metres (`ISARD_CIRCUMFERENCE`); `uniforms`: their names and WGSL types
    fn new(
        device: &wgpu::Device,
        code: &str,
        uniforms: &[(String, String)],
        circumference: f64,
        anchor: DVec2,
        (min, max): (DVec2, DVec2),
    ) -> Result<Self, String> {
        let layout = UniformLayout::new(uniforms)?;
        let buffer = |label, size| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let sampler = |filter| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("ground"),
                mag_filter: filter,
                min_filter: filter,
                ..Default::default()
            })
        };

        Ok(Self {
            code: code.to_owned(),
            circumference,
            values: vec![0; layout.size],
            isard: buffer("ground isard", size_of::<IsardUniforms>() as u64),
            uniforms: buffer("ground uniforms", layout.size as u64),
            layout,
            samplers: (sampler(wgpu::FilterMode::Linear), sampler(wgpu::FilterMode::Nearest)),
            textures: BTreeMap::new(),
            pipeline: None,
            anchor,
            min,
            max,
            visible: true,
            runs: Vec::new(),
        })
    }

    /// A uniform of the application's code; numbers for any type (matrices column major)
    fn set_uniform(&mut self, name: &str, values: &[f64]) -> Result<(), String> {
        self.layout.write(&mut self.values, name, values)
    }

    /// Creates (or replaces) texture `name`: `depth` 0 for a 2D texture, else the layers of a 2D array; `data`
    /// (optional): its texels, row after row, layer after layer
    fn set_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        name: &str,
        format_name: &str,
        (width, height, depth): (u32, u32, u32),
        data: Option<&[u8]>,
    ) -> Result<(), String> {
        let (format, _, bytes, _) =
            format(format_name).ok_or_else(|| format!("unknown texture format {format_name}"))?;

        if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') || name.is_empty() {
            return Err(format!("ground texture {name:?}: not a WGSL name"));
        }
        if !self.textures.contains_key(name) && self.textures.len() >= MAX_TEXTURES {
            return Err(format!(
                "too many textures in the ground layer ({MAX_TEXTURES} at most)"
            ));
        }

        let expected = u64::from(width) * u64::from(height) * u64::from(depth.max(1)) * u64::from(bytes);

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
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(if depth > 0 {
                wgpu::TextureViewDimension::D2Array
            } else {
                wgpu::TextureViewDimension::D2
            }),
            ..Default::default()
        });
        let texture = Texture {
            handle: texture,
            view,
            format: format_name_static(format_name),
            size: (width, height, depth),
        };

        if let Some(data) = data {
            write_region(
                queue,
                &texture,
                Region {
                    x: 0,
                    y: 0,
                    layer: 0,
                    width,
                    height,
                },
                depth.max(1),
                &data[..expected as usize],
            );
        }
        // The shader declares it: made again with it
        self.pipeline = None;
        self.textures.insert(name.to_owned(), texture);

        Ok(())
    }

    /// Replaces a region of texture `name` with `data` (its texels, row after row)
    fn update_texture(&self, queue: &wgpu::Queue, name: &str, region: Region, data: &[u8]) -> Result<(), String> {
        let t = self.textures.get(name).ok_or_else(|| format!("no texture {name}"))?;
        let (_, _, bytes, _) = format(t.format).ok_or("unknown format")?;
        let expected = u64::from(region.width) * u64::from(region.height) * u64::from(bytes);
        let fits = region.x.checked_add(region.width).is_some_and(|x| x <= t.size.0)
            && region.y.checked_add(region.height).is_some_and(|y| y <= t.size.1)
            && region.layer < t.size.2.max(1);

        if (data.len() as u64) < expected || !fits || region.width == 0 || region.height == 0 {
            return Err(format!("texture {name}: region out of its bounds or too few bytes"));
        }
        write_region(queue, t, region, 1, &data[..expected as usize]);

        Ok(())
    }

    /// Its pipeline and group for the textures it has; the compilation's errors reported in the console
    fn make_pipeline(&self, frame: &Frame, lifted: bool) -> Pipeline {
        let device = frame.device;
        let declarations: String = (4..)
            .zip(&self.textures)
            .map(|(binding, (name, t))| t.wgsl(name, binding))
            .collect();
        let source = format!(
            "{}\n{VERTEX}\n{ISARD_STRUCT}{}{declarations}const ISARD_CIRCUMFERENCE: f32 = {:.3};\n\n{}\n{MAIN}",
            view::WGSL,
            self.layout.wgsl(),
            self.circumference,
            self.code,
        );
        let uniform = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let sampler = |binding, kind| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(kind),
            count: None,
        };
        let entries: Vec<wgpu::BindGroupLayoutEntry> = [
            uniform(0),
            uniform(1),
            sampler(2, wgpu::SamplerBindingType::Filtering),
            sampler(3, wgpu::SamplerBindingType::NonFiltering),
        ]
        .into_iter()
        .chain(
            (4..)
                .zip(self.textures.values())
                .map(|(binding, t)| t.layout_entry(binding)),
        )
        .collect();
        let errors = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ground layer"),
            entries: &entries,
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ground layer"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ground layer"),
            bind_group_layouts: &[Some(frame.view_layout), Some(frame.ground.layout()), Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = pipeline(device, &pipeline_layout, &module, frame.shared.target(), lifted);
        let group_entries: Vec<wgpu::BindGroupEntry> = [
            wgpu::BindGroupEntry {
                binding: 0,
                resource: self.isard.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: self.uniforms.as_entire_binding(),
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
                .map(|(binding, t)| wgpu::BindGroupEntry {
                    binding,
                    resource: wgpu::BindingResource::TextureView(&t.view),
                }),
        )
        .collect();
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ground layer"),
            layout: &layout,
            entries: &group_entries,
        });

        wasm_bindgen_futures::spawn_local(async move {
            if let Some(error) = errors.pop().await {
                web_sys::console::error_1(&format!("isard: the ground shader does not compile: {error}").into());
            }
        });

        Pipeline {
            render: pipeline,
            group,
            lifted,
        }
    }
}

/// The name of a known format, kept with the texture
fn format_name_static(name: &str) -> &'static str {
    [
        "r8", "r8ui", "r16ui", "r16i", "r32ui", "r32f", "rg16ui", "rg32f", "rgba8", "rgba8ui", "rgba16ui", "rgba32f",
    ]
    .into_iter()
    .find(|&n| n == name)
    .unwrap_or("r8")
}

/// Writes `layers` layers of texels into a region of a texture
fn write_region(queue: &wgpu::Queue, t: &Texture, region: Region, layers: u32, data: &[u8]) {
    let bytes = format(t.format).map_or(1, |f| f.2);

    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &t.handle,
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
            bytes_per_row: Some(region.width * bytes),
            rows_per_image: Some(region.height),
        },
        wgpu::Extent3d {
            width: region.width,
            height: region.height,
            depth_or_array_layers: layers,
        },
    );
}

/// A ground layer's pipeline: the ground's vertex shader, the layer's fragment, premultiplied; in relief, depth tested
/// against the ground drawn just before (the same depth: `@invariant`), not written
fn pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    (format, samples): (wgpu::TextureFormat, u32),
    lifted: bool,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("ground layer"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vertex"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &crate::render::raster::VERTEX_BUFFERS,
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some("isard_fragment"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            front_face: wgpu::FrontFace::Cw,
            cull_mode: (!lifted).then_some(wgpu::Face::Back),
            ..Default::default()
        },
        depth_stencil: Some(if lifted {
            wgpu::DepthStencilState {
                format: crate::gpu::DEPTH,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }
        } else {
            crate::render::no_depth()
        }),
        multisample: crate::render::multisample(samples),
        multiview_mask: None,
        cache: None,
    })
}

impl Layer for GroundLayer {
    fn draws_on_ground(&self) -> bool {
        true
    }

    fn prepare(&mut self, frame: &Frame) -> bool {
        self.runs.clear();
        if !self.visible {
            return false;
        }

        let (min, max) = (self.min, self.max);

        self.runs = frame
            .ground
            .ground_runs(|a, b| a.x <= max.x && a.y <= max.y && b.x >= min.x && b.y >= min.y);
        // Made for the relief or not: depth tested in relief only
        let lifted = frame.ground.ground_lifted();

        if self.pipeline.as_ref().is_none_or(|p| p.lifted != lifted) {
            self.pipeline = Some(self.make_pipeline(frame, lifted));
        }

        let offset = frame.camera.center - self.anchor;
        let (lo, hi) = (self.min - self.anchor, self.max - self.anchor);
        let ([fr, fg, fb], [start, end]) = frame.fog.unwrap_or(([0.0; 3], [0.0; 2]));

        frame.queue.write_buffer(
            &self.isard,
            0,
            bytemuck::bytes_of(&IsardUniforms {
                anchor_offset: [offset.x as f32, offset.y as f32],
                zoom: frame.camera.zoom as f32,
                pixel_ratio: frame.pixel_ratio as f32,
                bounds: [lo.x as f32, lo.y as f32, hi.x as f32, hi.y as f32],
                fog: [fr, fg, fb, 0.0],
                range: [start, end, 0.0, 0.0],
            }),
        );
        frame.queue.write_buffer(&self.uniforms, 0, &self.values);

        false
    }

    fn encode(&self, frame: &mut FramePass<'_>, encode: &Encode) {
        let pass = frame.render();

        let Some(Pipeline { render, group, .. }) = &self.pipeline else {
            return;
        };

        if self.runs.is_empty() {
            return;
        }
        pass.set_pipeline(render);
        pass.set_bind_group(0, encode.view_group, &[]);
        pass.set_bind_group(2, group, &[]);
        encode.ground.encode_ground(pass, encode.view, encode.grid, &self.runs);
    }
}

#[wasm_bindgen]
impl Engine {
    /// Ground layer running `code` (WGSL defining `fn ground(offset: vec2f) -> vec4f`, see `render::ground`) over the
    /// ground; `names` and `types`: its uniforms (`f32`, `vec2f`, `vec4<u32>`, `mat4x4f`…), read as `u.<name>`;
    /// `anchor`: Mercator point the offsets are taken from; bounds: Mercator box it shows in. Compilation errors are
    /// reported in the console when the layer is first drawn
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) on a uniform's name or type WGSL does not take
    #[wasm_bindgen(js_name = addGround)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn add_ground(
        &mut self,
        code: &str,
        names: Vec<String>,
        types: Vec<String>,
        anchor_x: f64,
        anchor_y: f64,
        min_x: f64,
        min_y: f64,
        max_x: f64,
        max_y: f64,
    ) -> Result<u32, JsValue> {
        let uniforms: Vec<(String, String)> = names.into_iter().zip(types).collect();
        let layer = GroundLayer::new(
            &self.gpu.device,
            code,
            &uniforms,
            self.camera.body.circumference(),
            DVec2::new(anchor_x, anchor_y),
            (DVec2::new(min_x, min_y), DVec2::new(max_x, max_y)),
        )
        .map_err(|e| JsValue::from_str(&e))?;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// Moves the Mercator box (0-1) a ground layer shows in
    #[wasm_bindgen(js_name = setGroundBounds)]
    pub fn set_ground_bounds(&mut self, id: u32, min_x: f64, min_y: f64, max_x: f64, max_y: f64) {
        if let Some(layer) = self.layer_mut::<GroundLayer>(id) {
            (layer.min, layer.max) = (DVec2::new(min_x, min_y), DVec2::new(max_x, max_y));
        }
    }

    /// Shows or hides a ground layer (kept, with its uniforms and textures)
    #[wasm_bindgen(js_name = setGroundVisible)]
    pub fn set_ground_visible(&mut self, id: u32, visible: bool) {
        if let Some(layer) = self.layer_mut::<GroundLayer>(id) {
            layer.visible = visible;
        }
    }

    /// A uniform of a ground layer's code, as numbers (column major for a matrix)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when no uniform `name` was declared, or for a count of numbers not its type's
    #[wasm_bindgen(js_name = setGroundUniform)]
    pub fn set_ground_uniform(&mut self, id: u32, name: &str, values: &[f64]) -> Result<(), JsValue> {
        if let Some(layer) = self.layer_mut::<GroundLayer>(id) {
            layer.set_uniform(name, values).map_err(|e| JsValue::from_str(&e))?;
        }

        Ok(())
    }

    /// Creates the texture `name` of a ground layer (`format`: r8, r8ui, r16ui, r16i, r32ui, r32f, rg16ui, rg32f,
    /// rgba8, rgba8ui, rgba16ui, rgba32f; `depth` 0 for 2D, else a 2D array of that many layers); `data`: its texels
    /// as bytes, or undefined for an empty texture
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) on an unknown `format`, a size of 0, `data` shorter than the texels, a name WGSL does not
    /// take, or more textures than the layer takes
    #[wasm_bindgen(js_name = setGroundTexture)]
    #[expect(
        clippy::too_many_arguments,
        clippy::needless_pass_by_value,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API, handed over"
    )]
    pub fn set_ground_texture(
        &mut self,
        id: u32,
        name: &str,
        format: &str,
        width: u32,
        height: u32,
        depth: u32,
        data: Option<Box<[u8]>>,
    ) -> Result<(), JsValue> {
        let (device, queue) = (self.gpu.device.clone(), self.gpu.queue.clone());

        if let Some(layer) = self.layer_mut::<GroundLayer>(id) {
            layer
                .set_texture(&device, &queue, name, format, (width, height, depth), data.as_deref())
                .map_err(|e| JsValue::from_str(&e))?;
        }

        Ok(())
    }

    /// Replaces a region of a ground layer's texture (one layer of a 2D array)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when there is no texture `name`, or when the region is out of its bounds or `data` holds
    /// too few bytes
    #[wasm_bindgen(js_name = updateGroundTexture)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn update_ground_texture(
        &mut self,
        id: u32,
        name: &str,
        x: u32,
        y: u32,
        layer: u32,
        width: u32,
        height: u32,
        data: &[u8],
    ) -> Result<(), JsValue> {
        let queue = self.gpu.queue.clone();

        if let Some(ground) = self.layer_mut::<GroundLayer>(id) {
            let region = Region {
                x,
                y,
                layer,
                width,
                height,
            };

            ground
                .update_texture(&queue, name, region, data)
                .map_err(|e| JsValue::from_str(&e))?;
        }

        Ok(())
    }
}
