//! A tile of a vector layer: its feature tables, the buffers of its fills, lines, circles and blocks, the prisms its
//! fills are drawn as in relief, its anchor (group 1) and its group (2: its tables, its sublayers' feature uniforms)

use crate::render::Shared;
use crate::render::draw::Store;
use crate::render::layers::features::lines::buffer;
use crate::render::layers::features::{Features, fills};
use crate::render::shared::overlay::Overlay;
use crate::render::shared::table;
use glam::DVec2;
use isard_core::cartography::vector_tiles;
use isard_core::draw::Handle;
use isard_core::mesh::pieces::Grid;
use isard_core::mesh::shapes::{self, OwnedPolygons, Polygons};
use std::ops::Range;

/// A tile: its feature tables, its fills (triangles of each sublayer, the prism's once in relief), its lines (pieces
/// of each sublayer), its blocks (triangles of each raised sublayer), its points
pub(super) struct Tile {
    pub(super) features: Features,
    /// Per sublayer: its features (first, end)
    pub(super) feature_ranges: Vec<(u32, u32)>,
    pub(super) origin: DVec2,
    /// One square over the tile's extent: whether it is in view
    pub(super) grid: Grid,
    /// Its anchor and its drape over the relief (group 1), its prisms' heights with them
    pub(super) overlay: Overlay,
    /// Its overlay's group, made again as it prepares (the vector tiles drawn by wgpu alone until #529's step 3)
    pub(super) overlay_group: wgpu::BindGroup,
    pub(super) fill_vertices: wgpu::Buffer,
    pub(super) fill_indices: wgpu::Buffer,
    pub(super) polygons: OwnedPolygons,
    /// Feature of each polygon, and the polygons of each sublayer
    pub(super) polygon_feature: Vec<u32>,
    /// Each polygon's bounds and rings, for the picking on the CPU (`VectorLayer::pick_ground`)
    pub(super) picks: Vec<isard_core::mesh::shapes::Pick>,
    pub(super) fill_parts: Vec<Range<usize>>,
    /// Per sublayer: its top cap, then the rest of its prism (indices)
    pub(super) fill_ranges: Vec<[(u32, u32); 2]>,
    pub(super) prism: bool,
    /// Its line pieces (`vector_tiles::TilePiece`) and the table of its lines (feature and length)
    pub(super) pieces: wgpu::Buffer,
    pub(super) line_table: wgpu::Texture,
    /// Per sublayer: its pieces
    pub(super) line_ranges: Vec<(u32, u32)>,
    pub(super) blocks: wgpu::Buffer,
    pub(super) block_indices: wgpu::Buffer,
    /// Per sublayer: its blocks' triangles
    pub(super) block_ranges: Vec<(u32, u32)>,
    /// Its points (`isard_core::mesh::points::Point`), drawn as the circle sublayers' circles; per sublayer, its points
    pub(super) points: wgpu::Buffer,
    pub(super) circle_ranges: Vec<(u32, u32)>,
    /// Per sublayer: whether it is raised (its polygons are blocks, not fills)
    pub(super) raised: Vec<u8>,
    /// The ground's lowest and highest altitudes over the tile, and the relief's generation they were read at
    pub(super) ground: Option<(u64, (f32, f32))>,
    /// Bottom and top of its prisms in relief (metres, exaggerated)
    pub(super) heights: (f64, f64),
    /// In view this frame: its fills, its lines, its blocks
    pub(super) shown: (bool, bool, bool),
    /// Its group (2), and the generation of the layer's uniforms it binds
    pub(super) group: Option<(u64, wgpu::BindGroup)>,
    /// Per sublayer, once its pixels' colors are drawn over the relief: its triangles (`ReliefFill`)
    pub(super) relief_fills: Vec<Option<ReliefFill>>,
    /// Its pieces sorted by their parts over the relief (`sort`): the relief's generation they were sorted at, each
    /// sublayer's buckets
    pub(super) sorted: Option<(u64, isard_core::cartography::vector_tiles::Buckets)>,
    /// Tells this tile from one cut again in its place (a sorting under way for the one before)
    #[cfg_attr(feature = "webgl", expect(dead_code, reason = "the WebGL2 fallback sorts no pieces"))]
    pub(super) serial: u64,
}

/// Squares along a side of a tile its fill sublayers' triangles are cut along for the pixels' colors over the relief:
/// each pixel tests the few triangles of its square
const RELIEF_SQUARES: f64 = 64.0;

