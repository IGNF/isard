//! A tile of a vector layer: its feature tables, the buffers of its fills, lines, circles and blocks, the prisms its
//! fills are drawn as in relief, its anchor (group 1) and its group (2: its tables, its sublayers' feature uniforms)

use super::SLOT;
use crate::features::Features;
use crate::fills;
use crate::overlay::Overlay;
use glam::DVec2;
use isard_graphic_engine::scene::pieces::Grid;
use isard_graphic_engine::scene::shapes;
use isard_graphic_engine::scene::shapes::{OwnedPolygons, Polygons};
use isard_layers::vector_tiles::mesh as vector_tiles;
use isard_rhi::memory;
use isard_rhi::memory::{Buffer, BufferUse, Gpu, Table, TableFormat};
use isard_rhi::memory::{Group, Handle, Slots as Store};
use std::ops::Range;

/// A tile: its feature tables, its fills (triangles of each sublayer, the prism's once in relief), its lines (pieces
/// of each sublayer), its blocks (triangles of each raised sublayer), its points
pub struct Tile {
    /// Its features' tables (styles, values, visibility, ramp)
    pub features: Features,
    /// Per sublayer: its features (first, end)
    pub(crate) feature_ranges: Vec<(u32, u32)>,
    /// Its anchor's point (Mercator): the middle of its extent
    pub origin: DVec2,
    /// One square over the tile's extent: whether it is in view
    pub grid: Grid,
    /// Its anchor and its drape over the relief (group 1), its prisms' heights with them
    pub overlay: Overlay,
    /// Its fills' vertices (`shapes::Vertex`)
    pub fill_vertices: Buffer,
    /// Their triangles
    pub fill_indices: Buffer,
    /// Its polygons, for the prisms built in relief and the triangles of the pixels' colors
    pub polygons: OwnedPolygons,
    /// Feature of each polygon, and the polygons of each sublayer
    pub polygon_feature: Vec<u32>,
    /// Each polygon's bounds and rings, for the picking on the CPU (`VectorLayer::pick_fill`)
    pub picks: Vec<isard_graphic_engine::scene::shapes::Pick>,
    /// Per sublayer: its polygons
    pub(crate) fill_parts: Vec<Range<usize>>,
    /// Per sublayer: its top cap, then the rest of its prism (indices)
    pub fill_ranges: Vec<[(u32, u32); 2]>,
    /// Whether its fills' prisms are built (drawn in relief)
    pub prism: bool,
    /// Its line pieces (`vector_tiles::TilePiece`) and the table of its lines (feature and length)
    pub pieces: Buffer,
    /// The table of its lines: each one's feature and length
    pub line_table: Table,
    /// Per sublayer: its pieces
    pub line_ranges: Vec<(u32, u32)>,
    /// Its blocks (`city::extrusion::Block`)
    pub blocks: Buffer,
    /// Their triangles
    pub block_indices: Buffer,
    /// Per sublayer: its blocks' triangles
    pub block_ranges: Vec<(u32, u32)>,
    /// Its points (`isard_core::mesh::points::Point`), drawn as the circle sublayers' circles
    pub points: Buffer,
    /// Per sublayer, its points
    pub(crate) circle_ranges: Vec<(u32, u32)>,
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
    /// Its fills' vertices (as bytes) and triangles, uploaded again
    pub(crate) fn upload_fills(&mut self, gpu: &dyn Gpu, vertices: &[u8], indices: &[u32]) {
        self.fill_vertices = gpu.buffer(BufferUse::Vertices, vertices);
        self.fill_indices = gpu.buffer(BufferUse::Indices, bytemuck::cast_slice(indices));
    }

