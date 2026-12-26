//! What the feature layers (lines, circles, fills) share: the style of each feature in tables, read by their shaders,
//! so that restyling, recoloring or filtering thousands of features is one texture write and never touches the
//! geometry (`isard_graphic_engine::renderer::feature_tables` says what the tables hold).
//!
//! - The styles: the RGBA32F texels of each feature's style its layer needs (`Layout`).
//! - A value per feature (R32F), turned into a color by the layer's ramp when it has one; from `NO_VALUE` up (or NaN)
//!   the feature keeps its own color.
//! - A visibility mask (R8): the filter.
//!
//! Layer-wide, in a uniform: an opacity given as zoom stops, the zoom, the ramp's range.
//!
//! The three layers, one submodule each:
//! - `lines`: polylines with round caps and joins, dashes (rivers, outlines, routes);
//! - `circles`: points drawn as discs with a stroke (gauges, stations);
//! - `fills`: polygons, holes included, lying on the relief as shadow volumes.

mod bindings;
pub mod circles;
pub mod fills;
pub mod lines;
pub mod volumes;

use crate::engine::Engine;
pub use isard_graphic_engine::renderer::feature_tables::FeatureTables;
use isard_layers::feature_layers::tables::with_features;
use isard_rhi::memory::Gpu;

impl Engine {
    /// Runs `f` on the feature tables of a line, circle or fill layer, or of the batch `key` of an extrusion layer or of
    /// the tile `key` of a vector tile layer (all its batches or tiles without a key)
    fn with_features(&mut self, id: u32, key: Option<u32>, mut f: impl FnMut(&mut FeatureTables, &dyn Gpu)) {
        let shared = self.shared.clone();
        let gpu: &dyn Gpu = &*shared.memory;

        with_features(&mut self.map_view.layered.map.layers, id, key, |features| {
            f(features, gpu);
        });
    }
}
