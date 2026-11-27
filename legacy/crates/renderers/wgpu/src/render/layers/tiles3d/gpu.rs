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
mod web;
#[cfg(target_arch = "wasm32")]
pub use web::{bitmap_texture, bytes_of, compressed_texture, copy_into, upload_decoded};

/// A tile's content in the GPU's memory (`isard_engine::tiles3d::TileContent`)
pub type GpuMesh = isard_engine::tiles3d::TileContent;

#[cfg(target_arch = "wasm32")]
/// What the uploads need: the GPU's memory, the device and queue; in a browser the pipelines' mipmaps, the frame's
/// encoder (the mipmaps' passes, submitted after the uploads), a buffer the typed arrays are copied
/// through, the bitmaps copied (closed after the submission)
pub struct Upload<'a> {
    pub memory: &'a Memory,
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    #[cfg(target_arch = "wasm32")]
    pub mips: &'a Mips,
    #[cfg(target_arch = "wasm32")]
    pub encoder: &'a mut wgpu::CommandEncoder,
    #[cfg(target_arch = "wasm32")]
    pub scratch: &'a mut Vec<u8>,
    #[cfg(target_arch = "wasm32")]
    pub copied: &'a mut Vec<web_sys::ImageBitmap>,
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
        gpu.add_scene_splats(up.memory, &tiles3d::vertices::splats(splats));
    }

    gpu
}
