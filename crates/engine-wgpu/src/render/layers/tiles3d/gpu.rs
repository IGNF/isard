//! The meshes of a 3D Tiles layer on the GPU: uploads of the tiles decoded here or by a worker (their typed arrays
//! copied once into the wasm heap, then into buffers made mapped), their images (copied from the bitmaps, mipmapped
//! on the GPU), the textures a worker transcoded (KTX2: compressed where the GPU takes the format). What fails is
//! dropped with the mesh, which frees it. The bitmaps are closed once the uploads are submitted (a copy from one runs
//! then)

use super::fetch::{get_array, js_get};
use crate::render::shared::loading::Resident;
use crate::render::shared::mips::Mips;
use glam::DVec3;
use tiles3d::decode::Mesh;
use tiles3d::vertices::{Quantization, SPLAT_STRIDE};
use wasm_bindgen::{JsCast, JsValue};
use wgpu::util::DeviceExt;

/// A glTF primitive on the GPU, drawn as indexed triangles: its vertices (x, y, z, u, v), indices, the feature of each
/// vertex when the tile has features
pub struct GpuPrimitive {
    pub vertices: wgpu::Buffer,
    pub indices: wgpu::Buffer,
    /// 16 bits where its vertices fit (`tiles3d::vertices::short_indices`), else 32
    pub index_format: wgpu::IndexFormat,
    pub features: Option<wgpu::Buffer>,
    /// The skin of its vertices (`tiles3d::vertices::skin`: their palette entries and weights, their feature), in a
    /// model with animations
    pub skin: Option<wgpu::Buffer>,
    /// Index count
    pub count: u32,
    /// One of the mesh's `textures`
    pub texture: Option<usize>,
    /// Base color factor of its material (the models multiply their color by it; the 3D Tiles leave it)
    pub color: [f32; 4],
    /// Its morph targets, in a model whose clips move their weights: its vertices written again as they change
    pub morph: Option<GpuMorph>,
}

/// The morph targets of a primitive on the GPU: its vertices at rest (x, y, z, u, v, as `vertices` holds them), its
/// targets' offsets (x, y, z a vertex), its set of weights in the rig, and the weights its vertices were blended at
pub struct GpuMorph {
    pub rest: Vec<f32>,
    pub offsets: Vec<Vec<f32>>,
    pub set: usize,
    pub blended: Vec<f32>,
}

impl GpuMorph {
    /// From the offsets of all the targets, one after the other (`tiles3d::vertices::morph_offsets`), of a primitive of
    /// vertices `rest`; None when they are not whole targets
    fn new(rest: Vec<f32>, offsets: &[f32], set: usize) -> Option<Self> {
        let target = rest.len() / 5 * 3;

        (target > 0 && offsets.len().is_multiple_of(target)).then(|| Self {
            offsets: offsets.chunks(target).map(<[f32]>::to_vec).collect(),
            rest,
            set,
            blended: Vec::new(),
        })
    }
}

/// Texels a row of a splats' texture (two a splat), at least: wider for a tile of more splats than this many rows
/// hold (a single file's millions), the rows kept within the `MAX_SIDE` every WebGPU device has (`splat_row`)
const SPLAT_ROW: u32 = 2048;
/// The side of a texture every device has: its rows, its width
const MAX_SIDE: u32 = 8192;
/// Bytes of a texel of a splats' texture (`Rgba32Uint`)
const SPLAT_TEXEL: u32 = 16;

/// The texels a row of the texture of `count` splats: `SPLAT_ROW`, doubled until its rows fit (`MAX_SIDE` wide at
/// most, 32 million splats)
fn splat_row(count: usize) -> u32 {
    let mut row = SPLAT_ROW;

    while (count * 2).div_ceil(row as usize) > MAX_SIDE as usize && row < MAX_SIDE {
        row *= 2;
    }

    row
}

/// A tile's points (`.pnts`, glTF points): their vertices (`pointcloud::points::STRIDE` bytes each), a quad each
pub struct GpuPoints {
    pub buffer: wgpu::Buffer,
    pub count: u32,
}

