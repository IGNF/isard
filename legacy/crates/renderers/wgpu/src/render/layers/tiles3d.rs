//! The 3D Tiles layer (`isard_layers::city::tiles3d::layer`) on wgpu, drawn from its lists by the renderer's walk like
//! every list; `bindings`: the JavaScript API

mod bindings;

use wasm_bindgen::prelude::*;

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
