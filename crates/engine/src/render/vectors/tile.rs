//! A tile of a vector layer: its feature table, the GL objects of its fills, lines and blocks, and the prisms its
//! fills are drawn as in relief.

use crate::render::drape::Drape;
use crate::render::features::Features;
use crate::render::features::fills::Pick;
use crate::render::gl::bytes;
use geo::mesh::pieces::Grid;
use geo::mesh::shapes::{self, OwnedPolygons};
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

/// Metres a margin of the prisms adds, below and above what they must hold
const PRISM_MARGIN: f64 = 10.0;
/// Grid cells across a tile of the ground (`gl::GRID`)
const GROUND_CELLS: f64 = crate::render::gl::GRID as f64;

/// How far a chord `length` metres long sags under a sphere of `radius`
fn sag(length: f64, radius: f64) -> f64 {
    length * length / (8.0 * radius)
}

/// Bottom and top of the prisms of a tile `size` across (Mercator) in relief (metres, exaggerated as the ground is):
/// the ground's lowest and highest altitudes over it (`ground`, before exaggeration), the bottom lowered by how far the
/// ground's chords sag under the globe (the ground drawn at most one level coarser than the tile: 16 cells across
/// twice its size) and by its skirts (5 % of a tile of its size), the top raised by how far the fills' own chords sag
/// (cut at `shapes::SQUARE`); never past the body's whole range (`whole`), which holds any ground. Tight prisms are
/// what keeps the shadow volumes cheap: their walls cover the screen in a tilted view
pub(super) fn prism_heights(
    ground: (f32, f32),
    exaggeration: f32,
    size: f64,
    radius: f64,
    whole: (f64, f64),
) -> (f64, f64) {
    let e = f64::from(exaggeration);
    let (lo, hi) = (f64::from(ground.0) * e, f64::from(ground.1) * e);
    let (lo, hi) = (lo.min(hi), lo.max(hi));
    // Metres across the tile at the equator: no less anywhere else
    let metres = size * std::f64::consts::TAU * radius;
    let ground_chord = 2.0 * metres / GROUND_CELLS * std::f64::consts::SQRT_2;
    let fill_chord = metres.min(shapes::SQUARE * std::f64::consts::TAU * radius) * std::f64::consts::SQRT_2;
    let bottom = lo - sag(ground_chord, radius) - 0.05 * metres - PRISM_MARGIN;
    let top = hi + sag(fill_chord, radius) + PRISM_MARGIN;

    (bottom.max(whole.0).min(lo), top.min(whole.1).max(hi))
}

/// Per sublayer, its features (first, end) from the sublayer of each feature (those of a sublayer come together, after
/// the sublayer before's); a sublayer with none: (0, 0)
pub(super) fn feature_ranges(sublayer: &[u16]) -> Vec<(u32, u32)> {
    let count = sublayer.iter().map(|&s| usize::from(s) + 1).max().unwrap_or(0);
    let mut ranges = vec![(u32::MAX, 0); count];

    for (f, &s) in sublayer.iter().enumerate() {
        let r = &mut ranges[usize::from(s)];

        *r = (r.0.min(f as u32), r.1.max(f as u32 + 1));
    }

    ranges.into_iter().map(|r| if r.1 > 0 { r } else { (0, 0) }).collect()
}

/// Pairs of numbers read as `N` ranges (first, end) each: the ranges of each sublayer as the page sends them (`install`
/// clamps them to what they index)
pub(super) fn ranges<const N: usize>(numbers: &[u32]) -> Vec<[(u32, u32); N]> {
    numbers
        .chunks_exact(2 * N)
        .map(|c| std::array::from_fn(|k| (c[2 * k], c[2 * k + 1])))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prisms_hold_the_ground_of_their_tile_and_no_more() {
        let radius = geo::body::geodesy::Body::EARTH.radius;
        let whole = (-3250.0, 9400.0);
        // A tile of level 14 over Paris: 30 to 130 m
        let (bottom, top) = prism_heights((30.0, 130.0), 1.0, 1.0 / 16384.0, radius, whole);

        assert!(bottom < 30.0 && bottom > -200.0, "{bottom}");
        assert!(top > 130.0 && top < 150.0, "{top}");
        // Exaggerated as the ground is
        let (b2, t2) = prism_heights((30.0, 130.0), 2.0, 1.0 / 16384.0, radius, whole);

        assert!(b2 < 60.0 && t2 > 260.0);
        // A tile of level 3: the ground's chords sag past the body's whole range, held to it; the fills' chords cut at
        // `shapes::SQUARE` sag some 4 km
        let (b3, t3) = prism_heights((0.0, 100.0), 1.0, 1.0 / 8.0, radius, whole);

        assert_eq!(b3, -3250.0);
        assert!(t3 > 3000.0 && t3 < 5000.0, "{t3}");
    }

    #[test]
    fn each_sublayer_has_its_features() {
        // Sublayer 0: two features, 1: none, 2: three
        assert_eq!(feature_ranges(&[0, 0, 2, 2, 2]), [(0, 2), (0, 0), (2, 5)]);
        assert_eq!(feature_ranges(&[]), []);
    }
}
