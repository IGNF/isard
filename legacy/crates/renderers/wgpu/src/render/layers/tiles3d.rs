//! 3D Tiles layer on wgpu: the engine's (`isard_engine::tiles3d`: the tileset loaded, its tiles selected, requested,
//! uploaded, kept within the budgets, their draws listed by the scene), drawn here.
//!
//! - `backend`: wgpu's part in the loading (the browser's bitmaps); `gpu`: the browser's uploads
//! - `draw`: the frame's draws, listed by the scene (`isard_scene::city::tiles3d`); `kernels`: the splats' sort and
//!   projection; `materials`: the meshes' and points' pipelines; `tiles3d.wgsl`: their shaders
//! - `bindings`: the JavaScript API

mod backend;
mod bindings;
pub mod draw;
pub(crate) mod gpu;
pub mod kernels;
pub mod materials;

use crate::layer::{Frame, Layer};
use backend::WgpuTiles;
use draw::Pipelines;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

pub(crate) use isard_engine::tiles3d::Images;
#[cfg(target_arch = "wasm32")]
pub use isard_engine::tiles3d::fetch;
pub use isard_engine::tiles3d::next_request;
#[cfg(not(target_arch = "wasm32"))]
pub use isard_engine::tiles3d::{FeatureColors, Tiles3dStats};

/// The engine's 3D Tiles layer with wgpu's part
pub type Tiles = isard_engine::tiles3d::Tiles3dLayer<WgpuTiles>;

/// A 3D Tiles layer drawn by wgpu: the engine's (`Tiles`, its settings read and set through it)
pub struct Tiles3dLayer {
    tiles: Tiles,
}

impl std::ops::Deref for Tiles3dLayer {
    type Target = Tiles;

    fn deref(&self) -> &Tiles {
        &self.tiles
    }
}

impl std::ops::DerefMut for Tiles3dLayer {
    fn deref_mut(&mut self) -> &mut Tiles {
        &mut self.tiles
    }
}

impl Tiles3dLayer {
    /// Starts fetching the root tileset `url`; `loader` decodes in workers if any, `redraw` is called when something
    /// arrives
    pub fn new(
        (device, queue, shared): (&wgpu::Device, &wgpu::Queue, &crate::render::Shared),
        url: String,
        max_error: f64,
        #[cfg(target_arch = "wasm32")] loader: Option<JsValue>,
        redraw: &Rc<dyn Fn()>,
    ) -> Self {
        let backend = WgpuTiles::new(device, queue, Pipelines::of(device, queue, shared));

        Self {
            tiles: Tiles::new(
                backend,
                url,
                max_error,
                #[cfg(target_arch = "wasm32")]
                loader,
                redraw,
            ),
        }
    }
}

isard_engine::delegate_state!(Tiles3dLayer, tiles);

impl Layer for Tiles3dLayer {
    /// Receives and uploads, selects, loads, prepares the draws (the engine's); true while tiles are loading
    fn prepare(&mut self, frame: &Frame) -> bool {
        let scene = frame.scene();
        let tiles = isard_engine::tiles3d::Tiles3dFrame {
            scene: &scene,
            number: frame.number,
            moving: frame.moving,
            flight: frame.flight,
            loading: frame.loading,
            memory: frame.memory,
            tiles_cache: frame.tiles_cache,
        };

        self.tiles.prepare(&tiles, &frame.shared.memory)
    }

    /// Its splats' sort and projection (the scene's dispatches)
    fn scene_dispatches(
        &self,
    ) -> Option<(
        &isard_graphic_engine::renderer::compute::DispatchList,
        &dyn isard_graphic_engine::renderer::compute::Dispatched,
    )> {
        Some((self.tiles.draws.scene.dispatches(), self))
    }

    /// Its list in the frame graph, its splats' target off the frame and laid over it among its draws
    fn scene_draws(
        &self,
    ) -> Option<(
        &isard_graphic_engine::renderer::draw::DrawList,
        &dyn isard_graphic_engine::renderer::draw::Resources,
    )> {
        Some((self.tiles.draws.scene.list(), self))
    }

    fn draws(
        &self,
    ) -> Option<(
        &isard_graphic_engine::renderer::draw::DrawList,
        &dyn crate::render::draw::Resources,
    )> {
        Some(self.listed())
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
  /** Memory of the tiles kept on the CPU as decoded, uploaded again from there once unloaded from the GPU
   * (`GeoMapOptions.tilesCache`), MB */
  cachedMb: number;
  /** Tiles known in the tree (external tilesets included once loaded) */
  tiles: number;
  /** Gaussian splats drawn in the last frame */
  splats: number;
}
";
