//! A 3D tile's content in the GPU's memory (`TileContent`: its meshes and points as the scene draws them, its Gaussian
//! splats sorted and projected by the scene's kernels, what the backend adds), and how a decoded tile gets there
//! (`TileBackend`): natively through the GPU's memory alone (`MemoryBackend`, `upload_mesh`: its images decoded by
//! the application's decoder or KTX2 transcoded, made images of the memory); in a browser the backend's own (the
//! bitmaps the browser decoded, the textures its workers transcoded)

use super::Images;
use crate::loading::Resident;
use isard_core::draw::gpu::Gpu;
use isard_scene::city::meshes::Mesh as SceneMesh;
use isard_scene::city::splats::SplatPiece;
use isard_scene::city::tiles3d::Tile;
use tiles3d::decode::Mesh;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsValue;

/// What a backend adds to a tile's content (the WebGL2 fallback's splats, sorted on the CPU); nothing natively
pub trait TileExtra: Default {
    /// Its Gaussian splats
    fn splats(&self) -> usize {
        0
    }

    /// Its bytes in the GPU's memory
    fn bytes(&self) -> usize {
        0
    }
}

impl TileExtra for () {}

/// A tile's content in the GPU's memory: its meshes and points as the scene draws them (`tile`), what the backend adds
/// (`extra`), its features' properties, the version of the layer's colors last asked for them
pub struct TileContent<X> {
    /// Its primitives, textures and points about its anchor (ECEF metres, kept in f64: the matrices made relative to
    /// the camera), its features' colors, its splats as the scene sorts and projects them
    pub tile: Tile,
    /// The backend's own (the WebGL2 fallback's splats)
    pub extra: X,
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
    pub bytes: usize,
    used: u64,
}

impl<X: TileExtra> TileContent<X> {
    /// A tile's content of `mesh` made in the GPU's memory, at frame `frame`
    #[must_use]
    pub fn new(mesh: SceneMesh, frame: u64) -> Self {
        Self {
            tile: Tile::new(mesh),
            extra: X::default(),
            properties: None,
            colors_asked: 0,
            bytes: 0,
            used: frame,
        }
    }

    /// Its splats as the scene draws them, in their order along `direction` and sorted again where the view turned
    /// from theirs (`SplatPiece::prepare`), what their sorts and projections hold counted in its memory
    pub fn prepare_splats(&mut self, gpu: &dyn Gpu, direction: [f32; 3]) {
        self.bytes += isard_scene::city::splats::prepare_pieces(&mut self.tile.splats, gpu, direction);
    }

    /// Its Gaussian splats, the scene's and the backend's
    #[must_use]
    pub fn splats(&self) -> usize {
        self.tile.splats.iter().map(|s| s.count as usize).sum::<usize>() + self.extra.splats()
    }

    /// Its splats are the scene's (sorted and projected by its kernels) and none of the backend's
    #[must_use]
    pub fn has_splats(&self) -> bool {
        !self.tile.splats.is_empty() || self.extra.splats() > 0
    }

    /// Its scene's splats added from their vertices (`SPLAT_STRIDE` bytes each), sorted and projected by the kernels
    pub fn add_scene_splats(&mut self, gpu: &dyn Gpu, vertices: &[u8]) {
        if let Ok(Some(piece)) = SplatPiece::new(gpu, vertices) {
            self.bytes += piece.bytes();
            self.tile.splats.push(piece);
        }
    }
}

impl<X: TileExtra> Resident for TileContent<X> {
    fn bytes(&self) -> usize {
        self.bytes + self.extra.bytes() + self.tile.mesh.bytes
    }

    fn used(&self) -> u64 {
        self.used
    }

    fn touch(&mut self, frame: u64) {
        self.used = frame;
    }
}

/// How a backend makes a decoded tile's content in its GPU's memory (`Gpu`: the memory port, or the backend's own
/// memory where it reads more of it), within a frame's uploads (`begin`, `end`: a browser's mipmaps drawn and its
/// bitmaps closed after them); and the splats it sorts on the CPU itself (the WebGL2 fallback's)
pub trait TileBackend {
    /// The GPU's memory it uploads into
    type Gpu<'g>: Gpu + ?Sized + 'g;
    /// What it adds to a tile's content
    type Extra: TileExtra;

