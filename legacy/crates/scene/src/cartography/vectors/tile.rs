//! A tile of a vector layer: its feature tables, the buffers of its fills, lines, circles and blocks, the prisms its
//! fills are drawn as in relief, its anchor (group 1) and its group (2: its tables, its sublayers' feature uniforms)

use super::SLOT;
use crate::features::Features;
use crate::fills;
use crate::overlay::Overlay;
use glam::DVec2;
use isard_graphic_engine::renderer::tiles::UploadedTile;
use isard_graphic_engine::scene::pieces::Grid;
use isard_graphic_engine::scene::shapes;
use isard_graphic_engine::scene::shapes::{OwnedPolygons, Polygons};
use isard_layers::vector_tiles::mesh as vector_tiles;
use isard_rhi::memory;
use isard_rhi::memory::Group;
use isard_rhi::memory::{Buffer, Gpu, Table, TableFormat};
use std::ops::Range;

/// A tile: its feature tables, its fills (triangles of each sublayer, the prism's once in relief), its lines (pieces
/// of each sublayer), its blocks (triangles of each raised sublayer), its points
pub struct Tile {
    /// Its features' tables (styles, values, visibility, ramp)
    pub features: Features,
    /// Per sublayer: its features (first, end)
    pub(crate) feature_ranges: Vec<(u32, u32)>,
    /// One square over the tile's extent: whether it is in view
    pub grid: Grid,
    /// Its anchor and its drape over the relief (group 1), its prisms' heights with them
    pub overlay: Overlay,
    /// Its buffers on the GPU, each sublayer's range of them, its anchor's point (the middle of its extent)
    pub uploaded: UploadedTile,
    /// Its polygons, for the prisms built in relief and the triangles of the pixels' colors
    pub polygons: OwnedPolygons,
    /// Feature of each polygon, and the polygons of each sublayer
    pub polygon_feature: Vec<u32>,
    /// Each polygon's bounds and rings, for the picking on the CPU (`VectorLayer::pick_fill`)
    pub picks: Vec<isard_graphic_engine::scene::shapes::Pick>,
    /// Per sublayer: its polygons
    pub(crate) fill_parts: Vec<Range<usize>>,
    /// Per sublayer: whether it is raised (its polygons are blocks, not fills)
    pub raised: Vec<bool>,
    /// The ground's lowest and highest altitudes over the tile, and the relief's generation they were read at
    pub ground: Option<(u64, (f32, f32))>,
    /// Bottom and top of its prisms in relief (metres, exaggerated)
    pub heights: (f64, f64),
    /// In view this frame: its fills, its lines, its blocks
    pub shown: (bool, bool, bool),
    /// Per sublayer, once its pixels' colors are drawn over the relief: its triangles (`ReliefFill`)
    pub relief_fills: Vec<Option<ReliefFill>>,
    /// Its pieces sorted by their parts over the relief (`sort`): the relief's generation they were sorted at, each
    /// sublayer's buckets
    pub sorted: Option<(u64, isard_layers::vector_tiles::mesh::Buckets)>,
    /// Tells this tile from one cut again in its place (a sorting under way for the one before)
    pub serial: u64,
    /// What tells its features apart for the picking: its source tile's bytes, its source layers, each feature's
    /// layer and index there (`setVectorTileFeatures`); None until given
    pub features_read: Option<isard_layers::vector_tiles::pick::TileFeatures>,
    /// The last frame that drew it: the map's memory budget lets go of the tiles drawn the least recently first
    pub drawn_in: u64,
}

/// Squares along a side of a tile its fill sublayers' triangles are cut along for the pixels' colors over the relief:
/// each pixel tests the few triangles of its square
const RELIEF_SQUARES: f64 = 64.0;

