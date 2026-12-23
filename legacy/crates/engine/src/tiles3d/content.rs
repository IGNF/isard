//! A 3D tile's content in the GPU's memory (`TileContent`: its mesh and points as `ge::renderer::tiles3d::Tile` draws
//! them, its Gaussian splats sorted and projected by the scene's kernels), and how a decoded tile gets there
//! (`TileBackend`): its mesh by `tile_content` on both platforms; its images by the backend: natively decoded by the
//! application's decoder or KTX2 transcoded (`MemoryBackend`, `tile_image`), in a browser as the page's decoding
//! workers prepared them (bitmaps copied, textures compressed or transcoded)

use super::Images;
use isard_graphic_engine::renderer::compute::{DispatchList, Dispatched};
use isard_graphic_engine::renderer::draw::{DrawList, Resources};
#[cfg(not(target_arch = "wasm32"))]
use isard_graphic_engine::renderer::images;
use isard_graphic_engine::renderer::meshes::UploadedMesh;
use isard_graphic_engine::renderer::splats::SplatPiece;
use isard_graphic_engine::renderer::tiles3d::Tile;
use isard_graphic_engine::streaming::budgets::Resident;
use isard_layers::city::tiles3d::content::Mesh;
use isard_rhi::memory::Gpu;

/// A tile's content in the GPU's memory: its meshes and points as the scene draws them (`tile`), its features'
/// properties, the version of the layer's colors last asked for them
pub struct TileContent {
    /// Its primitives, textures and points about its anchor (ECEF metres, kept in f64: the matrices made relative to
    /// the camera), its features' colors, its splats as the scene sorts and projects them
    pub tile: Tile,
    /// The properties of its features (its vertices' features index their rows)
    pub properties: Option<std::rc::Rc<isard_layers::city::tiles3d::metadata::Properties>>,
    /// The version of the layer's colors last asked of the page for its features (`Tiles3dLayer::feature_colors`),
    /// whether or not it answered: 0 for none
    pub colors_asked: u32,
    /// Its splats' bytes on the GPU (its mesh's counted by the mesh)
    pub bytes: usize,
    used: u64,
}

impl TileContent {
    /// A tile's content of `mesh` made in the GPU's memory, at frame `frame`
    #[must_use]
    pub fn new(mesh: UploadedMesh, frame: u64) -> Self {
        Self {
            tile: Tile::new(mesh),
            properties: None,
            colors_asked: 0,
            bytes: 0,
            used: frame,
        }
    }

    /// Its splats as the scene draws them, in their order along `direction` and sorted again where the view turned
    /// from theirs (`SplatPiece::prepare`), what their sorts and projections hold counted in its memory
    pub fn prepare_splats(&mut self, gpu: &dyn Gpu, direction: [f32; 3]) {
        self.bytes += isard_graphic_engine::renderer::splats::prepare_pieces(&mut self.tile.splats, gpu, direction);
    }

    /// Its Gaussian splats
    #[must_use]
    pub fn splats(&self) -> usize {
        self.tile.splats.iter().map(|s| s.count as usize).sum()
    }

    /// Whether it has Gaussian splats (sorted and projected by the scene's kernels)
    #[must_use]
    pub fn has_splats(&self) -> bool {
        !self.tile.splats.is_empty()
    }

    /// Its scene's splats added from their vertices (`SPLAT_STRIDE` bytes each), sorted and projected by the kernels
    pub fn add_scene_splats(&mut self, gpu: &dyn Gpu, vertices: &[u8]) {
        if let Ok(Some(piece)) = SplatPiece::new(gpu, vertices) {
            self.bytes += piece.bytes();
            self.tile.splats.push(piece);
        }
    }
}

impl Resident for TileContent {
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

/// How a backend makes a decoded tile's content in its GPU's memory (`Gpu`: the memory port, or the backend's own
/// memory where it reads more of it), within a frame's uploads (`begin`, `end`: a browser's mipmaps drawn and its
/// bitmaps closed after them)
pub trait TileBackend {
    /// The GPU's memory it uploads into
    type Gpu<'g>: Gpu + ?Sized + 'g;

