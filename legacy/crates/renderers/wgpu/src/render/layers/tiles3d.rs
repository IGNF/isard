//! The 3D Tiles layer (`isard_layers::city::tiles3d::layer`) on wgpu, drawn from its lists by the renderer's walk like
//! every list; `bindings`: the JavaScript API

mod bindings;

use crate::layer::{Frame, Layer};
use isard_graphic_engine::renderer::compute::{DispatchList, Dispatched};
use isard_graphic_engine::renderer::draw::{DrawList, Resources};
use isard_layers::city::tiles3d::layer::Tiles3dLayer;
use isard_map::map::layer::Layer as MapLayer;
use wasm_bindgen::prelude::*;

impl Layer for Tiles3dLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        self.update(&frame.scene(), &frame.loading())
    }

    fn scene_dispatches(&self) -> Option<(&DispatchList, &dyn Dispatched)> {
        MapLayer::dispatches(self)
    }

    fn scene_draws(&self) -> Option<(&DrawList, &dyn Resources)> {
        MapLayer::list(self)
    }

    fn draws(&self) -> Option<(&DrawList, &dyn Resources)> {
        MapLayer::list(self)
    }
}

#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r"
/** Counters of a 3D Tiles layer */
export interface Tiles3dStats {
  /** Tiles drawn in the last frame */
  drawn: number;
  /** Meshes held on the GPU */
  loaded: number;
  /** Downloads of tiles in view */
  inFlight: number;
  /** Downloads of tiles just out of view (siblings of refined tiles), in the background */
  prefetching: number;
  /** GPU memory of the meshes, MB */
  gpuMb: number;
  /** Tiles known in the tree (external tilesets included once loaded) */
  tiles: number;
  /** Gaussian splats drawn in the last frame */
  splats: number;
}
";
