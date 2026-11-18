//! A raster layer draped on a 3D layer's faces (3D Tiles, extrusions, a vector tiles layer's buildings, models), as
//! Cesium's imagery on 3D Tiles: each point of a face takes the raster's color where it stands, its longitude and
//! latitude whatever its height. The 3D layer reads the raster's pool through page tables of its own (`overlay::Drape`:
//! one a 3D tile, one an extrusion batch, a vector tile or a model layer, `Overlay::prepare_draped`), at the raster's
//! finest level over their extent.

use crate::engine::Engine;
use crate::render::layers::extrusions::ExtrusionLayer;
#[cfg(target_arch = "wasm32")]
use crate::render::layers::models::ModelLayer;
use crate::render::layers::raster::RasterSource;
#[cfg(target_arch = "wasm32")]
use crate::render::layers::tiles3d::Tiles3dLayer;
use crate::render::layers::vectors::VectorLayer;
use wasm_bindgen::prelude::*;

/// A raster layer draped on a 3D layer
#[derive(Clone, Copy)]
pub struct DrapeStyle {
    /// The raster layer's id
    pub raster: u32,
    /// On all the faces, not only those looking up (the roofs)
    pub all_faces: bool,
    /// 0 to 1, times the raster layer's
    pub opacity: f32,
}

impl DrapeStyle {
    /// Its opacity (times the raster layer's and the 3D layer's `opacity`) and its saturation, as `draped_color`
    /// takes them
    #[must_use]
    pub fn strength(self, source: &RasterSource, opacity: f32) -> [f32; 2] {
        [
            self.opacity * opacity * source.options.opacity,
            source.options.saturation,
        ]
    }
}

/// WGSL of `draped_color`, reading the shader's bindings `page` (the page table), `pool` (the raster's tiles) and
/// `sampler`
#[must_use]
pub fn wgsl(page: &str, pool: &str, sampler: &str) -> String {
    include_str!("draped.wgsl")
        .replace("DRAPED_PAGE", page)
        .replace("DRAPED_POOL", pool)
        .replace("DRAPED_SAMPLER", sampler)
}

#[wasm_bindgen]
impl Engine {
    /// A raster layer draped on the roofs, or all the faces, of a 3D Tiles layer, an extrusion layer, a vector tiles
    /// layer's buildings or a model layer (`raster` undefined: none)
    #[wasm_bindgen(js_name = setDrape)]
    pub fn set_drape(&mut self, id: u32, raster: Option<u32>, all_faces: bool, opacity: f32) {
        let drape = raster.map(|raster| DrapeStyle {
            raster,
            all_faces,
            opacity: opacity.clamp(0.0, 1.0),
        });

        if let Some(layer) = self.layer_mut::<ExtrusionLayer>(id) {
            layer.drape = drape;
        } else if let Some(layer) = self.layer_mut::<VectorLayer>(id) {
            layer.drape = drape;
        }
        // The layers whose tiles the page's workers load
        #[cfg(target_arch = "wasm32")]
        if let Some(layer) = self.layer_mut::<Tiles3dLayer>(id) {
            layer.drape = drape;
        } else if let Some(layer) = self.layer_mut::<ModelLayer>(id) {
            layer.drape = drape;
        }
    }
}