/// A fill sublayer's triangles for the pixels' colors over the relief (`VectorLayer::offscreen`): its polygons cut
/// along a grid of `RELIEF_SQUARES` squares a side, as `fills::triangle_tables` lays them out, in the GPU's memory;
/// the pass's uniforms (its group, 3, described with the ground points it reads: `pixels_group`)
pub struct ReliefFill {
    /// Its squares: each pixel tests the few triangles of its square
    pub grid: Grid,
    /// Its triangles (`fills::triangle_tables`)
    pub triangles: Table,
    /// Each square's range of them
    pub squares: Table,
    /// The uniforms of its pass (`vectors::PixelUniforms`)
    pub uniforms: Buffer,
}

impl ReliefFill {
    /// Its group (3) in the pass of the pixels' colors: its uniforms, the ground under each pixel (`points`), its
    /// triangles and each square's range of them
    #[must_use]
    pub fn pixels_group(&self, points: memory::Object) -> Group<'_> {
        Group::new(
            &self.uniforms,
            &[Some(points), Some(self.triangles.object()), Some(self.squares.object())],
        )
    }
}

impl Tile {
    /// The tile of `uploaded`, its buffers on the GPU, with what its holder keeps of it: its features' tables (by
    /// `feature_sublayer`, each feature's sublayer), its polygons (`fills`, for the picking and the prisms in relief),
    /// its anchor, which of its sublayers are `raised`
    ///
    /// # Errors
    ///
    /// Its features' tables past the GPU's largest table
    pub fn new(
        gpu: &dyn Gpu,
        uploaded: UploadedTile,
        (fills, feature_sublayer): (&vector_tiles::TileFills, &[u16]),
        (extent, raised): ((DVec2, DVec2), Vec<bool>),
    ) -> Result<Self, String> {
        let polygon_count = fills.polygons.polygon_start.len().saturating_sub(1);

        Ok(Self {
            features: Features::new(gpu, feature_sublayer.len(), super::LAYOUT)?,
            feature_ranges: super::feature_ranges(feature_sublayer),
            grid: super::tile_grid(extent.0, extent.1),
            overlay: Overlay::new(gpu),
            uploaded,
            polygons: OwnedPolygons::new(&fills.polygons),
            polygon_feature: fills.feature.to_vec(),
            picks: shapes::picks_of(&fills.polygons, fills.feature),
            fill_parts: vector_tiles::parts(fills.start, polygon_count),
            raised,
            ground: None,
            heights: (0.0, 0.0),
            shown: (false, false, false),
            relief_fills: Vec::new(),
            sorted: None,
            serial: next_serial(),
            features_read: None,
            drawn_in: 0,
        })
    }

    /// Triangulates the polygons again with their prisms (a tile made flat, drawn in relief) and uploads them
    pub(crate) fn build_prisms(&mut self, gpu: &dyn Gpu) {
        let polygons = self.polygons.as_polygons();
        let (vertices, indices, ranges) =
            vector_tiles::fill_mesh(&polygons, &self.polygon_feature, &self.fill_parts, &self.raised, true);

        self.uploaded
            .upload_fills(gpu, (bytemuck::cast_slice(&vertices), &indices), ranges);
        self.uploaded.prism = true;
    }

    /// The triangles of fill sublayer `s` for the pixels' colors over the relief, built on their first frame there;
    /// None for a sublayer with no fill in the tile (or tables past the GPU's largest texture)
    pub(crate) fn relief_fill(&mut self, gpu: &dyn Gpu, s: usize, uniforms: u64) -> Option<&mut ReliefFill> {
        if self.relief_fills.len() <= s {
            self.relief_fills.resize_with(s + 1, || None);
        }
        if self.relief_fills[s].is_none() {
            self.relief_fills[s] = self.build_relief_fill(gpu, s, uniforms);
        }

        self.relief_fills[s].as_mut()
    }