/// A tile's Gaussian splats: their data in a texture (`SPLAT_STRIDE` bytes a splat, two texels of four u32), the order
/// they are drawn in (back to front, sorted as the camera turns: an instance buffer of their indices), their centers
/// kept for the sorting
pub struct GpuSplats {
    pub group: wgpu::BindGroup,
    pub order: wgpu::Buffer,
    pub count: u32,
    /// Their centers, for the sort on the CPU (the WebGL2 fallback's, in a worker or here; empty on WebGPU, which
    /// sorts on the GPU)
    pub centers: Vec<[f32; 3]>,
    /// The box of their centers (tile frame): the depths the sort on the GPU spreads its bins between
    pub bounds: [[f32; 3]; 2],
    /// The depth of the box's farthest corner along the last frame's view: a tile's pieces drawn the farthest first
    pub depth: f32,
    /// Their sort on the GPU (WebGPU), made the first time they are sorted
    pub sort: Option<super::splats::TileSort>,
    /// The view direction (in the tile's frame) the order was sorted for, none yet
    pub sorted_for: Option<[f32; 3]>,
    /// Projected for the frame by a compute pass (WebGPU), once they are drawn
    pub projection: Option<super::splats::Projection>,
    /// Sorted in a decoding worker (the WebGL2 fallback with a worker pool), once first sorted
    pub worker: Option<super::splats::WorkerSort>,
    _texture: wgpu::Texture,
}

/// A tile's content on the GPU: its primitives, points and splats, relative to its anchor
pub struct GpuMesh {
    /// The origin of the mesh's vertices (ECEF metres): kept in f64, the matrices made relative to the camera
    pub anchor: DVec3,
    pub primitives: Vec<GpuPrimitive>,
    pub points: Vec<GpuPoints>,
    pub splats: Vec<GpuSplats>,
    /// The properties of its features, a JavaScript array of one object per feature (`GpuPrimitive::features` index
    /// it)
    pub properties: Option<JsValue>,
    /// Features of the tile: those of its properties, at least one past the highest feature of its vertices
    pub feature_count: u32,
    /// Its features' colors (`Tiles3dLayer::feature_colors`): a table of `feature_count` RGBA8 texels, made with the
    /// first ones
    pub colors: Option<wgpu::Texture>,
    /// The version of the layer's colors the table holds (`Tiles3dLayer::colors_version`), 0 for none
    pub colors_version: u32,
    /// Its group (2: its features' colors, its drape's table), and what it binds (`super::draw::TileKey`)
    pub group: Option<(super::draw::TileKey, wgpu::BindGroup)>,
    /// Its textures and their groups (3), each once however many primitives share it
    pub textures: Vec<(wgpu::Texture, wgpu::BindGroup)>,
    /// The box and range its primitives' vertices are quantized in (a 3D Tiles layer's tile), None in f32 (a model)
    pub quantization: Option<Quantization>,
    bytes: usize,
    used: u64,
}

impl GpuMesh {
    /// Its splats' projections (`splats::project`), counted in its memory
    pub fn project_splats(&mut self, device: &wgpu::Device, layout: &wgpu::BindGroupLayout) {
        for s in &mut self.splats {
            self.bytes += super::splats::project(s, device, layout);
        }
    }

    /// Its splats sorted again on the GPU where the view turned from their order (`splats::resort_on_gpu`), what
    /// their sorts hold counted in its memory
    pub fn sort_splats_on_gpu(
        &mut self,
        direction: [f32; 3],
        gpu: (&wgpu::Device, &wgpu::Queue),
        sort: &super::splats::GpuSort,
    ) {
        for s in &mut self.splats {
            if super::splats::turned(s, direction) {
                self.bytes += super::splats::resort_on_gpu(s, direction, gpu, sort);
            }
        }
    }
}

impl Resident for GpuMesh {
    fn bytes(&self) -> usize {
        self.bytes
    }

    fn used(&self) -> u64 {
        self.used
    }

    fn touch(&mut self, frame: u64) {
        self.used = frame;
    }
}

/// What the uploads need: the device and queue, the pipelines' mipmaps and the texture group's layout, the frame's
/// encoder (the mipmaps' passes, submitted after the uploads), a buffer the typed arrays are copied through, the
/// bitmaps copied (closed after the submission)
pub struct Upload<'a> {
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub mips: &'a Mips,
    pub image_layout: &'a wgpu::BindGroupLayout,
    pub splat_layout: &'a wgpu::BindGroupLayout,
    pub encoder: &'a mut wgpu::CommandEncoder,
    pub scratch: &'a mut Vec<u8>,
    pub copied: &'a mut Vec<web_sys::ImageBitmap>,
}

