//! A model's file read into grids for the page (`map.readGrids`, generated from `isard_layers::fields::api`): its task
//! (`isard_layers::fields::task`) run on the page's task host through the `Tasks` port (`setTasks`), its words read back
//! here into the page's grids, which resolve the promise `readGrids` gave.

use crate::engine::Engine;
use isard_data::grids::Grid;
use isard_layers::fields::task::{self, GridsTask};
use isard_system::web::tasks::{TaskHost, WebTasks};
use isard_system::{HostedTasks, next_task_id};
use js_sys::{Array, Float32Array, Function, Object, Promise, Reflect, Uint8Array};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// The files being read into grids: their tasks, and the promise each resolves
#[derive(Default)]
pub(crate) struct GridReads {
    tasks: HostedTasks,
    /// Each task's `resolve` and `reject`
    waiting: HashMap<u32, (Function, Function)>,
}

#[wasm_bindgen]
impl Engine {
    /// The grids of a GRIB2 or classic NetCDF file (`source`: its URL, against the page, or its bytes), read on a
    /// decoding worker; `options.signal` aborts it
    #[wasm_bindgen(js_name = readGrids, unchecked_return_type = "Promise<Grid[]>")]
    pub fn read_grids(&mut self, source: &JsValue, options: &JsValue) -> Promise {
        // A string, or a `URL`
        let url = source
            .as_string()
            .or_else(|| Reflect::get(source, &"href".into()).ok()?.as_string());
        let input = if source.is_instance_of::<js_sys::ArrayBuffer>() || source.is_instance_of::<Uint8Array>() {
            GridsTask::Bytes(Uint8Array::new(source).to_vec())
        } else if let Some(url) = url {
            GridsTask::Url(against_page(&url))
        } else {
            return Promise::reject(
                &js_sys::Error::new("isard: readGrids takes a URL, an ArrayBuffer or a Uint8Array").into(),
            );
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
}

impl GridReads {
    /// Where the files are read: the page's task host. Each promise is settled as its result arrives, not at a frame
    pub(crate) fn set_host(reads: &Rc<RefCell<Self>>, host: &TaskHost) {
        // Weak: the callback is held by the tasks these reads hold
        let settled = Rc::downgrade(reads);
        let tasks = WebTasks::answered(host.clone(), "grids", move |id, _| {
            if let Some(reads) = settled.upgrade() {
                reads.borrow_mut().settle(id);
            }
        });

        reads.borrow_mut().tasks.set_host(Box::new(tasks));
    }

    /// The promise of task `id`, finished, resolved with its grids or rejected
    fn settle(&mut self, id: u32) {
        let (Some(output), Some((resolve, reject))) = (self.tasks.take(id), self.waiting.remove(&id)) else {
            return;
        };
        let _ = match output.and_then(|words| task::grids_from_words(&words)) {
            Ok(grids) => resolve.call1(&JsValue::NULL, &grids.iter().map(grid_to_page).collect::<Array>()),
            Err(error) => reject.call1(&JsValue::NULL, &js_sys::Error::new(&format!("isard: {error}"))),
        };
    }
}

/// The engine gone (the map destroyed, the GPU lost): what was being read is rejected, not left waiting for ever
impl Drop for GridReads {
    fn drop(&mut self) {
        for (_, (_, reject)) in self.waiting.drain() {
            let gone = js_sys::Error::new("isard: readGrids: the map was destroyed, or its GPU lost, before the end");
            let _ = reject.call1(&JsValue::NULL, &gone);
        }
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
    crate::js::page_base().map_or_else(|| url.to_owned(), |base| isard_system::url::resolve(&base, url))
}

/// A grid as the page reads it (`Grid`): no standard name, units, level, member or time where the file says none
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
    if let Some(member) = grid.member {
        set("member", member.into());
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