    /// The triangles of fill sublayer `s` cut along `RELIEF_SQUARES` squares a side, uploaded (`relief_fill`)
    fn build_relief_fill(&self, gpu: &dyn Gpu, s: usize, uniforms: u64) -> Option<ReliefFill> {
        let part = self.fill_parts.get(s).filter(|p| !p.is_empty())?.clone();
        let all = self.polygons.as_polygons();
        let polygons = Polygons {
            points: all.points,
            ring_start: all.ring_start,
            polygon_start: all.polygon_start.get(part.start..=part.end)?,
        };
        let size = self.grid.size / RELIEF_SQUARES;
        let mut mesh = shapes::triangulate_with(&polygons, size, false);
        let chunks = shapes::chunk(&mut mesh, size);

        // The sublayer's polygon numbers to the tile's features
        for vertex in &mut mesh.vertices {
            vertex.feature = self
                .polygon_feature
                .get(part.start + vertex.feature as usize)
                .copied()
                .unwrap_or(u32::MAX);
        }

        let (triangles, ranges) = fills::triangle_tables(&mesh, &chunks.top, &chunks.grid);
        let table = |format, bytes: &[u8], entries| -> Option<Table> {
            let table = gpu.table(format, entries).ok()?;

            gpu.write_table(&table, bytes);
            Some(table)
        };

        Some(ReliefFill {
            grid: chunks.grid,
            triangles: table(
                TableFormat::Rgba32Uint,
                bytemuck::cast_slice(&triangles),
                triangles.len(),
            )?,
            squares: table(TableFormat::Rg32Uint, bytemuck::cast_slice(&ranges), ranges.len())?,
            uniforms: gpu.uniforms(uniforms),
        })
    }

    /// GPU memory of its buffers and tables (bytes): what the map's budget counts
    #[must_use]
    pub fn bytes(&self) -> usize {
        let relief: usize = self
            .relief_fills
            .iter()
            .flatten()
            .map(|r| r.triangles.bytes() + r.squares.bytes())
            .sum();

        self.uploaded.bytes() + self.features.bytes() + relief
    }

    /// Whether a feature of sublayer `s` has a translucent color, at either end of the tile's zooms
    #[must_use]
    pub fn translucent(&self, s: usize) -> bool {
        self.feature_ranges
            .get(s)
            .is_some_and(|&r| self.features.zoom_colors_translucent_in(r))
    }

    /// The fill ranges of sublayer `s`: its top cap, and the rest of its prism in relief
    #[must_use]
    pub fn fill_ranges(&self, s: usize, volume: bool) -> [(u32, u32); 2] {
        self.uploaded
            .fill_ranges
            .get(s)
            .map_or([(0, 0); 2], |&[top, rest]| [top, if volume { rest } else { (0, 0) }])
    }

    /// The pieces of sublayer `s` (first, end) if it has some and the tile's lines are in view
    #[must_use]
    pub(crate) fn lines_shown(&self, s: usize) -> Option<(u32, u32)> {
        shown_range(&self.uploaded.line_ranges, s, self.shown.1)
    }

    /// The points of sublayer `s` (first, end) if it has some and the tile's lines are in view
    #[must_use]
    pub(crate) fn circles_shown(&self, s: usize) -> Option<(u32, u32)> {
        shown_range(&self.uploaded.circle_ranges, s, self.shown.1)
    }

    /// The blocks' triangles of sublayer `s` (first, end) if it has some and the tile's blocks are in view
    #[must_use]
    pub(crate) fn blocks_shown(&self, s: usize) -> Option<(u32, u32)> {
        shown_range(&self.uploaded.block_ranges, s, self.shown.2)
    }

    /// Its group (2), described: sublayer `s`'s slot of the layer's feature uniforms (`slots`), its features'
    /// tables, its line table
    #[must_use]
    pub fn features_group<'a>(&'a self, slots: &'a Buffer, s: usize) -> Group<'a> {
        let [styles, values, mask, ramp] = self.features.tables().map(|t| Some(t.object()));

        Group::new(
            slots,
            &[
                styles,
                values,
                mask,
                ramp,
                None,
                Some(self.uploaded.line_table.object()),
            ],
        )
        .at(s as u32 * SLOT as u32)
    }
}

/// The range of sublayer `s` among `ranges`, if it is not empty and `shown`
fn shown_range(ranges: &[(u32, u32)], s: usize, shown: bool) -> Option<(u32, u32)> {
    ranges.get(s).copied().filter(|&(first, end)| shown && end > first)
}

/// A serial for a new tile (`Tile::serial`)
pub(crate) fn next_serial() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}