impl GpuMesh {
    fn new(anchor: DVec3, frame: u64) -> Self {
        Self {
            anchor,
            primitives: Vec::new(),
            points: Vec::new(),
            splats: Vec::new(),
            properties: None,
            feature_count: 0,
            colors: None,
            colors_version: 0,
            group: None,
            textures: Vec::new(),
            quantization: None,
            bytes: 0,
            used: frame,
        }
    }
}

/// A buffer of `usage` holding `bytes`
fn buffer(device: &wgpu::Device, label: &str, usage: wgpu::BufferUsages, bytes: &[u8]) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: bytes,
        usage,
    })
}

/// One past the highest feature of a primitive's vertices
fn feature_bound(features: impl IntoIterator<Item = f32>) -> u32 {
    features
        .into_iter()
        .filter(|f| f.is_finite() && *f >= 0.0)
        .fold(0.0f32, f32::max)
        .min(16_000_000.0) as u32
        + 1
}

/// Uploads a mesh decoded on this thread, with its images decoded (one per `Mesh::images`, a texture each, shared by
/// the primitives using it); `quantized`: its vertices in 12 bytes each (`Quantization`, a 3D Tiles layer's tile: its
/// morph targets, which only a model plays, left out), else in f32
pub fn upload(
    up: &mut Upload,
    mesh: &Mesh,
    images: Vec<Option<web_sys::ImageBitmap>>,
    frame: u64,
    quantized: bool,
) -> GpuMesh {
    let mut gpu = GpuMesh::new(mesh.anchor, frame);

    gpu.quantization = quantized.then(|| Quantization::of(&mesh.primitives));
    let textures: Vec<Option<usize>> = images
        .into_iter()
        .map(|image| {
            let made = bitmap_texture(up, image?);

            Some(gpu.add_texture(up, made))
        })
        .collect();

    for primitive in &mesh.primitives {
        let vertices: Vec<u8> = match &gpu.quantization {
            Some(q) => bytemuck::cast_slice(&q.quantized(primitive)).to_vec(),
            None => bytemuck::cast_slice(&tiles3d::vertices::interleaved(primitive)).to_vec(),
        };
        let features = primitive.features.as_ref();

        if let Some(features) = features {
            gpu.feature_count = gpu.feature_count.max(feature_bound(features.iter().copied()));
            gpu.bytes += features.len() * 4;
        }

        let skin = tiles3d::vertices::skin(primitive);
        let morph = primitive.morph.as_ref().filter(|_| !quantized).and_then(|m| {
            let offsets = tiles3d::vertices::morph_offsets(primitive.positions.len(), m);

            GpuMorph::new(tiles3d::vertices::interleaved(primitive), &offsets, m.set as usize)
        });

        let short = tiles3d::vertices::short_indices(&primitive.indices, primitive.positions.len() / 3);
        let (indices, index_format): (&[u8], _) = match &short {
            Some(short) => (bytemuck::cast_slice(short), wgpu::IndexFormat::Uint16),
            None => (bytemuck::cast_slice(&primitive.indices), wgpu::IndexFormat::Uint32),
        };

        gpu.bytes += vertices.len() + indices.len() + skin.as_ref().map_or(0, Vec::len);
        gpu.primitives.push(GpuPrimitive {
            vertices: buffer(up.device, "3d tiles", vertex_usage(morph.is_some()), &vertices),
            indices: buffer(up.device, "3d tiles", wgpu::BufferUsages::INDEX, indices),
            index_format,
            features: features.map(|f| {
                buffer(
                    up.device,
                    "3d tiles",
                    wgpu::BufferUsages::VERTEX,
                    bytemuck::cast_slice(f),
                )
            }),
            skin: skin.map(|skin| buffer(up.device, "3d tiles", wgpu::BufferUsages::VERTEX, &skin)),
            count: primitive.indices.len() as u32,
            texture: primitive.image.and_then(|i| textures.get(i).copied().flatten()),
            color: primitive.color,
            morph,
        });
    }
    if let Some(properties) = &mesh.properties {
        gpu.properties = Some(tiles3d::js::feature_properties(properties));
        gpu.feature_count = gpu.feature_count.max(properties.features.len() as u32);
    }
    for points in &mesh.points {
        gpu.add_points(up, &tiles3d::vertices::points(points));
    }
    for splats in &mesh.splats {
        gpu.add_splats(up, &tiles3d::vertices::splats(splats));
    }

    gpu
}

