//! The tiles of a 3D Tiles layer in the GPU's memory: uploads of the tiles decoded here or by a worker (their typed
//! arrays copied once into the wasm heap, then into the scene's mesh, `isard_scene::city::tiles3d::Tile`), their images
//! (copied from the bitmaps, mipmapped on the GPU), the textures a worker transcoded (KTX2: compressed where the GPU
//! takes the format), their Gaussian splats (the layer's own). What fails is dropped with the mesh, which frees it. The
//! bitmaps are closed once the uploads are submitted (a copy from one runs then)

use super::fetch::{get_array, js_get};
use crate::render::draw::memory::Memory;
use crate::render::shared::loading::Resident;
use crate::render::shared::mips::Mips;
use glam::DVec3;
use isard_scene::city::meshes::{Mesh as SceneMesh, PrimitiveBytes};
use isard_scene::city::tiles3d::Tile;
use tiles3d::decode::Mesh;
use tiles3d::vertices::{Quantization, SPLAT_STRIDE};
use wasm_bindgen::{JsCast, JsValue};
use wgpu::util::DeviceExt;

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

/// A tile's points (`.pnts`, glTF points): their vertices (`lidar::points::STRIDE` bytes each), a quad each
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

/// A tile's content in the GPU's memory: its meshes and points as the scene draws them, its splats
pub struct GpuMesh {
    /// Its primitives, textures and points about its anchor (ECEF metres, kept in f64: the matrices made relative to
    /// the camera), its features' colors
    pub tile: Tile,
    pub splats: Vec<GpuSplats>,
    /// The properties of its features, a JavaScript array of one object per feature (its vertices' features index it)
    pub properties: Option<JsValue>,
    /// The version of the layer's colors last asked of the page for its features (`Tiles3dLayer::feature_colors`),
    /// whether or not it answered: 0 for none
    pub colors_asked: u32,
    /// Its splats' bytes on the GPU (its mesh's counted by the mesh)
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
        self.bytes + self.tile.mesh.bytes
    }

    fn used(&self) -> u64 {
        self.used
    }

    fn touch(&mut self, frame: u64) {
        self.used = frame;
    }
}

/// What the uploads need: the GPU's memory, the device and queue, the pipelines' mipmaps and the splats' layout, the
/// frame's encoder (the mipmaps' passes, submitted after the uploads), a buffer the typed arrays are copied through,
/// the bitmaps copied (closed after the submission)
pub struct Upload<'a> {
    pub memory: &'a Memory,
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub mips: &'a Mips,
    pub splat_layout: &'a wgpu::BindGroupLayout,
    pub encoder: &'a mut wgpu::CommandEncoder,
    pub scratch: &'a mut Vec<u8>,
    pub copied: &'a mut Vec<web_sys::ImageBitmap>,
}

