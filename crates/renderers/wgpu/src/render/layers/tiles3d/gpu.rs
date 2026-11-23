//! The tiles of a 3D Tiles layer in the GPU's memory: uploads of the tiles decoded here or by a worker (their typed
//! arrays copied once into the wasm heap, then into the scene's mesh, `isard_scene::city::tiles3d::Tile`), their images
//! (copied from the bitmaps, mipmapped on the GPU), the textures a worker transcoded (KTX2: compressed where the GPU
//! takes the format), their Gaussian splats (the layer's own). What fails is dropped with the mesh, which frees it. The
//! bitmaps are closed once the uploads are submitted (a copy from one runs then)

#[cfg(target_arch = "wasm32")]
use super::Images;
#[cfg(target_arch = "wasm32")]
use crate::render::draw::memory::Memory;
#[cfg(target_arch = "wasm32")]
use crate::render::shared::mips::Mips;
#[cfg(target_arch = "wasm32")]
use isard_scene::city::meshes::Mesh as SceneMesh;
#[cfg(target_arch = "wasm32")]
use tiles3d::decode::Mesh;
#[cfg(target_arch = "wasm32")]
use tiles3d::vertices::SPLAT_STRIDE;
#[cfg(target_arch = "wasm32")]
use wgpu::util::DeviceExt;

#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
pub use web::{bitmap_texture, bytes_of, compressed_texture, copy_into, upload_decoded};

/// Bytes of a texel of a splats' texture (`Rgba32Uint`)
#[cfg(target_arch = "wasm32")]
const SPLAT_TEXEL: u32 = 16;

/// A tile's Gaussian splats on the WebGL2 fallback (WebGPU and natively, the scene's `SplatPiece`): their data in a
/// texture (`SPLAT_STRIDE` bytes a splat, two texels of four u32), the order they are drawn in (back to front, sorted
/// as the camera turns: an instance buffer of their indices), their centers kept for the sorting
pub struct GpuSplats {
    #[cfg_attr(not(feature = "webgl"), expect(dead_code, reason = "the WebGL2 fallback's"))]
    pub group: wgpu::BindGroup,
    pub order: wgpu::Buffer,
    pub count: u32,
    /// Their centers, for the sort on the CPU (in a worker or here)
    pub centers: Vec<[f32; 3]>,
    /// The box of their centers (tile frame): a tile's pieces ordered by it
    pub bounds: [[f32; 3]; 2],
    /// The view direction (in the tile's frame) the order was sorted for, none yet
    pub sorted_for: Option<[f32; 3]>,
    /// Sorted in a decoding worker (the WebGL2 fallback with a worker pool), once first sorted
    #[cfg(target_arch = "wasm32")]
    pub worker: Option<super::splats::WorkerSort>,
    /// Their texture's and order's bytes
    bytes: usize,
    _texture: wgpu::Texture,
}

/// The WebGL2 fallback's splats of a tile, sorted on the CPU (WebGPU and natively, none: the scene's)
#[derive(Default)]
pub struct Splats(pub Vec<GpuSplats>);

impl isard_engine::tiles3d::TileExtra for Splats {
    fn splats(&self) -> usize {
        self.0.iter().map(|s| s.count as usize).sum()
    }

    fn bytes(&self) -> usize {
        self.0.iter().map(|s| s.bytes).sum()
    }
}

/// A tile's content in the GPU's memory: the engine's (`isard_engine::tiles3d::TileContent`), the fallback's splats its
/// extra
pub type GpuMesh = isard_engine::tiles3d::TileContent<Splats>;

#[cfg(target_arch = "wasm32")]
/// What the uploads need: the GPU's memory, the device and queue, the splats' layout; in a browser the pipelines'
/// mipmaps, the frame's encoder (the mipmaps' passes, submitted after the uploads), a buffer the typed arrays are copied
/// through, the bitmaps copied (closed after the submission)
pub struct Upload<'a> {
    pub memory: &'a Memory,
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub splat_layout: &'a wgpu::BindGroupLayout,
    #[cfg(target_arch = "wasm32")]
    pub mips: &'a Mips,
    #[cfg(target_arch = "wasm32")]
    pub encoder: &'a mut wgpu::CommandEncoder,
    #[cfg(target_arch = "wasm32")]
    pub scratch: &'a mut Vec<u8>,
    #[cfg(target_arch = "wasm32")]
    pub copied: &'a mut Vec<web_sys::ImageBitmap>,
}

/// A buffer of `usage` holding `bytes`
#[cfg(target_arch = "wasm32")]
fn buffer(device: &wgpu::Device, label: &str, usage: wgpu::BufferUsages, bytes: &[u8]) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: bytes,
        usage,
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub use isard_engine::tiles3d::{TileImage, tile_image};

#[cfg(target_arch = "wasm32")]
use web::texture;

/// A texture's view, as the GPU's memory keeps it
#[cfg(target_arch = "wasm32")]
fn view(texture: &wgpu::Texture) -> wgpu::TextureView {
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

/// Uploads a mesh decoded on this thread, with its images decoded (one per `Mesh::images`, a texture each, shared by
/// the primitives using it), its vertices quantized in 12 bytes each (`Quantization`); drawn at rest. Natively the
/// engine's (`isard_engine::tiles3d::upload_mesh`); in a browser its bitmaps copied here
#[cfg(target_arch = "wasm32")]
pub fn upload(up: &mut Upload, mesh: &Mesh, images: Images, frame: u64) -> GpuMesh {
    let images = images.into_iter().map(|image| texture(up, image?)).collect();
    let made = SceneMesh::of_tile(up.memory, mesh, images);
    let mut gpu = GpuMesh::new(made, frame);

    gpu.properties = mesh.properties.as_ref().map(tiles3d::js::feature_properties);
    for splats in &mesh.splats {
        add_splats(&mut gpu, up, &tiles3d::vertices::splats(splats));
    }

    gpu
}

/// Splats of a tile's mesh, their vertices (`SPLAT_STRIDE` bytes each): the scene's (WebGPU, natively), or the
/// fallback's, a texture of `splat_row` texels a row, two a splat, and their order, first as they come
#[cfg(target_arch = "wasm32")]
pub(super) fn add_splats(gpu: &mut GpuMesh, up: &Upload, vertices: &[u8]) {
    let count = vertices.len() / SPLAT_STRIDE;

    if count == 0 {
        return;
    }
    // WebGPU, the scene's: sorted and projected by compute
    if super::splats::PROJECTED {
        gpu.add_scene_splats(up.memory, vertices);

        return;
    }

    let row = isard_scene::city::splats::splat_row(count);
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
            binding: 1,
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
    let centers = chunks.iter().map(center).collect();

    gpu.extra.0.push(GpuSplats {
        group,
        order: buffer(
            up.device,
            "3d tiles splats order",
            wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::VERTEX,
            bytemuck::cast_slice(&order),
        ),
        count: count as u32,
        centers,
        #[cfg(target_arch = "wasm32")]
        worker: None,
        sorted_for: None,
        bounds,
        bytes: texels.len() + count * 4,
        _texture: texture,
    });
}