/// Uploads a tile decoded by a worker, from its typed arrays. On a failure the caller closes the tile's images
pub fn upload_decoded(up: &mut Upload, tile: &JsValue, frame: u64) -> Result<GpuMesh, JsValue> {
    let anchor: js_sys::Float64Array = js_get(tile, "anchor").dyn_into()?;

    if anchor.length() < 3 {
        return Err("decoded tile: an anchor of 3 numbers expected".into());
    }

    let mut gpu = GpuMesh::new(
        DVec3::new(anchor.get_index(0), anchor.get_index(1), anchor.get_index(2)),
        frame,
    );
    let properties = js_get(tile, "properties");

    gpu.quantization = js_get(tile, "quantization")
        .dyn_into::<js_sys::Float32Array>()
        .ok()
        .and_then(|q| Quantization::from_slice(&q.to_vec()));

    if let Ok(list) = properties.clone().dyn_into::<js_sys::Array>() {
        gpu.feature_count = list.length();
        gpu.properties = Some(properties);
    }

    // The bitmaps and transcoded textures met so far and their textures: the same object, the same texture
    let mut shared: Vec<(JsValue, Option<usize>)> = Vec::new();

    for decoded in get_array(tile, "primitives").iter() {
        let mut primitive = gpu.decoded_buffers(up, &decoded)?;
        let (bitmap, compressed) = (js_get(&decoded, "bitmap"), js_get(&decoded, "texture"));
        let source = if bitmap.is_object() { bitmap } else { compressed };

        if source.is_object() {
            primitive.texture = if let Some((_, texture)) = shared.iter().find(|(s, _)| js_sys::Object::is(s, &source))
            {
                *texture
            } else {
                let made = match source.clone().dyn_into::<web_sys::ImageBitmap>() {
                    Ok(bitmap) => Some(bitmap_texture(up, bitmap)),
                    Err(_) => compressed_texture(up, &source)?,
                };
                let texture = made.map(|made| gpu.add_texture(up, made));

                shared.push((source, texture));

                texture
            };
        }
        gpu.primitives.push(primitive);
    }
    for_each_array(up, tile, "points", |up, vertices| gpu.add_points(up, vertices))
        .map_err(|_| JsValue::from_str("decoded tile: points of no Uint8Array"))?;
    for_each_array(up, tile, "splats", |up, vertices| gpu.add_splats(up, vertices))
        .map_err(|_| JsValue::from_str("decoded tile: splats of no Uint8Array"))?;

    Ok(gpu)
}

/// Each typed array of a decoded tile's `key` given to `add`, copied through the scratch buffer; an error at the first
/// that is not a `Uint8Array`
fn for_each_array(
    up: &mut Upload,
    tile: &JsValue,
    key: &str,
    mut add: impl FnMut(&Upload, &[u8]),
) -> Result<(), JsValue> {
    for array in get_array(tile, key).iter() {
        let array = array.dyn_into::<js_sys::Uint8Array>()?;
        let mut scratch = std::mem::take(up.scratch);

        copy_into(&mut scratch, &array);
        add(up, &scratch);
        *up.scratch = scratch;
    }

    Ok(())
}

/// Copies a typed array's bytes into `scratch`
fn copy_into(scratch: &mut Vec<u8>, array: &js_sys::Uint8Array) {
    scratch.resize(array.length() as usize, 0);
    array.copy_to(scratch);
}

/// The bytes of a typed array (its buffer, offset and length) as a byte view
fn bytes_of((buffer, offset, length): (js_sys::ArrayBuffer, u32, u32)) -> js_sys::Uint8Array {
    js_sys::Uint8Array::new_with_byte_offset_and_length(&buffer, offset, length)
}

