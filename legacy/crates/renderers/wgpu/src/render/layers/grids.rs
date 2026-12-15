//! A model's file read into grids for the page (`map.readGrids`, generated from `isard_layers::fields::api`): its task
//! (`isard_layers::fields::task`) run on the page's decoding workers through the `Tasks` port, its words read back
//! here into the page's grids, which resolve the promise `readGrids` gave.

use crate::engine::Engine;
use isard_data::grids::Grid;
use isard_layers::fields::task::{self, GridsTask};
use isard_system::{HostedTasks, Output, next_task_id};
use js_sys::{Array, Float32Array, Function, Object, Promise, Reflect, Uint8Array};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r"
/** The page's side of the grid module's tasks, the files of grids' (`setGridTasks`) and the street wind's
 * (`setStreetWindTasks`): its decoding workers, or the page itself */
export interface FieldTaskHost {
  /** Runs task `request` (`input`: `GridsTask::to_bytes` or `StreetWindTask::to_bytes`, a view of the engine's memory
   * valid during the call only: copied to be kept or posted): its words given back by `gridsArrived` or
   * `streetWindArrived`, a failure by `gridsFailed` or `streetWindFailed` */
  start(request: number, input: Uint8Array<ArrayBuffer>): void;
  /** Task `request` is no longer wanted: aborted, nothing given back */
  cancel(request: number): void;
}
";

#[wasm_bindgen]
extern "C" {
    /// The page's side of the grid module's tasks (`setGridTasks`, `setStreetWindTasks`): its decoding workers
    pub type FieldTaskHost;

    /// Runs task `request` on a decoding worker
    #[wasm_bindgen(method)]
    fn start(this: &FieldTaskHost, request: u32, input: &[u8]);

    /// Task `request` is no longer wanted: aborted
    #[wasm_bindgen(method)]
    fn cancel(this: &FieldTaskHost, request: u32);
}

/// `Tasks` on the page's decoding workers, each task's result given back through the page's own call (`gridsArrived`,
/// `gridsFailed`, `streetWindArrived`, `streetWindFailed`)
pub(crate) struct PageFieldTasks(pub(crate) FieldTaskHost);

impl isard_system::Tasks for PageFieldTasks {
    fn broadcast(&mut self, _version: u32, _state: &[u8]) {}

    fn start(&mut self, task: isard_system::Task) {
        self.0.start(task.id, &task.input);
    }

    fn cancel(&mut self, id: u32) {
        self.0.cancel(id);
    }

    fn forget(&mut self, _id: u32) {}

    fn finished(&mut self) -> Vec<(u32, Output)> {
        Vec::new()
    }
}

/// The files being read into grids: their tasks, and the promise each resolves
#[derive(Default)]
pub(crate) struct GridReads {
    tasks: HostedTasks,
    /// Each task's `resolve` and `reject`
    waiting: HashMap<u32, (Function, Function)>,
}

#[wasm_bindgen]
impl Engine {
    /// Where the grids' files are read: the page's decoding workers (or the page itself without them), through `host`
    #[wasm_bindgen(js_name = setGridTasks)]
    pub fn set_grid_tasks(&mut self, host: FieldTaskHost) {
        self.grid_reads
            .borrow_mut()
            .tasks
            .set_host(Box::new(PageFieldTasks(host)));
    }

    /// The grids of a GRIB2 or classic NetCDF file (`source`: its URL, against the page, or its bytes), read on a
    /// decoding worker; `options.signal` aborts it
    #[wasm_bindgen(js_name = readGrids, unchecked_return_type = "Promise<Grid[]>")]
    pub fn read_grids(&mut self, source: &JsValue, options: &JsValue) -> Promise {
        let input = if source.is_instance_of::<js_sys::ArrayBuffer>() || source.is_instance_of::<Uint8Array>() {
            GridsTask::Bytes(Uint8Array::new(source).to_vec())
        } else {
            // A string, or a `URL`
            let url = source
                .as_string()
                .or_else(|| Reflect::get(source, &"href".into()).ok()?.as_string())
                .unwrap_or_default();

            GridsTask::Url(against_page(&url))
        };
        let id = next_task_id();
        let signal = Reflect::get(options, &"signal".into()).unwrap_or(JsValue::UNDEFINED);
        let mut waiting = None;
        let promise = Promise::new(&mut |resolve, reject| waiting = Some((resolve, reject)));

        if signal.is_truthy() && Reflect::get(&signal, &"aborted".into()).is_ok_and(|a| a.is_truthy()) {
            if let Some((_, reject)) = waiting {
                let _ = reject.call1(
                    &JsValue::NULL,
                    &Reflect::get(&signal, &"reason".into()).unwrap_or_default(),
                );
            }
            return promise;
        }
        let mut reads = self.grid_reads.borrow_mut();

        if let Err(error) = reads.tasks.start(input.task(id)) {
            if let Some((_, reject)) = waiting {
                let _ = reject.call1(&JsValue::NULL, &js_sys::Error::new(&format!("isard: {error}")));
            }
            return promise;
        }
        if let Some(waiting) = waiting {
            reads.waiting.insert(id, waiting);
        }
        drop(reads);
        if let Some(signal) = signal.dyn_ref::<web_sys::AbortSignal>() {
            abort_with(&self.grid_reads, id, signal);
        }

        promise
    }

