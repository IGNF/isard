//! The order of a tile's Gaussian splats: back to front along the view direction, so that they blend over each other.
//! Sorted again only when the view turns by more than a degree (a move along the same direction keeps their order).
//! On WebGPU, on the GPU (`sort.wgsl`: a counting sort of their depths, a single file's millions too); on the WebGL2
//! fallback, in a decoding worker (`TileLoaderLike.sortSplats`: the same `tiles3d::vertices::sort_splats`, each
//! tile's centers sent once and kept there), its order written to the tile's buffer as it comes back a frame or two
//! later, the order before it drawn meanwhile; without a worker pool, on this thread, `BUDGET` splats a frame at most,
//! the nearest tiles first, the others the frames after.
//!
//! On WebGPU and natively, the scene's (`isard_scene::city::splats`): a compute pass before the frame's sorts the tiles
//! the view turned from, then projects each splat once in the order drawn (`kernels`), into a buffer its quad's corners
//! read as an instance; the WebGL2 fallback, without compute, projects it at each corner. Here the fallback's sort; the
//! splats drawn off the frame, hidden by the scene's depth, then laid over it are the scene's (`SplatsInto::Alone`).

#[cfg(target_arch = "wasm32")]
use super::fetch::js_get;
use super::gpu::GpuSplats;
#[cfg(target_arch = "wasm32")]
use std::cell::Cell;
#[cfg(target_arch = "wasm32")]
use std::cell::RefCell;
#[cfg(target_arch = "wasm32")]
use std::collections::HashMap;
#[cfg(target_arch = "wasm32")]
use std::rc::Rc;
use tiles3d::vertices::{SplatSorting, sort_splats};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::{JsCast, JsValue};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_futures::JsFuture;

/// The splats are projected by a compute pass (WebGPU), else at each corner of their quads (the WebGL2 fallback)
pub const PROJECTED: bool = !cfg!(feature = "webgl");

/// Splats sorted a frame at most (a tile at least), on this thread
pub const BUDGET: usize = 500_000;

#[cfg(target_arch = "wasm32")]
thread_local! {
    /// The next key of a tile's splats in the workers
    static NEXT_KEY: Cell<u32> = const { Cell::new(1) };
}

/// The orders the workers sent back, by the key of their splats: the order (None: the worker had not their centers, or
/// failed) and the direction it was sorted for
#[cfg(target_arch = "wasm32")]
pub type SortInbox = Rc<RefCell<HashMap<u32, (Option<Vec<u32>>, [f32; 3])>>>;

/// A tile's splats sorted in a decoding worker: the pool, their key there, whether the worker holds their centers and
/// whether an order is on its way. Dropped with them: the worker forgets their centers, an order on its way is left
#[cfg(target_arch = "wasm32")]
pub struct WorkerSort {
    loader: JsValue,
    key: u32,
    sent: bool,
    waiting: bool,
    inbox: SortInbox,
}

#[cfg(target_arch = "wasm32")]
impl WorkerSort {
    /// Sorted in the workers of `loader` when it sorts (`sortSplats`); None otherwise
    pub fn new(loader: &JsValue, inbox: &SortInbox) -> Option<Self> {
        js_get(loader, "sortSplats").is_function().then(|| Self {
            loader: loader.clone(),
            key: NEXT_KEY.replace(NEXT_KEY.get().wrapping_add(1)),
            sent: false,
            waiting: false,
            inbox: inbox.clone(),
        })
    }
}

#[cfg(target_arch = "wasm32")]
impl Drop for WorkerSort {
    fn drop(&mut self) {
        self.inbox.borrow_mut().remove(&self.key);
        if self.sent
            && let Ok(forget) = js_get(&self.loader, "forgetSplats").dyn_into::<js_sys::Function>()
        {
            let _ = forget.call1(&self.loader, &JsValue::from(self.key));
        }
    }
}

/// Asks the workers for a tile's order for `direction`, unless one is on its way: its centers sent the first time
/// (and again after the worker lost them); `redraw` once it is back
#[cfg(target_arch = "wasm32")]
pub fn sort_in_worker(splats: &mut GpuSplats, direction: [f32; 3], redraw: &Rc<dyn Fn()>) {
    let Some(worker) = &mut splats.worker else {
        return;
    };

    if worker.waiting {
        return;
    }

    let Ok(sort) = js_get(&worker.loader, "sortSplats").dyn_into::<js_sys::Function>() else {
        return;
    };
    let centers = if worker.sent {
        JsValue::UNDEFINED
    } else {
        js_sys::Float32Array::from(bytemuck::cast_slice::<[f32; 3], f32>(&splats.centers)).into()
    };
    let Ok(promise) = sort
        .call3(
            &worker.loader,
            &JsValue::from(worker.key),
            &centers,
            &js_sys::Float32Array::from(&direction[..]),
        )
        .and_then(JsCast::dyn_into::<js_sys::Promise>)
    else {
        return;
    };
    let (key, inbox, redraw) = (worker.key, worker.inbox.clone(), redraw.clone());

    (worker.sent, worker.waiting) = (true, true);
    wasm_bindgen_futures::spawn_local(async move {
        let order = JsFuture::from(promise)
            .await
            .ok()
            .and_then(|order| order.dyn_into::<js_sys::Uint32Array>().ok())
            .map(|order| order.to_vec());

        inbox.borrow_mut().insert(key, (order, direction));
        redraw();
    });
}

/// Writes the order the workers sent back for a tile's splats, if one came; one that did not (the worker without
/// their centers) asked for again with them
#[cfg(target_arch = "wasm32")]
pub fn receive(splats: &mut GpuSplats, queue: &wgpu::Queue) {
    let Some(worker) = &mut splats.worker else {
        return;
    };
    let Some((order, direction)) = worker.inbox.borrow_mut().remove(&worker.key) else {
        return;
    };

    worker.waiting = false;
    match order {
        Some(order) if order.len() == splats.count as usize => {
            queue.write_buffer(&splats.order, 0, bytemuck::cast_slice(&order));
            splats.sorted_for = Some(direction);
        }
        _ => worker.sent = false,
    }
}

/// Whether a tile's splats were sorted for a view turned from `direction` (the scene's rule: `splats::turned`)
pub fn turned(splats: &GpuSplats, direction: [f32; 3]) -> bool {
    isard_scene::city::splats::turned(splats.sorted_for, direction)
}

/// Sorts a tile's splats for `direction`, writing their order to its buffer
pub fn resort(
    splats: &mut GpuSplats,
    direction: [f32; 3],
    queue: &wgpu::Queue,
    scratch: &mut (Vec<u32>, SplatSorting),
) {
    let (order, sorting) = scratch;

    sort_splats(&splats.centers, direction, order, sorting);
    queue.write_buffer(&splats.order, 0, bytemuck::cast_slice(order));
    splats.sorted_for = Some(direction);
}