    /// Before the frame's uploads
    fn begin(&mut self, _gpu: &Self::Gpu<'_>) {}

    /// A mesh decoded on this thread, with its images (one per `Mesh::images`), made in the GPU's memory at `frame`;
    /// `compress`: its opaque images compressed for the GPU
    fn upload(&mut self, gpu: &Self::Gpu<'_>, decoded: (&Mesh, Images), at: (u64, bool)) -> TileContent<Self::Extra>;

    /// A tile a decoding worker delivered (`{ anchor, primitives: [...] }`), made in the GPU's memory
    ///
    /// # Errors
    ///
    /// What could not be read of it or made
    #[cfg(target_arch = "wasm32")]
    fn upload_decoded(
        &mut self,
        gpu: &Self::Gpu<'_>,
        decoded: &JsValue,
        frame: u64,
    ) -> Result<TileContent<Self::Extra>, String>;

    /// After the frame's uploads
    fn end(&mut self, _gpu: &Self::Gpu<'_>) {}

    /// Before the frame's sorts of the splats the backend sorts itself
    fn begin_sorts(&mut self) {}

    /// The splats it sorts itself (`extra`'s), ordered and sorted again for `direction` (the view in the tile's frame)
    /// within its budget; whether some wait for a frame
    fn sort(&mut self, _gpu: &Self::Gpu<'_>, _extra: &mut Self::Extra, _direction: [f32; 3]) -> bool {
        false
    }
}

/// A tile's image natively: decoded by the application's decoder, or a KTX2 image's bytes (transcoded as it is
/// uploaded, `tile_image`)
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

/// An image of a tile or a model made an image of the GPU's memory natively, as the page's decoding workers make it: a
/// KTX2 image transcoded to the best format the GPU reads, an opaque one compressed in BC1 or ETC1 when `compress`
/// (a 3D Tiles layer's, `setTiles3dCompressTextures`), else RGBA8 mipmapped; and its bytes there
#[cfg(not(target_arch = "wasm32"))]
pub fn tile_image(gpu: &dyn Gpu, image: &TileImage, compress: bool) -> Option<(isard_core::draw::gpu::Image, usize)> {
    let made = match image {
        TileImage::Ktx2(bytes) => isard_scene::city::images::ktx2(gpu, bytes),
        TileImage::Decoded(image) => {
            isard_scene::city::images::decoded(gpu, image.pixels(), image.dimensions(), compress)
        }
    };

    made.inspect_err(|e| crate::host::warn(&format!("3D Tiles: {e}"))).ok()
}

/// A mesh decoded on this thread made in the GPU's memory natively (`gpu`), with its images (a texture each, shared by
/// the primitives using it, `tile_image`), its features' properties, its Gaussian splats as the scene's
#[cfg(not(target_arch = "wasm32"))]
pub fn upload_mesh<X: TileExtra>(
    gpu: &dyn Gpu,
    (mesh, images): (&Mesh, Images),
    (frame, compress): (u64, bool),
) -> TileContent<X> {
    let images = images
        .into_iter()
        .map(|image| tile_image(gpu, image.as_deref()?, compress))
        .collect();
    let mut content = TileContent::new(SceneMesh::of_tile(gpu, mesh, images), frame);

    content.properties = mesh.properties.clone().map(std::rc::Rc::new);
    for splats in &mesh.splats {
        content.add_scene_splats(gpu, &tiles3d::vertices::splats(splats));
    }

    content
}

/// The backend of a host drawing through the GPU's memory alone (natively: Metal, wgpu): its uploads `upload_mesh`,
/// its splats the scene's
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
pub struct MemoryBackend;

#[cfg(not(target_arch = "wasm32"))]
impl TileBackend for MemoryBackend {
    type Gpu<'g> = dyn Gpu + 'g;
    type Extra = ();

    fn upload(&mut self, gpu: &dyn Gpu, decoded: (&Mesh, Images), at: (u64, bool)) -> TileContent<()> {
        upload_mesh(gpu, decoded, at)
    }
}