impl GpuMesh {
    /// A texture of the mesh and its group, counted in its memory: its index
    fn add_texture(&mut self, up: &Upload, (texture, bytes): (wgpu::Texture, usize)) -> usize {
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let group = up.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("3d tiles image"),
            layout: up.image_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            }],
        });

        self.bytes += bytes;
        self.textures.push((texture, group));

        self.textures.len() - 1
    }

    /// Points of the mesh, their vertices (`STRIDE` bytes each)
    fn add_points(&mut self, up: &Upload, vertices: &[u8]) {
        let count = (vertices.len() / pointcloud::points::STRIDE) as u32;

        if count == 0 {
            return;
        }
        self.bytes += vertices.len();
        self.points.push(GpuPoints {
            buffer: buffer(up.device, "3d tiles points", wgpu::BufferUsages::VERTEX, vertices),
            count,
        });
    }

    /// Splats of the mesh, their vertices (`SPLAT_STRIDE` bytes each): a texture of `splat_row` texels a row, two a
    /// splat, and their order, first as they come
    fn add_splats(&mut self, up: &Upload, vertices: &[u8]) {
        let count = vertices.len() / SPLAT_STRIDE;

        if count == 0 {
            return;
        }

        let row = splat_row(count);
        let rows = (count * 2).div_ceil(row as usize) as u32;
        let size = wgpu::Extent3d {
            width: row,
            height: rows,
            depth_or_array_layers: 1,
        };
        let texture = up.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("3d tiles splats"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let mut texels = vertices[..count * SPLAT_STRIDE].to_vec();

        texels.resize(row as usize * rows as usize * SPLAT_TEXEL as usize, 0);
        up.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &texels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row * SPLAT_TEXEL),
                rows_per_image: Some(rows),
            },
            size,
        );

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let group = up.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("3d tiles splats"),
            layout: up.splat_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            }],
        });
        let order: Vec<u32> = (0..count as u32).collect();
        let center = |v: &[u8; SPLAT_STRIDE]| -> [f32; 3] {
            std::array::from_fn(|i| f32::from_le_bytes([v[i * 4], v[i * 4 + 1], v[i * 4 + 2], v[i * 4 + 3]]))
        };
        let chunks = vertices.as_chunks::<SPLAT_STRIDE>().0;
        let bounds = chunks
            .iter()
            .map(center)
            .fold([[f32::INFINITY; 3], [f32::NEG_INFINITY; 3]], |[lo, hi], c| {
                [
                    std::array::from_fn(|i| lo[i].min(c[i])),
                    std::array::from_fn(|i| hi[i].max(c[i])),
                ]
            });
        let centers = if super::splats::PROJECTED {
            Vec::new()
        } else {
            chunks.iter().map(center).collect()
        };

        self.bytes += texels.len() + count * 4;
        self.splats.push(GpuSplats {
            group,
            order: buffer(
                up.device,
                "3d tiles splats order",
                wgpu::BufferUsages::COPY_DST
                    | if super::splats::PROJECTED {
                        wgpu::BufferUsages::STORAGE
                    } else {
                        wgpu::BufferUsages::VERTEX
                    },
                bytemuck::cast_slice(&order),
            ),
            count: count as u32,
            centers,
            worker: None,
            sorted_for: None,
            bounds,
            depth: 0.0,
            sort: None,
            projection: None,
            _texture: texture,
        });
    }

    /// The buffers of a primitive a worker decoded (vertices, indices, the feature of each vertex if any), counted in
    /// the mesh's memory and features; no texture yet
    fn decoded_buffers(&mut self, up: &mut Upload, p: &JsValue) -> Result<GpuPrimitive, JsValue> {
        let floats = |a: js_sys::Float32Array| (a.buffer(), a.byte_offset(), a.byte_length());
        // f32 (a model's), or quantized in three words (a 3D Tiles layer's: `GpuMesh::quantization`)
        let vertices = match js_get(p, "vertices").dyn_into::<js_sys::Uint32Array>() {
            Ok(words) => bytes_of((words.buffer(), words.byte_offset(), words.byte_length())),
            Err(other) => bytes_of(floats(other.dyn_into()?)),
        };
        // 16 bits where the vertices fit (`tiles3d::vertices::short_indices`)
        let (indices, index_format, index_size) = match js_get(p, "indices").dyn_into::<js_sys::Uint16Array>() {
            Ok(a) => (
                bytes_of((a.buffer(), a.byte_offset(), a.byte_length())),
                wgpu::IndexFormat::Uint16,
                2,
            ),
            Err(other) => {
                let a: js_sys::Uint32Array = other.dyn_into()?;

                (
                    bytes_of((a.buffer(), a.byte_offset(), a.byte_length())),
                    wgpu::IndexFormat::Uint32,
                    4,
                )
            }
        };
        let features = js_get(p, "features").dyn_into::<js_sys::Float32Array>().ok();
        let mut made = |usage, array: &js_sys::Uint8Array| {
            copy_into(up.scratch, array);

            buffer(up.device, "3d tiles", usage, up.scratch)
        };
        // Morph targets: the vertices at rest kept to blend them again as the weights change (a model's: a quantized
        // tile's are drawn at rest)
        let morph = match (
            js_get(p, "morph").dyn_into::<js_sys::Float32Array>(),
            js_get(p, "morphSet").as_f64(),
        ) {
            (Ok(offsets), Some(set)) if self.quantization.is_none() => {
                let rest = js_sys::Float32Array::new_with_byte_offset_and_length(
                    &vertices.buffer(),
                    vertices.byte_offset(),
                    vertices.byte_length() / 4,
                )
                .to_vec();

                self.bytes += offsets.byte_length() as usize + rest.len() * 4;
                GpuMorph::new(rest, &offsets.to_vec(), set as usize)
            }
            _ => None,
        };
        let vertex_buffer = made(vertex_usage(morph.is_some()), &vertices);
        let index_buffer = made(wgpu::BufferUsages::INDEX, &indices);
        let feature_buffer = match &features {
            Some(features) => {
                self.feature_count = self.feature_count.max(feature_bound(features.to_vec()));
                self.bytes += features.byte_length() as usize;

                Some(made(wgpu::BufferUsages::VERTEX, &bytes_of(floats(features.clone()))))
            }
            None => None,
        };
        let skin = js_get(p, "skin").dyn_into::<js_sys::Uint8Array>().ok().map(|skin| {
            self.bytes += skin.byte_length() as usize;

            made(wgpu::BufferUsages::VERTEX, &skin)
        });

        self.bytes += (vertices.byte_length() + indices.byte_length()) as usize;

        Ok(GpuPrimitive {
            vertices: vertex_buffer,
            indices: index_buffer,
            index_format,
            features: feature_buffer,
            skin,
            count: indices.byte_length() / index_size,
            texture: None,
            color: color_of(p),
            morph,
        })
    }
}