/// A fill sublayer's triangles for the pixels' colors over the relief (`VectorLayer::offscreen`): its polygons cut
/// along a grid of `RELIEF_SQUARES` squares a side, as `fills::triangle_tables` lays them out; the pass's uniforms and
/// its group (3), with the relief's depth it binds
pub(super) struct ReliefFill {
    pub(super) grid: Grid,
    pub(super) triangles: wgpu::TextureView,
    pub(super) squares: wgpu::TextureView,
    /// GPU memory of its tables (bytes)
    pub(super) bytes: usize,
    pub(super) uniforms: wgpu::Buffer,
    pub(super) group: Option<(wgpu::TextureView, wgpu::BindGroup)>,
}

impl Tile {
    /// Its fills' vertices (as bytes) and triangles, uploaded again
    pub(super) fn upload_fills(&mut self, device: &wgpu::Device, vertices: &[u8], indices: &[u32]) {
        self.fill_vertices = buffer(device, wgpu::BufferUsages::VERTEX, vertices);
        self.fill_indices = buffer(device, wgpu::BufferUsages::INDEX, bytemuck::cast_slice(indices));
    }

    /// Triangulates the polygons again with their prisms (a tile made flat, drawn in relief) and uploads them
    pub(super) fn build_prisms(&mut self, device: &wgpu::Device) {
        let polygons = self.polygons.as_polygons();
        let (vertices, indices, ranges) =
            vector_tiles::fill_mesh(&polygons, &self.polygon_feature, &self.fill_parts, &self.raised, true);

        self.upload_fills(device, bytemuck::cast_slice(&vertices), &indices);
        self.fill_ranges = ranges;
        self.prism = true;
    }

    /// The triangles of fill sublayer `s` for the pixels' colors over the relief, built on their first frame there;
    /// None for a sublayer with no fill in the tile (or tables past the GPU's largest texture)
    pub(super) fn relief_fill(
        &mut self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        s: usize,
        uniforms: u64,
    ) -> Option<&mut ReliefFill> {
        if self.relief_fills.len() <= s {
            self.relief_fills.resize_with(s + 1, || None);
        }
        if self.relief_fills[s].is_none() {
            self.relief_fills[s] = self.build_relief_fill((device, queue), s, uniforms);
        }

        self.relief_fills[s].as_mut()
    }

    /// The triangles of fill sublayer `s` cut along `RELIEF_SQUARES` squares a side, uploaded (`relief_fill`)
    fn build_relief_fill(
        &self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        s: usize,
        uniforms: u64,
    ) -> Option<ReliefFill> {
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
        let (triangle_view, squares) = fills::triangle_views(device, queue, (&triangles, &ranges)).ok()?;

        Some(ReliefFill {
            grid: chunks.grid,
            triangles: triangle_view,
            squares,
            bytes: size_of_val(triangles.as_slice()) + size_of_val(ranges.as_slice()),
            uniforms: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("vector fill pixels"),
                size: uniforms,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            group: None,
        })
    }

    /// GPU memory of its buffers and tables (bytes): what the map's budget counts
    pub(super) fn bytes(&self) -> usize {
        let buffers: u64 = [
            &self.fill_vertices,
            &self.fill_indices,
            &self.pieces,
            &self.blocks,
            &self.block_indices,
            &self.points,
        ]
        .into_iter()
        .map(wgpu::Buffer::size)
        .sum();

        let relief: usize = self.relief_fills.iter().flatten().map(|r| r.bytes).sum();

        buffers as usize + table::bytes(&self.line_table) + self.features.bytes() + relief
    }

    /// Whether a feature of sublayer `s` has a translucent color, at either end of the tile's zooms
    pub(super) fn translucent(&self, s: usize) -> bool {
        self.feature_ranges
            .get(s)
            .is_some_and(|&r| self.features.zoom_colors_translucent_in(r))
    }

    /// The fill ranges of sublayer `s`: its top cap, and the rest of its prism in relief
    pub(super) fn fill_ranges(&self, s: usize, volume: bool) -> [(u32, u32); 2] {
        self.fill_ranges
            .get(s)
            .map_or([(0, 0); 2], |&[top, rest]| [top, if volume { rest } else { (0, 0) }])
    }

    /// The pieces of sublayer `s` (first, end) if it has some and the tile's lines are in view
    pub(super) fn lines_shown(&self, s: usize) -> Option<(u32, u32)> {
        shown_range(&self.line_ranges, s, self.shown.1)
    }

