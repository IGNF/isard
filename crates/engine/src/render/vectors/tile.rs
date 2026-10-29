//! A tile of a vector layer: its feature table, the GL objects of its fills, lines and blocks, and the prisms its
//! fills are drawn as in relief.

use crate::render::drape::Drape;
use crate::render::features::Features;
use crate::render::features::fills::Pick;
use crate::render::gl::bytes;
use geo::mesh::pieces::Grid;
use geo::mesh::shapes::OwnedPolygons;
use geo::mesh::vector_tiles;
use glam::DVec2;
use glow::HasContext;
use std::ops::Range;

/// A tile: its feature table, its fills (triangles of each sublayer, the prism's once in relief), its lines (pieces
/// of each sublayer), its blocks (triangles of each raised sublayer), their GL objects
pub(super) struct Tile {
    pub(super) features: Features,
    /// Per sublayer: its features (first, end)
    pub(super) feature_ranges: Vec<(u32, u32)>,
    pub(super) origin: DVec2,
    /// One square over the tile's extent: whether it is in view
    pub(super) grid: Grid,
    pub(super) fill_vao: glow::VertexArray,
    pub(super) fill_vertices: glow::Buffer,
    pub(super) fill_indices: glow::Buffer,
    pub(super) polygons: OwnedPolygons,
    /// Feature of each polygon, and the polygons of each sublayer
    pub(super) polygon_feature: Vec<u32>,
    pub(super) fill_parts: Vec<Range<usize>>,
    /// Per sublayer: its top cap, then the rest of its prism (indices)
    pub(super) fill_ranges: Vec<[(u32, u32); 2]>,
    pub(super) picks: Vec<Pick>,
    pub(super) prism: bool,
    pub(super) line_vao: glow::VertexArray,
    pub(super) line_buffer: glow::Buffer,
    pub(super) line_table: glow::Texture,
    /// Per sublayer: its pieces
    pub(super) line_ranges: Vec<(u32, u32)>,
    pub(super) block_vao: glow::VertexArray,
    pub(super) block_vertices: glow::Buffer,
    pub(super) block_indices: glow::Buffer,
    /// Per sublayer: its blocks' triangles (none while its blocks are still uploading: `pending`)
    pub(super) block_ranges: Vec<(u32, u32)>,
    /// The blocks of a large tile still to upload, over several frames (`VectorLayer::upload`)
    pub(super) pending: Option<PendingBlocks>,
    /// Its points (`circles::Point`), drawn as the circle sublayers' circles; per sublayer, its points (first, end)
    pub(super) circle_vao: glow::VertexArray,
    pub(super) circle_buffer: glow::Buffer,
    pub(super) circle_ranges: Vec<(u32, u32)>,
    /// Per sublayer: whether it is raised (its polygons are blocks, not fills)
    pub(super) raised: Vec<u8>,
    pub(super) drape: Drape,
    /// The ground's lowest and highest altitudes over the tile, and the relief's generation they were read at
    pub(super) ground: Option<(u64, (f32, f32))>,
    /// Bottom and top of its prisms in relief (metres, exaggerated)
    pub(super) heights: (f64, f64),
    /// In view in the last frame: its fills, its lines, its blocks
    pub(super) shown: (bool, bool, bool),
}

/// A tile's blocks partly uploaded: their bytes, how many are uploaded, and the ranges drawn once they all are
pub(super) struct PendingBlocks {
    pub(super) bytes: Vec<u8>,
    pub(super) done: usize,
    pub(super) ranges: Vec<(u32, u32)>,
}

impl Tile {
    pub(super) fn delete(&self, gl: &glow::Context) {
        // SAFETY: objects owned by this tile, not used afterwards
        unsafe {
            gl.delete_vertex_array(self.fill_vao);
            gl.delete_buffer(self.fill_vertices);
            gl.delete_buffer(self.fill_indices);
            gl.delete_vertex_array(self.line_vao);
            gl.delete_buffer(self.line_buffer);
            gl.delete_texture(self.line_table);
            gl.delete_vertex_array(self.block_vao);
            gl.delete_buffer(self.block_vertices);
            gl.delete_buffer(self.block_indices);
            gl.delete_vertex_array(self.circle_vao);
            gl.delete_buffer(self.circle_buffer);
        }
        self.features.delete(gl);
        self.drape.delete(gl);
    }

    /// Uploads the fills' vertices (as bytes) and triangles
    pub(super) fn upload_fills(&self, gl: &glow::Context, vertices: &[u8], indices: &[u32]) {
        // SAFETY: uploads into buffers owned by this tile
        unsafe {
            gl.bind_vertex_array(Some(self.fill_vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.fill_vertices));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, vertices, glow::STATIC_DRAW);
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(self.fill_indices));
            gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, bytes(indices), glow::STATIC_DRAW);
            gl.bind_vertex_array(None);
        }
    }

    /// Triangulates the polygons again with their prisms (a tile made flat, drawn in relief) and uploads them
    pub(super) fn build_prisms(&mut self, gl: &glow::Context) {
        let polygons = self.polygons.as_polygons();
        let (vertices, indices, ranges) =
            vector_tiles::fill_mesh(&polygons, &self.polygon_feature, &self.fill_parts, &self.raised, true);

        self.upload_fills(gl, bytes(&vertices), &indices);
        self.fill_ranges = ranges;
        self.prism = true;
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
}