impl GpuMesh {
    fn new(mesh: SceneMesh, frame: u64) -> Self {
        Self {
            tile: Tile::new(mesh),
            splats: Vec::new(),
            properties: None,
            colors_asked: 0,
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

/// A texture's view, as the GPU's memory keeps it
fn view(texture: &wgpu::Texture) -> wgpu::TextureView {
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

/// Uploads a mesh decoded on this thread, with its images decoded (one per `Mesh::images`, a texture each, shared by
/// the primitives using it), its vertices quantized in 12 bytes each (`Quantization`); drawn at rest
pub fn upload(up: &mut Upload, mesh: &Mesh, images: Vec<Option<web_sys::ImageBitmap>>, frame: u64) -> GpuMesh {
    let mut made = SceneMesh::new(mesh.anchor);
    let quantization = Quantization::of(&mesh.primitives);
    let textures: Vec<Option<usize>> = images
        .into_iter()
        .map(|image| {
            let (texture, bytes) = bitmap_texture(up, image?);

            Some(made.add_texture(up.memory.keep_view(view(&texture)), bytes))
        })
        .collect();

    for primitive in &mesh.primitives {
        let vertices = quantization.quantized(primitive);
        let short = tiles3d::vertices::short_indices(&primitive.indices, primitive.positions.len() / 3);
        let indices: &[u8] = match &short {
            Some(short) => bytemuck::cast_slice(short),
            None => bytemuck::cast_slice(&primitive.indices),
        };

        made.add(
            up.memory,
            PrimitiveBytes {
                vertices: bytemuck::cast_slice(&vertices),
                indices,
                short: short.is_some(),
                features: primitive.features.as_deref().map(bytemuck::cast_slice),
                skin: None,
                texture: primitive.image.and_then(|i| textures.get(i).copied().flatten()),
                color: [1.0; 4],
                morph: None,
            },
        );
    }
    if let Some(properties) = &mesh.properties {
        made.feature_count = made.feature_count.max(properties.features.len() as u32);
    }
    for points in &mesh.points {
        made.add_points(up.memory, &tiles3d::vertices::points(points));
    }
    made.quantization = Some(quantization);

    let mut gpu = GpuMesh::new(made, frame);

    gpu.properties = mesh.properties.as_ref().map(tiles3d::js::feature_properties);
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

    let mut made = SceneMesh::new(DVec3::new(
        anchor.get_index(0),
        anchor.get_index(1),
        anchor.get_index(2),
    ));
    let properties = js_get(tile, "properties");

    made.quantization = js_get(tile, "quantization")
        .dyn_into::<js_sys::Float32Array>()
        .ok()
        .and_then(|q| Quantization::from_slice(&q.to_vec()));

    let listed = properties.clone().dyn_into::<js_sys::Array>().ok();

    if let Some(list) = &listed {
        made.feature_count = list.length();
    }

    // The bitmaps and transcoded textures met so far and their textures: the same object, the same texture
    let mut shared: Vec<(JsValue, Option<usize>)> = Vec::new();

    for decoded in get_array(tile, "primitives").iter() {
        let (bitmap, compressed) = (js_get(&decoded, "bitmap"), js_get(&decoded, "texture"));
        let source = if bitmap.is_object() { bitmap } else { compressed };
        let texture = if !source.is_object() {
            None
        } else if let Some((_, texture)) = shared.iter().find(|(s, _)| js_sys::Object::is(s, &source)) {
            *texture
        } else {
            let texture = match source.clone().dyn_into::<web_sys::ImageBitmap>() {
                Ok(bitmap) => Some(bitmap_texture(up, bitmap)),
                Err(_) => compressed_texture(up, &source)?,
            }
            .map(|(texture, bytes)| made.add_texture(up.memory.keep_view(view(&texture)), bytes));

            shared.push((source, texture));

            texture
        };

        add_decoded(up, &mut made, &decoded, texture)?;
    }

    for_each_array(up, tile, "points", |up, vertices| made.add_points(up.memory, vertices))
        .map_err(|_| JsValue::from_str("decoded tile: points of no Uint8Array"))?;

    let mut gpu = GpuMesh::new(made, frame);

    gpu.properties = listed.map(|_| properties);

    for_each_array(up, tile, "splats", |up, vertices| gpu.add_splats(up, vertices))
        .map_err(|_| JsValue::from_str("decoded tile: splats of no Uint8Array"))?;

    Ok(gpu)
}

/// A primitive a worker decoded added to `mesh`: its vertices (quantized in three words, or f32), its indices (16 or
/// 32 bits), the feature of each vertex if any, each array copied once into the wasm heap
fn add_decoded(up: &mut Upload, mesh: &mut SceneMesh, p: &JsValue, texture: Option<usize>) -> Result<(), JsValue> {
    let copied = |array: js_sys::Uint8Array| {
        let mut bytes = Vec::new();

        copy_into(&mut bytes, &array);

        bytes
    };
    let floats = |a: js_sys::Float32Array| bytes_of((a.buffer(), a.byte_offset(), a.byte_length()));
    let vertices = match js_get(p, "vertices").dyn_into::<js_sys::Uint32Array>() {
        Ok(words) => bytes_of((words.buffer(), words.byte_offset(), words.byte_length())),
        Err(other) => floats(other.dyn_into()?),
    };
    let (indices, short) = match js_get(p, "indices").dyn_into::<js_sys::Uint16Array>() {
        Ok(a) => (copied(bytes_of((a.buffer(), a.byte_offset(), a.byte_length()))), true),
        Err(other) => {
            let a: js_sys::Uint32Array = other.dyn_into()?;

            (copied(bytes_of((a.buffer(), a.byte_offset(), a.byte_length()))), false)
        }
    };
    let features = js_get(p, "features")
        .dyn_into::<js_sys::Float32Array>()
        .ok()
        .map(|f| copied(floats(f)));

    copy_into(up.scratch, &vertices);
    mesh.add(
        up.memory,
        PrimitiveBytes {
            vertices: up.scratch,
            indices: &indices,
            short,
            features: features.as_deref(),
            skin: None,
            texture,
            color: [1.0; 4],
            morph: None,
        },
    );

    Ok(())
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
pub fn copy_into(scratch: &mut Vec<u8>, array: &js_sys::Uint8Array) {
    scratch.resize(array.length() as usize, 0);
    array.copy_to(scratch);
}

/// The bytes of a typed array (its buffer, offset and length) as a byte view
pub fn bytes_of((buffer, offset, length): (js_sys::ArrayBuffer, u32, u32)) -> js_sys::Uint8Array {
    js_sys::Uint8Array::new_with_byte_offset_and_length(&buffer, offset, length)
}

impl GpuMesh {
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
}

/// A mipmapped texture of a decoded image (no shimmering when the mesh is seen from afar), and its GPU size; the
/// bitmap closed after the submission
pub fn bitmap_texture(up: &mut Upload, bitmap: web_sys::ImageBitmap) -> (wgpu::Texture, usize) {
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
pub fn compressed_texture(up: &Upload, texture: &JsValue) -> Result<Option<(wgpu::Texture, usize)>, JsValue> {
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