    /// The points of sublayer `s` (first, end) if it has some and the tile's lines are in view
    pub(super) fn circles_shown(&self, s: usize) -> Option<(u32, u32)> {
        shown_range(&self.circle_ranges, s, self.shown.1)
    }

    /// The blocks' triangles of sublayer `s` (first, end) if it has some and the tile's blocks are in view
    pub(super) fn blocks_shown(&self, s: usize) -> Option<(u32, u32)> {
        shown_range(&self.block_ranges, s, self.shown.2)
    }

    /// Makes its group (2) again if the layer's uniforms changed (`generation`): its tables, the sublayers' feature
    /// uniforms (`slots`, a dynamic offset a sublayer), its line table
    pub(super) fn bind(&mut self, device: &wgpu::Device, shared: &Shared, slots: &wgpu::Buffer, generation: u64) {
        if self.group.as_ref().is_some_and(|(g, _)| *g == generation) {
            return;
        }

        let objects = shared.memory.objects();
        let [styles, values, mask, ramp] = self.features.tables().map(|t| objects.table(t));
        let table = self.line_table.create_view(&wgpu::TextureViewDescriptor::default());
        let view = |binding, view| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(view),
        };
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tile features"),
            layout: &shared.tile_features_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: slots,
                        offset: 0,
                        size: wgpu::BufferSize::new(
                            size_of::<crate::render::layers::features::FeatureUniforms>() as u64
                        ),
                    }),
                },
                view(1, styles),
                view(2, values),
                view(3, mask),
                view(4, ramp),
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&shared.linear),
                },
                view(6, &table),
            ],
        });

        self.group = Some((generation, group));
    }
}

/// A layer's tiles, by key: kept by handle (`draw::Store`, what the layer's draw list names), in the order of their
/// keys (the drawing's, the picking's numbers)
#[derive(Default)]
pub(super) struct Tiles {
    store: Store<Tile>,
    /// Their keys and handles, sorted by key: walked every pass, sublayer after sublayer, a few tens of them
    keys: Vec<(u32, Handle)>,
}

impl Tiles {
    /// Keeps `tile` as tile `key`, the one it replaces let go of
    pub(super) fn insert(&mut self, key: u32, tile: Tile) {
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
    pub(super) fn remove(&mut self, key: u32) -> Option<Tile> {
        let at = self.keys.binary_search_by_key(&key, |&(k, _)| k).ok()?;

        self.store.remove(self.keys.remove(at).1)
    }

    /// The tile `handle` names, if it still does
    pub(super) fn get(&self, handle: Handle) -> Option<&Tile> {
        self.store.get(handle)
    }

    /// Tile `key`, to change
    pub(super) fn get_mut(&mut self, key: u32) -> Option<&mut Tile> {
        let at = self.keys.binary_search_by_key(&key, |&(k, _)| k).ok()?;

        self.store.get_mut(self.keys[at].1)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// The tiles in the order of their keys, with their keys and handles
    pub(super) fn iter(&self) -> impl Iterator<Item = (u32, Handle, &Tile)> {
        self.keys
            .iter()
            .filter_map(|&(key, handle)| Some((key, handle, self.store.get(handle)?)))
    }

    /// The tiles in the order of their keys
    pub(super) fn values(&self) -> impl Iterator<Item = &Tile> {
        self.iter().map(|(_, _, tile)| tile)
    }

    /// Changes each tile, in the order of their keys
    pub(super) fn for_each_mut(&mut self, mut change: impl FnMut(&mut Tile)) {
        for &(_, handle) in &self.keys {
            if let Some(tile) = self.store.get_mut(handle) {
                change(tile);
            }
        }
    }

    /// The tiles to change, in no order
    pub(super) fn values_mut(&mut self) -> impl Iterator<Item = &mut Tile> {
        self.store.values_mut()
    }

    /// The handles of the tiles let go of given again: the layer's draw list is made again (`Store::release`)
    pub(super) fn release(&mut self) {
        self.store.release();
    }
}

/// The range of sublayer `s` among `ranges`, if it is not empty and `shown`
fn shown_range(ranges: &[(u32, u32)], s: usize, shown: bool) -> Option<(u32, u32)> {
    ranges.get(s).copied().filter(|&(first, end)| shown && end > first)
}

/// A serial for a new tile (`Tile::serial`)
pub(super) fn next_serial() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}