    /// Task `request` of `readGrids` finished (`FieldTaskHost.start`): its words (`fields::task::to_words`)
    #[wasm_bindgen(js_name = gridsArrived)]
    pub fn grids_arrived(&mut self, request: u32, words: Box<[u64]>) {
        self.grid_reads.borrow_mut().settle(request, Ok(words));
    }

    /// Task `request` of `readGrids` failed (`FieldTaskHost.start`): its promise rejects
    #[wasm_bindgen(js_name = gridsFailed)]
    pub fn grids_failed(&mut self, request: u32, error: String) {
        self.grid_reads.borrow_mut().settle(request, Err(error));
    }
}

impl GridReads {
    /// The promise of task `id` resolved with its grids (`output`), or rejected
    fn settle(&mut self, id: u32, output: Output) {
        self.tasks.arrived(id, output);

        let (Some(output), Some((resolve, reject))) = (self.tasks.take(id), self.waiting.remove(&id)) else {
            return;
        };
        let _ = match output.and_then(|words| task::grids_from_words(&words)) {
            Ok(grids) => resolve.call1(&JsValue::NULL, &grids.iter().map(grid_to_page).collect::<Array>()),
            Err(error) => reject.call1(&JsValue::NULL, &js_sys::Error::new(&format!("isard: {error}"))),
        };
    }
}

/// Task `id` cancelled when `signal` aborts, its promise rejected with the signal's reason
fn abort_with(reads: &Rc<RefCell<GridReads>>, id: u32, signal: &web_sys::AbortSignal) {
    let reads = Rc::downgrade(reads);
    let aborted = signal.clone();
    let abort = Closure::once_into_js(move || {
        let Some(reads) = reads.upgrade() else { return };
        let mut reads = reads.borrow_mut();

        reads.tasks.cancel(id);
        if let Some((_, reject)) = reads.waiting.remove(&id) {
            let _ = reject.call1(&JsValue::NULL, &aborted.reason());
        }
    });

    let _ = signal.add_event_listener_with_callback("abort", abort.unchecked_ref());
}

/// A URL against the page's: the decoding workers fetch it, and a relative URL would be theirs
fn against_page(url: &str) -> String {
    let base = Reflect::get(&js_sys::global(), &"document".into())
        .and_then(|document| Reflect::get(&document, &"baseURI".into()))
        .ok()
        .and_then(|base| base.as_string());

    base.map_or_else(|| url.to_owned(), |base| isard_system::url::resolve(&base, url))
}

/// A grid as the page reads it (`Grid`): no standard name, units, level or time where the file says none
fn grid_to_page(grid: &Grid) -> JsValue {
    let object = Object::new();
    let set = |key: &str, value: JsValue| {
        let _ = Reflect::set(&object, &key.into(), &value);
    };

    set("name", grid.name.as_str().into());
    if let Some(name) = &grid.standard_name {
        set("standardName", name.as_str().into());
    }
    if let Some(units) = &grid.units {
        set("units", units.as_str().into());
    }
    if let Some((kind, value)) = grid.level.as_ref().filter(|(_, value)| value.is_finite()) {
        let level = Object::new();

        let _ = Reflect::set(&level, &"kind".into(), &kind.as_str().into());
        let _ = Reflect::set(&level, &"value".into(), &(*value).into());
        set("level", level.into());
    }
    if let Some(time) = grid.time.filter(|t| t.is_finite()) {
        set("time", time.into());
    }
    set("width", (grid.width as f64).into());
    set("height", (grid.height as f64).into());
    set(
        "bounds",
        grid.bounds
            .iter()
            .map(|&b| JsValue::from(if b.is_finite() { b } else { 0.0 }))
            .collect::<Array>()
            .into(),
    );
    set("values", Float32Array::from(grid.values.as_slice()).into());

    object.into()
}