/// The usage of a primitive's vertex buffer: written again as its morph targets' weights change, when it has some
fn vertex_usage(morphed: bool) -> wgpu::BufferUsages {
    if morphed {
        wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST
    } else {
        wgpu::BufferUsages::VERTEX
    }
}

/// The base color of a primitive a worker decoded: white when it has none
fn color_of(p: &JsValue) -> [f32; 4] {
    let mut color = [1.0; 4];

    if let Ok(given) = js_get(p, "color").dyn_into::<js_sys::Float32Array>()
        && given.length() == 4
    {
        given.copy_to(&mut color);
    }

    color
}

/// A mipmapped texture of a decoded image (no shimmering when the mesh is seen from afar), and its GPU size; the
/// bitmap closed after the submission
fn bitmap_texture(up: &mut Upload, bitmap: web_sys::ImageBitmap) -> (wgpu::Texture, usize) {
    let size = wgpu::Extent3d {
        width: bitmap.width().max(1),
        height: bitmap.height().max(1),
        depth_or_array_layers: 1,
    };
    let texture = up.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("3d tiles image"),
        size,
        mip_level_count: size.max_mips(wgpu::TextureDimension::D2),
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: Mips::FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });

    up.queue.copy_external_image_to_texture(
        &wgpu::CopyExternalImageSourceInfo {
            source: wgpu::ExternalImageSource::ImageBitmap(bitmap.clone()),
            origin: wgpu::Origin2d::ZERO,
            flip_y: false,
        },
        wgpu::CopyExternalImageDestInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
            color_space: wgpu::PredefinedColorSpace::Srgb,
            premultiplied_alpha: false,
        },
        size,
    );
    up.mips.generate(up.device, up.encoder, &texture);
    up.copied.push(bitmap);

    // RGBA8, its mipmaps a third more
    let bytes = (size.width * size.height) as usize * 4 * 4 / 3;

    (texture, bytes)
}