    /// Triangulates the polygons again with their prisms (a tile made flat, drawn in relief) and uploads them
    pub(crate) fn build_prisms(&mut self, gpu: &dyn Gpu) {
        let polygons = self.polygons.as_polygons();
        let (vertices, indices, ranges) =
            vector_tiles::fill_mesh(&polygons, &self.polygon_feature, &self.fill_parts, &self.raised, true);

        self.upload_fills(gpu, bytemuck::cast_slice(&vertices), &indices);
        self.fill_ranges = ranges;
        self.prism = true;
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
    pub fn bytes(&self) -> usize {
        let buffers: u64 = [
            &self.fill_vertices,
            &self.fill_indices,
            &self.blocks,
            &self.block_indices,
            &self.points,
        ]
        .into_iter()
        .map(Buffer::size)
        .sum::<u64>()
            + self.pieces.size();

        let relief: usize = self
            .relief_fills
            .iter()
            .flatten()
            .map(|r| r.triangles.bytes() + r.squares.bytes())
            .sum();

        buffers as usize + self.line_table.bytes() + self.features.bytes() + relief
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
        self.fill_ranges
            .get(s)
            .map_or([(0, 0); 2], |&[top, rest]| [top, if volume { rest } else { (0, 0) }])
    }

    /// The pieces of sublayer `s` (first, end) if it has some and the tile's lines are in view
    #[must_use]
    pub(crate) fn lines_shown(&self, s: usize) -> Option<(u32, u32)> {
        shown_range(&self.line_ranges, s, self.shown.1)
    }

    /// The points of sublayer `s` (first, end) if it has some and the tile's lines are in view
    #[must_use]
    pub(crate) fn circles_shown(&self, s: usize) -> Option<(u32, u32)> {
        shown_range(&self.circle_ranges, s, self.shown.1)
    }

    /// The blocks' triangles of sublayer `s` (first, end) if it has some and the tile's blocks are in view
    #[must_use]
    pub(crate) fn blocks_shown(&self, s: usize) -> Option<(u32, u32)> {
        shown_range(&self.block_ranges, s, self.shown.2)
    }

    /// Its group (2), described: sublayer `s`'s slot of the layer's feature uniforms (`slots`), its features'
    /// tables, its line table
    #[must_use]
    pub fn features_group<'a>(&'a self, slots: &'a Buffer, s: usize) -> Group<'a> {
        let [styles, values, mask, ramp] = self.features.tables().map(|t| Some(t.object()));

        Group::new(
            slots,
            &[styles, values, mask, ramp, None, Some(self.line_table.object())],
        )
        .at(s as u32 * SLOT as u32)
    }
}

/// A layer's tiles, by key: kept by handle (`draw::Store`, what the layer's draw list names), in the order of their
/// keys (the drawing's, the picking's numbers)
#[derive(Default)]
pub struct Tiles {
    store: Store<Tile>,
    /// Their keys and handles, sorted by key: walked every pass, sublayer after sublayer, a few tens of them
    keys: Vec<(u32, Handle)>,
}

impl Tiles {
    /// Keeps `tile` as tile `key`, the one it replaces let go of
    pub fn insert(&mut self, key: u32, tile: Tile) {
        let handle = self.store.insert(tile);

        match self.keys.binary_search_by_key(&key, |&(k, _)| k) {
            Ok(at) => {
                let old = std::mem::replace(&mut self.keys[at].1, handle);

                self.store.remove(old);
            }
            Err(at) => self.keys.insert(at, (key, handle)),
        }
    }

    /// Lets go of tile `key`
    pub fn remove(&mut self, key: u32) -> Option<Tile> {
        let at = self.keys.binary_search_by_key(&key, |&(k, _)| k).ok()?;

        self.store.remove(self.keys.remove(at).1)
    }

    /// The tile `handle` names, if it still does
    #[must_use]
    pub fn get(&self, handle: Handle) -> Option<&Tile> {
        self.store.get(handle)
    }

    /// Tile `key`, to change
    pub fn get_mut(&mut self, key: u32) -> Option<&mut Tile> {
        let at = self.keys.binary_search_by_key(&key, |&(k, _)| k).ok()?;

        self.store.get_mut(self.keys[at].1)
    }

    /// Whether it has tile `key`
    #[must_use]
    pub fn contains(&self, key: u32) -> bool {
        self.keys.binary_search_by_key(&key, |&(k, _)| k).is_ok()
    }

    /// Tile `key`
    #[must_use]
    pub fn by_key(&self, key: u32) -> Option<&Tile> {
        let at = self.keys.binary_search_by_key(&key, |&(k, _)| k).ok()?;

        self.store.get(self.keys[at].1)
    }

    /// Whether it has no tile
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// The tiles in the order of their keys, with their keys and handles
    pub fn iter(&self) -> impl Iterator<Item = (u32, Handle, &Tile)> {
        self.keys
            .iter()
            .filter_map(|&(key, handle)| Some((key, handle, self.store.get(handle)?)))
    }

    /// The tiles in the order of their keys
    pub fn values(&self) -> impl Iterator<Item = &Tile> {
        self.iter().map(|(_, _, tile)| tile)
    }

    /// Changes each tile, in the order of their keys
    pub(crate) fn for_each_mut(&mut self, mut change: impl FnMut(u32, &mut Tile)) {
        for &(key, handle) in &self.keys {
            if let Some(tile) = self.store.get_mut(handle) {
                change(key, tile);
            }
        }
    }

    /// The tiles to change, in no order
    pub(crate) fn values_mut(&mut self) -> impl Iterator<Item = &mut Tile> {
        self.store.values_mut()
    }

    /// The handles of the tiles let go of given again: the layer's draw list is made again (`Store::release`)
    pub fn release(&mut self) {
        self.store.release();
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
