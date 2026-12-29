//! A tile of a vector layer: its feature tables, the buffers of its fills, lines, circles and blocks, its anchor
//! (group 1) and its group (2: its tables, its sublayers' feature uniforms)

use crate::vector_tiles::mesh as vector_tiles;
use glam::DVec2;
use isard_graphic_engine::renderer::feature_tables::FeatureTables;
use isard_graphic_engine::renderer::overlay::Overlay;
use isard_graphic_engine::renderer::tiles::UploadedTile;
use isard_graphic_engine::renderer::tiles::{DrawnTile, SLOT};
use isard_graphic_engine::scene::pieces::Grid;
use isard_graphic_engine::scene::shapes;
use isard_graphic_engine::scene::shapes::OwnedPolygons;
use isard_rhi::memory::Group;
use isard_rhi::memory::{Buffer, Gpu};
use std::ops::Range;

/// A tile: its feature tables, its fills (triangles of each sublayer), its lines (pieces
/// of each sublayer), its blocks (triangles of each raised sublayer), its points
pub struct Tile {
    /// Its features' tables (styles, values, visibility, ramp)
    pub features: FeatureTables,
    /// Per sublayer: its features (first, end)
    pub(crate) feature_ranges: Vec<(u32, u32)>,
    /// One square over the tile's extent: whether it is in view
    pub grid: Grid,
    /// Its anchor and its drape over the relief (group 1), its prisms' heights with them
    pub overlay: Overlay,
    /// Its anchor in a page of the ground, where its fills and lines are drawn over the relief (`VectorLayer::pages`)
    pub page_overlay: Overlay,
    /// Its buffers on the GPU, each sublayer's range of them, its anchor's point (the middle of its extent)
    pub uploaded: UploadedTile,
    /// Its polygons, for the picking on the CPU
    pub polygons: OwnedPolygons,
    /// Each polygon's bounds and rings, for the picking on the CPU (`VectorLayer::pick_fill`)
    pub picks: Vec<isard_graphic_engine::scene::shapes::Pick>,
    /// Per feature: the zooms it is drawn at (its style's `zoom_range`: from included to excluded, every zoom when the
    /// second is not past the first), for the picking on the CPU; empty until its styles are set
    pub zoom_ranges: Vec<[f32; 2]>,
    /// Per sublayer: its polygons
    pub(crate) fill_parts: Vec<Range<usize>>,
    /// The ground's lowest and highest altitudes over the tile, and the relief's generation they were read at
    pub ground: Option<(u64, (f32, f32))>,
    /// Bottom and top of its prisms in relief (metres, exaggerated)
    pub heights: (f64, f64),
    /// In view this frame: its fills, its lines, its blocks
    pub shown: (bool, bool, bool),
    /// Tells this tile from one cut again in its place: a page of the ground it is drawn into is drawn again
    pub serial: u64,
    /// What tells its features apart for the picking: its source tile's bytes, its source layers, each feature's
    /// layer and index there (`VectorTileLoading`, as it installs the tile); None until given
    pub features_read: Option<crate::vector_tiles::pick::TileFeatures>,
    /// The last frame that drew it: the map's memory budget lets go of the tiles drawn the least recently first
    pub drawn_in: u64,
}

impl Tile {
    /// The tile of `uploaded`, its buffers on the GPU, with what its holder keeps of it: its features' tables (by
    /// `feature_sublayer`, each feature's sublayer), its polygons (`fills`, for the picking),
    /// its anchor over its `extent`
    ///
    /// # Errors
    ///
    /// Its features' tables past the GPU's largest table
    pub fn new(
        gpu: &dyn Gpu,
        uploaded: UploadedTile,
        (fills, feature_sublayer): (&vector_tiles::TileFills, &[u16]),
        extent: (DVec2, DVec2),
    ) -> Result<Self, String> {
        let polygon_count = fills.polygons.polygon_start.len().saturating_sub(1);

        Ok(Self {
            features: FeatureTables::new(gpu, feature_sublayer.len(), super::LAYOUT)?,
            feature_ranges: super::feature_ranges(feature_sublayer),
            grid: super::tile_grid(extent.0, extent.1),
            overlay: Overlay::new(gpu),
            page_overlay: Overlay::new(gpu),
            uploaded,
            polygons: OwnedPolygons::new(&fills.polygons),
            picks: shapes::picks_of(&fills.polygons, fills.feature),
            zoom_ranges: Vec::new(),
            fill_parts: vector_tiles::parts(fills.start, polygon_count),
            ground: None,
            heights: (0.0, 0.0),
            shown: (false, false, false),
            serial: next_serial(),
            features_read: None,
            drawn_in: 0,
        })
    }

    /// Whether feature `feature` is drawn at `zoom`, by its own zooms (as the shaders test them)
    #[must_use]
    pub fn draws_at(&self, feature: u32, zoom: f64) -> bool {
        self.zoom_ranges
            .get(feature as usize)
            .is_none_or(|&range| in_zooms(range, zoom))
    }

    /// GPU memory of its buffers and tables (bytes): what the map's budget counts
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.uploaded.bytes() + self.features.bytes()
    }

    /// Whether a feature of sublayer `s` has a translucent color, at either end of the tile's zooms
    #[must_use]
    pub fn translucent(&self, s: usize) -> bool {
        self.feature_ranges
            .get(s)
            .is_some_and(|&r| self.features.zoom_colors_translucent_in(r))
    }

    /// This tile, the content of `node`, as its layer's draw list reads it
    #[must_use]
    pub fn drawn(&self, node: u32) -> DrawnTile<'_> {
        DrawnTile {
            node,
            uploaded: &self.uploaded,
            shown: self.shown,
            within: None,
        }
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

/// Whether `zoom` is in a feature's zooms (`Tile::zoom_ranges`)
fn in_zooms([from, to]: [f32; 2], zoom: f64) -> bool {
    to <= from || (f64::from(from) <= zoom && zoom < f64::from(to))
}

/// A serial for a new tile (`Tile::serial`)
pub(crate) fn next_serial() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_feature_is_picked_at_the_zooms_it_is_drawn_at() {
        // From zoom 16 on, then at every zoom (the ranges `TileStyles` documents)
        assert!(!in_zooms([16.0, 99.0], 14.0));
        assert!(in_zooms([16.0, 99.0], 16.0));
        assert!(!in_zooms([0.0, 12.0], 12.0));
        assert!(in_zooms([0.0, 0.0], 3.0));
    }
}