/// The format of a WebGL internal format the workers transcode to (`decoders.ts`: RGBA8, BC1, BC3, BC7, ETC1 as
/// ETC2, ETC2, ASTC 4×4)
fn format_of(gl: u32) -> Option<wgpu::TextureFormat> {
    use wgpu::TextureFormat as F;

    Some(match gl {
        0x8058 => F::Rgba8Unorm,
        0x83f0 | 0x83f1 => F::Bc1RgbaUnorm,
        0x83f2 => F::Bc2RgbaUnorm,
        0x83f3 => F::Bc3RgbaUnorm,
        0x8e8c => F::Bc7RgbaUnorm,
        0x9274 | 0x8d64 => F::Etc2Rgb8Unorm,
        0x9278 => F::Etc2Rgba8Unorm,
        0x93b0 => F::Astc {
            block: wgpu::AstcBlock::B4x4,
            channel: wgpu::AstcChannel::Unorm,
        },
        _ => return None,
    })
}

/// Bytes of a mip level of `width` × `height` in `format`, None for a side that is not positive
fn level_bytes(format: wgpu::TextureFormat, width: u32, height: u32) -> Option<usize> {
    let (bw, bh) = format.block_dimensions();
    let block = format.block_copy_size(None)?;

    (width > 0 && height > 0).then(|| (width.div_ceil(bw) * height.div_ceil(bh) * block) as usize)
}

/// Whether mip levels (width, height, bytes) make a texture in `format`: its first level a whole number of blocks
/// (WebGPU's rule), each level half the one before (at least 1), with exactly the bytes its size needs. A wrong one
/// would be a GPU error
fn levels_fit(format: wgpu::TextureFormat, levels: &[(u32, u32, usize)]) -> bool {
    let Some(&(w0, h0, _)) = levels.first() else {
        return false;
    };
    let (bw, bh) = format.block_dimensions();

    levels.len() <= 32
        && w0 % bw == 0
        && h0 % bh == 0
        && levels.iter().enumerate().all(|(k, &(w, h, length))| {
            w == (w0 >> k).max(1) && h == (h0 >> k).max(1) && level_bytes(format, w, h) == Some(length)
        })
}

/// A texture a worker transcoded (KTX2): its mip levels uploaded as they are, compressed or RGBA8, and its size; None
/// (drawn untextured) if the GPU does not take its format or they do not make a texture (`levels_fit`)
fn compressed_texture(up: &Upload, texture: &JsValue) -> Result<Option<(wgpu::Texture, usize)>, JsValue> {
    let gl = js_get(texture, "format")
        .as_f64()
        .ok_or("compressed texture without format")? as u32;
    let Some(format) = format_of(gl).filter(|f| up.device.features().contains(f.required_features())) else {
        return Ok(None);
    };
    let mut levels = Vec::new();
    let mut sizes = Vec::new();

    for info in get_array(texture, "levels").iter() {
        let width = js_get(&info, "width").as_f64().unwrap_or(0.0) as u32;
        let height = js_get(&info, "height").as_f64().unwrap_or(0.0) as u32;
        let data: js_sys::Uint8Array = js_get(&info, "data").dyn_into()?;

        sizes.push((width, height, data.byte_length() as usize));
        levels.push(data.to_vec());
    }
    if !levels_fit(format, &sizes) {
        return Ok(None);
    }

    let size = wgpu::Extent3d {
        width: sizes[0].0,
        height: sizes[0].1,
        depth_or_array_layers: 1,
    };
    let made = up.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("3d tiles compressed"),
        size,
        mip_level_count: levels.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let (bw, bh) = format.block_dimensions();
    let block = format.block_copy_size(None).unwrap_or(4);

    for (level, data) in levels.iter().enumerate() {
        let extent = size
            .mip_level_size(level as u32, wgpu::TextureDimension::D2)
            .physical_size(format);

        up.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &made,
                mip_level: level as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(extent.width / bw * block),
                rows_per_image: Some(extent.height / bh),
            },
            extent,
        );
    }

    Ok(Some((made, sizes.iter().map(|&(_, _, length)| length).sum())))
}
