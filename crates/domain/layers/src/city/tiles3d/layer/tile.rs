//! A 3D tile's content in the GPU's memory: its mesh and points as `isard_graphic_engine::renderer::tiles3d::Tile` draws
//! them, its Gaussian splats sorted and projected by the graphic engine's kernels

use crate::city::tiles3d::content::Mesh;
use crate::city::tiles3d::metadata::Properties;
use isard_graphic_engine::renderer::meshes::UploadedMesh;
use isard_graphic_engine::renderer::meshes::vertices::points::of_points;
use isard_graphic_engine::renderer::splats::{SplatPiece, prepare_pieces, vertices};
use isard_graphic_engine::renderer::tiles3d::Tile;
use isard_graphic_engine::streaming::budgets::Resident;
use isard_rhi::memory::{Gpu, Image};
use std::rc::Rc;

/// A tile's content in the GPU's memory: its meshes and points as the scene draws them (`tile`), its features'
/// properties, the version of the layer's colors last asked for them
pub(super) struct TileContent {
    /// Its primitives, textures and points about its anchor (ECEF metres, kept in f64: the matrices made relative to
    /// the camera), its features' colors, its splats as the scene sorts and projects them
    pub(super) tile: Tile,
    /// The properties of its features (its vertices' features index their rows)
    pub(super) properties: Option<Rc<Properties>>,
    /// The version of the layer's colors last asked for its features (`Tiles3dLayer::feature_colors`),
    /// whether or not it answered: 0 for none
    pub(super) colors_asked: u32,
    /// The times between which its colors hold: the same features stand (`dated::hide_absent`; from the first,
    /// included, until the second), infinite without dates
    pub(super) colored_for: [f64; 2],
    /// When each of its features stands (`dated::feature_spans`), read the first time they are hidden by their dates;
    /// none before, and again once the layer reads other properties (`Tiles3dLayer::set_feature_time`)
    pub(super) feature_spans: Option<Vec<[f64; 2]>>,
    /// Its splats' bytes on the GPU (its mesh's counted by the mesh)
    bytes: usize,
    used: u64,
}

impl TileContent {
    /// A tile's content of `mesh` made in the GPU's memory, at frame `frame`
    fn new(mesh: UploadedMesh, frame: u64) -> Self {
        Self {
            tile: Tile::new(mesh),
            properties: None,
            colors_asked: 0,
            colored_for: [f64::NEG_INFINITY, f64::INFINITY],
            feature_spans: None,
            bytes: 0,
            used: frame,
        }
    }

    /// Its splats as the scene draws them, in their order along `direction` and sorted again where the view turned
    /// from theirs (`SplatPiece::prepare`), what their sorts and projections hold counted in its memory
    pub(super) fn prepare_splats(&mut self, gpu: &dyn Gpu, direction: [f32; 3]) {
        self.bytes += prepare_pieces(&mut self.tile.splats, gpu, direction);
    }

    /// Its Gaussian splats
    pub(super) fn splats(&self) -> usize {
        self.tile.splats.iter().map(|s| s.count as usize).sum()
    }

    /// Whether it has Gaussian splats (sorted and projected by the scene's kernels)
    pub(super) fn has_splats(&self) -> bool {
        !self.tile.splats.is_empty()
    }

    /// Gaussian splats added from their vertices (`SplatPiece::new`), sorted and projected by the kernels
    ///
    /// # Errors
    ///
    /// The GPU cannot make their table
    fn add_splats(&mut self, gpu: &dyn Gpu, vertices: &[u8]) -> Result<(), String> {
        if let Some(piece) = SplatPiece::new(gpu, vertices)? {
            self.bytes += piece.bytes();
            self.tile.splats.push(piece);
        }

        Ok(())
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

/// A decoded tile's content made in `gpu`'s memory at frame `frame`, its `images` made already (one per
/// `Mesh::images`, none where it could not be): its mesh (`tile_mesh`), its features' properties, its Gaussian splats,
/// those the GPU cannot hold left out and said to `warn`
pub(super) fn tile_content(
    gpu: &dyn Gpu,
    mesh: &Mesh,
    images: Vec<Option<(Image, usize)>>,
    frame: u64,
    warn: impl Fn(&str),
) -> TileContent {
    let mut content = TileContent::new(tile_mesh(gpu, mesh, images), frame);

    content.properties = mesh.properties.clone().map(Rc::new);
    for splats in &mesh.splats {
        if let Err(error) = content.add_splats(gpu, &vertices(splats)) {
            warn(&error);
        }
    }

    content
}

/// A tile decoded on this thread written into `gpu`'s memory, drawn at rest: its primitives quantized, its `images`
/// made (one per `Mesh::images`, none where it could not be, and their bytes in the GPU's memory), its features'
/// count, its points
pub fn tile_mesh(gpu: &dyn Gpu, mesh: &Mesh, images: Vec<Option<(Image, usize)>>) -> UploadedMesh {
    let features = mesh.properties.as_ref().map_or(0, |p| p.features.len());
    let mut made = UploadedMesh::of_quantized(gpu, (mesh.anchor, &mesh.primitives), images, features);

    for points in &mesh.points {
        made.add_points(gpu, &of_points(points));
    }

    made
}
