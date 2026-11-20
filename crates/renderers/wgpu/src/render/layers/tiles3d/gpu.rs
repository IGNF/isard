//! The tiles of a 3D Tiles layer in the GPU's memory: uploads of the tiles decoded here or by a worker (their typed
//! arrays copied once into the wasm heap, then into the scene's mesh, `isard_scene::city::tiles3d::Tile`), their images
//! (copied from the bitmaps, mipmapped on the GPU), the textures a worker transcoded (KTX2: compressed where the GPU
//! takes the format), their Gaussian splats (the layer's own). What fails is dropped with the mesh, which frees it. The
//! bitmaps are closed once the uploads are submitted (a copy from one runs then)

use super::Images;
use crate::render::draw::memory::Memory;
use crate::render::shared::loading::Resident;
#[cfg(target_arch = "wasm32")]
use crate::render::shared::mips::Mips;
use isard_scene::city::meshes::Mesh as SceneMesh;
use isard_scene::city::tiles3d::Tile;
use tiles3d::decode::Mesh;
use tiles3d::vertices::SPLAT_STRIDE;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsValue;
use wgpu::util::DeviceExt;

#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
pub use web::{bitmap_texture, bytes_of, compressed_texture, copy_into, upload_decoded};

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
    #[cfg(target_arch = "wasm32")]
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
    #[cfg(target_arch = "wasm32")]
    pub properties: Option<JsValue>,
    /// The properties of its features natively (its vertices' features index their rows)
    #[cfg(not(target_arch = "wasm32"))]
    pub properties: Option<std::rc::Rc<tiles3d::decode::Properties>>,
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

/// What the uploads need: the GPU's memory, the device and queue, the splats' layout; in a browser the pipelines'
/// mipmaps, the frame's encoder (the mipmaps' passes, submitted after the uploads), a buffer the typed arrays are copied
/// through, the bitmaps copied (closed after the submission)
pub struct Upload<'a> {
    pub memory: &'a Memory,
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub splat_layout: &'a wgpu::BindGroupLayout,
    /// Its opaque images compressed for the GPU, as the workers do (`setTiles3dCompressTextures`; natively)
    #[cfg(not(target_arch = "wasm32"))]
    pub compress: bool,
    #[cfg(target_arch = "wasm32")]
    pub mips: &'a Mips,
    #[cfg(target_arch = "wasm32")]
    pub encoder: &'a mut wgpu::CommandEncoder,
    #[cfg(target_arch = "wasm32")]
    pub scratch: &'a mut Vec<u8>,
    #[cfg(target_arch = "wasm32")]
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

/// A tile's image natively: decoded by the application's decoder, or a KTX2 image's bytes (transcoded as it is
/// uploaded, `texture`)
#[cfg(not(target_arch = "wasm32"))]
pub enum TileImage {
    /// Decoded, straight alpha
    Decoded(crate::host::Image),
    /// A KTX2 (Basis Universal) image
    Ktx2(Vec<u8>),
}

#[cfg(not(target_arch = "wasm32"))]
impl TileImage {
    /// An image of a tile (`bytes` of media type `mime`): a KTX2 one kept, another decoded by the application's
    /// decoder; None where it cannot be
    pub async fn of(bytes: &[u8], mime: &str) -> Option<Self> {
        if mime == "image/ktx2" {
            return Some(Self::Ktx2(bytes.to_vec()));
        }

        crate::host::native::decode_file_image(bytes.to_vec())
            .await
            .map(Self::Decoded)
    }
}

/// A tile's image made an image of the GPU's memory natively, as the page's decoding workers make it: a KTX2 image
/// transcoded to the best format the GPU reads (`tiles3d::texture::ktx2`), an opaque one compressed in BC1 or ETC1 when
/// `up.compress` (`tiles3d::texture::compress`), else RGBA8 mipmapped; and its bytes there
#[cfg(not(target_arch = "wasm32"))]
#[expect(
    clippy::needless_pass_by_value,
    reason = "taken as in a browser, where the bitmap is closed once copied"
)]
fn texture(up: &Upload, image: std::rc::Rc<TileImage>) -> Option<(isard_core::draw::gpu::Image, usize)> {
    tile_image(up.memory, &image, up.compress)
}

/// An image of a tile or a model made an image of the GPU's memory natively (`texture`); `compress`: an opaque one
/// compressed in BC1 or ETC1 (a 3D Tiles layer's, `setTiles3dCompressTextures`)
#[cfg(not(target_arch = "wasm32"))]
pub fn tile_image(memory: &Memory, image: &TileImage, compress: bool) -> Option<(isard_core::draw::gpu::Image, usize)> {
    let made = match image {
        TileImage::Ktx2(bytes) => isard_scene::city::images::ktx2(memory, bytes),
        TileImage::Decoded(image) => {
            isard_scene::city::images::decoded(memory, image.pixels(), image.dimensions(), compress)
        }
    };

    made.inspect_err(|e| crate::host::warn(&format!("3D Tiles: {e}"))).ok()
}

#[cfg(target_arch = "wasm32")]
use web::texture;

/// A texture's view, as the GPU's memory keeps it
#[cfg(target_arch = "wasm32")]
fn view(texture: &wgpu::Texture) -> wgpu::TextureView {
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

/// Uploads a mesh decoded on this thread, with its images decoded (one per `Mesh::images`, a texture each, shared by
/// the primitives using it), its vertices quantized in 12 bytes each (`Quantization`); drawn at rest
pub fn upload(up: &mut Upload, mesh: &Mesh, images: Images, frame: u64) -> GpuMesh {
    let images = images.into_iter().map(|image| texture(up, image?)).collect();
    let made = SceneMesh::of_tile(up.memory, mesh, images);
    let mut gpu = GpuMesh::new(made, frame);

    #[cfg(target_arch = "wasm32")]
    {
        gpu.properties = mesh.properties.as_ref().map(tiles3d::js::feature_properties);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        gpu.properties = mesh.properties.clone().map(std::rc::Rc::new);
    }
    for splats in &mesh.splats {
        gpu.add_splats(up, &tiles3d::vertices::splats(splats));
    }

    gpu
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
            #[cfg(target_arch = "wasm32")]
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