    /// Before the frame's uploads
    fn begin(&mut self, _gpu: &Self::Gpu<'_>) {}

    /// A mesh decoded on this thread, with its images (one per `Mesh::images`), made in the GPU's memory at `frame`;
    /// `compress`: its opaque images compressed for the GPU
    fn upload(&mut self, gpu: &Self::Gpu<'_>, decoded: (&Mesh, Images), at: (u64, bool)) -> TileContent;

    /// After the frame's uploads
    fn end(&mut self, _gpu: &Self::Gpu<'_>) {}

    /// The layer's update before a frame as the map asks it (`isard_map::map::layer::Layer::update`), for a backend
    /// uploading through the frame's memory; a renderer with a GPU of its own updates the layer itself: nothing here
    fn update(
        _layer: &mut super::Tiles3dLayer<Self>,
        _frame: &isard_layers::Frame<'_>,
        _loading: &isard_map::map::update::FrameLoading<'_>,
    ) -> bool
    where
        Self: Sized,
    {
        false
    }

    /// The layer's list of the frame and what its handles name, for a backend whose host draws lists alone
    fn list(_layer: &super::Tiles3dLayer<Self>) -> Option<(&DrawList, &dyn Resources)>
    where
        Self: Sized,
    {
        None
    }

    /// The layer's computations of the frame (its splats sorted and projected), for the same backend
    fn dispatches(_layer: &super::Tiles3dLayer<Self>) -> Option<(&DispatchList, &dyn Dispatched)>
    where
        Self: Sized,
    {
        None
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
/// (a 3D Tiles layer's, `compressTextures` of `addTiles3d`), else RGBA8 mipmapped; and its bytes there
#[cfg(not(target_arch = "wasm32"))]
pub fn tile_image(gpu: &dyn Gpu, image: &TileImage, compress: bool) -> Option<(isard_rhi::memory::Image, usize)> {
    let made = match image {
        TileImage::Ktx2(bytes) => images::ktx2(gpu, bytes),
        TileImage::Decoded(image) => images::decoded(gpu, image.pixels(), image.dimensions(), compress),
    };

    made.inspect_err(|e| crate::host::warn(&format!("3D Tiles: {e}"))).ok()
}

/// A mesh decoded on this thread made in the GPU's memory natively (`gpu`), with its images (a texture each, shared by
/// the primitives using it, `tile_image`)
#[cfg(not(target_arch = "wasm32"))]
pub fn upload_mesh(gpu: &dyn Gpu, (mesh, images): (&Mesh, Images), (frame, compress): (u64, bool)) -> TileContent {
    let images = images
        .into_iter()
        .map(|image| tile_image(gpu, image.as_deref()?, compress))
        .collect();

    tile_content(gpu, mesh, images, frame)
}

/// A decoded tile's content made in `gpu`'s memory at frame `frame`, its `images` made already (one per
/// `Mesh::images`, none where it could not be): its mesh (`tile_mesh`), its features' properties, its Gaussian splats as
/// the scene's
pub fn tile_content(
    gpu: &dyn Gpu,
    mesh: &Mesh,
    images: Vec<Option<(isard_rhi::memory::Image, usize)>>,
    frame: u64,
) -> TileContent {
    let mut content = TileContent::new(tile_mesh(gpu, mesh, images), frame);

    content.properties = mesh.properties.clone().map(std::rc::Rc::new);
    for splats in &mesh.splats {
        content.add_scene_splats(gpu, &isard_graphic_engine::renderer::splats::vertices(splats));
    }

    content
}

/// A tile decoded on this thread written into `gpu`'s memory, drawn at rest: its primitives quantized, its `images`
/// made (one per `Mesh::images`, none where it could not be, and their bytes in the GPU's memory), its features'
/// count, its points
pub fn tile_mesh(gpu: &dyn Gpu, mesh: &Mesh, images: Vec<Option<(isard_rhi::memory::Image, usize)>>) -> UploadedMesh {
    let features = mesh.properties.as_ref().map_or(0, |p| p.features.len());
    let mut made = UploadedMesh::of_quantized(gpu, (mesh.anchor, &mesh.primitives), images, features);

    for points in &mesh.points {
        made.add_points(
            gpu,
            &isard_graphic_engine::renderer::meshes::vertices::points::of_points(points),
        );
    }

    made
}

/// The backend of a host drawing through the GPU's memory alone (natively: Metal, wgpu): its uploads `upload_mesh`,
/// its splats the scene's
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
pub struct MemoryBackend;

#[cfg(not(target_arch = "wasm32"))]
impl TileBackend for MemoryBackend {
    type Gpu<'g> = dyn Gpu + 'g;

    fn upload(&mut self, gpu: &dyn Gpu, decoded: (&Mesh, Images), at: (u64, bool)) -> TileContent {
        upload_mesh(gpu, decoded, at)
    }

    fn update(
        layer: &mut super::Tiles3dLayer<Self>,
        frame: &isard_layers::Frame<'_>,
        loading: &isard_map::map::update::FrameLoading<'_>,
    ) -> bool {
        let tiles = super::Tiles3dFrame::of(frame, loading);

        layer.prepare(&tiles, frame.gpu)
    }

    fn list(layer: &super::Tiles3dLayer<Self>) -> Option<(&DrawList, &dyn Resources)> {
        Some((layer.draws.scene.list(), layer))
    }

    fn dispatches(layer: &super::Tiles3dLayer<Self>) -> Option<(&DispatchList, &dyn Dispatched)> {
        Some((layer.draws.scene.dispatches(), layer))
    }
}
