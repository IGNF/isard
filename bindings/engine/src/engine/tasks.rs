//! The page's task host given to the engine (`setTasks`) and the results it hands back (`taskArrived`, `taskFailed`):
//! one host for the tasks of every kind (`isard_system::web::tasks`), each kind of task of the map getting it with
//! its name, and each result going to the tasks of its name.

use crate::engine::Engine;
use isard_layers::city::models::file::ModelFormat;
use isard_system::web::tasks::{TaskHost, WebTasks};
use isard_system::{Output, Task, Tasks};
use wasm_bindgen::prelude::*;

/// The tasks' names, as the page's worker reads them (`TaskName` of the SDK's `decoding/tasks.ts`): a model's file
/// by its format, each run in its format's module
const GLB: &str = ModelFormat::Glb.name();
const COLLADA: &str = ModelFormat::Collada.name();
const IFC: &str = ModelFormat::Ifc.name();
const TILES3D: &str = "tiles3d";
const POINT_CLOUD: &str = "pointCloud";
const GRIDS: &str = "grids";
const STREET_WIND: &str = "streetWind";

#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r"
/** The page's side of the engine's tasks (`setTasks`, and per layer `setVectorTileTasks` with tasks named `'vectors'`
 * and `addPlaced` with tasks named `'place'`): its pool of workers, or the page itself without them. `task`
 * names the kind of task (`'tiles3d'`, `'pointCloud'`, a model's `'glb'`, `'collada'` or `'ifc'`, `'grids'`,
 * `'streetWind'`), `id` one task of that
 * kind; a result is given back by `taskArrived`, a failure by `taskFailed` */
export interface TaskHost {
  /** The state the tasks named `task` share, in place of the one before (`state`: a view of the engine's memory valid
   * during the call only) */
  broadcast(task: string, version: number, state: Uint8Array<ArrayBuffer>): void;
  /** Runs task `id` (`input`: a view of the engine's memory valid during the call only: copied to be kept or posted);
   * the tasks of one `affinity` run on the same worker, the `urgent` ones (among the first the view wants) are
   * downloaded before the others */
  start(task: string, id: number, input: Uint8Array<ArrayBuffer>, affinity: bigint | undefined, urgent: boolean): void;
  /** Task `id` is no longer wanted: aborted, nothing given back */
  cancel(task: string, id: number): void;
  /** The result of task `id` is let go: what a worker kept for it goes too (an IFC file kept open) */
  forget(task: string, id: number): void;
}
";

#[wasm_bindgen]
impl Engine {
    /// Where the map's tasks run (the 3D Tiles contents, the point clouds' nodes, the model files, the files of grids,
    /// the street wind's squares): the page's pool of workers, or the page itself without them, through `host`.
    /// Without it these layers stay empty
    #[wasm_bindgen(js_name = setTasks)]
    pub fn set_tasks(&mut self, host: &TaskHost) {
        let named = |task| Box::new(WebTasks::new(host.clone(), task));

        self.map_view
            .layered
            .model_files
            .set_host(Box::new(ModelTasks::new(host)));
        self.map_view
            .layered
            .tiles3d_tasks
            .borrow_mut()
            .set_host(named(TILES3D));
        self.map_view
            .layered
            .point_cloud_tasks
            .borrow_mut()
            .set_host(named(POINT_CLOUD));
        self.grid_reads.borrow_mut().tasks.set_host(named(GRIDS));
        self.map_view.layered.street_wind_tasks.set_host(named(STREET_WIND));
    }

    /// Task `id` of those named `task` gave a result (`TaskHost.start`): its words, taken in by the next frame.
    /// `attached`: what a worker prepared beside the words, the images of a 3D Tiles content or of a glTF binary (one
    /// per index of the mesh's images: an `ImageBitmap`, a `CompressedTexture`, or null), or the storey of an IFC
    /// file (`{ storey, summary? }`: its index, and with the first one the file's summary as JSON). `last`: false for
    /// an IFC file's storeys before its last
    #[wasm_bindgen(js_name = taskArrived)]
    pub fn task_arrived(
        &mut self,
        task: &str,
        id: u32,
        words: Box<[u64]>,
        #[wasm_bindgen(
            unchecked_param_type = "(ImageBitmap | import('./isard_ktx2.js').CompressedTexture | null)[] | { storey: number; summary?: string } | undefined"
        )]
        attached: &JsValue,
        last: bool,
    ) {
        match task {
            TILES3D => self.tiles3d_arrived(id, words, attached.unchecked_ref()),
            POINT_CLOUD => self
                .map_view
                .layered
                .point_cloud_tasks
                .borrow_mut()
                .arrived(id, Ok(words)),
            GRIDS => self.grid_reads.borrow_mut().settle(id, Ok(words)),
            STREET_WIND => self.map_view.layered.street_wind_tasks.arrived(id, Ok(words)),
            GLB | COLLADA | IFC => self.model_task_arrived(id, &words, attached, last),
            _ => isard_system::platform::error(&format!("a result of a task the engine did not start: {task}")),
        }
        // A file of grids settles the page's promise: nothing of the map changed
        if task != GRIDS {
            (self.map_view.redraw)();
        }
    }

    /// Task `id` of those named `task` failed (`TaskHost.start`): a content or a node asked for again after a pause, a
    /// model's layer left empty, the promise of a file of grids rejected
    #[wasm_bindgen(js_name = taskFailed)]
    pub fn task_failed(&mut self, task: &str, id: u32, error: String) {
        match task {
            TILES3D => self.map_view.layered.tiles3d_tasks.borrow_mut().arrived(id, Err(error)),
            POINT_CLOUD => self
                .map_view
                .layered
                .point_cloud_tasks
                .borrow_mut()
                .arrived(id, Err(error)),
            GRIDS => self.grid_reads.borrow_mut().settle(id, Err(error)),
            STREET_WIND => self.map_view.layered.street_wind_tasks.arrived(id, Err(error)),
            GLB | COLLADA | IFC => self.model_failed(id, &error),
            _ => isard_system::platform::error(&format!("a failure of a task the engine did not start: {task}")),
        }
        if task != GRIDS {
            (self.map_view.redraw)();
        }
    }
}

impl Engine {
    /// A model task's result: an IFC file's storey when `attached` names one, else the whole model with its images
    fn model_task_arrived(&mut self, layer: u32, words: &[u64], attached: &JsValue, last: bool) {
        let storey = js_sys::Reflect::get(attached, &"storey".into())
            .ok()
            .and_then(|storey| storey.as_f64());
        let Some(storey) = storey else {
            return self.model_arrived(layer, words, attached.dyn_ref());
        };
        // The summary comes as the JSON the IFC module wrote; one that does not parse is the module's fault, said
        let summary = js_sys::Reflect::get(attached, &"summary".into())
            .ok()
            .and_then(|summary| summary.as_string())
            .map_or(Ok(JsValue::UNDEFINED), |json| js_sys::JSON::parse(&json));

        match summary {
            Ok(summary) => self.ifc_storey_arrived(layer, words, storey as u32, summary, last),
            Err(_) => self.model_failed(layer, "its IFC summary is not JSON"),
        }
    }
}

/// The model files' tasks on the page's host, one name per format (`glb`, `collada`, `ifc`), so that the worker runs
/// each in its format's module without reading its input: a task's input there is its file's URL alone. Cancelled or
/// let go under each name: the page knows the task under one only and ignores the others
struct ModelTasks {
    glb: WebTasks,
    collada: WebTasks,
    ifc: WebTasks,
}

impl ModelTasks {
    fn new(host: &TaskHost) -> Self {
        Self {
            glb: WebTasks::new(host.clone(), GLB),
            collada: WebTasks::new(host.clone(), COLLADA),
            ifc: WebTasks::new(host.clone(), IFC),
        }
    }

    fn each(&mut self) -> [&mut WebTasks; 3] {
        [&mut self.glb, &mut self.collada, &mut self.ifc]
    }
}

impl Tasks for ModelTasks {
    fn broadcast(&mut self, version: u32, state: &[u8]) {
        for tasks in self.each() {
            tasks.broadcast(version, state);
        }
    }

    fn start(&mut self, task: Task) {
        // Written by `ModelFiles::load`: never refused
        let Ok((format, url)) = ModelFormat::read_task_input(&task.input) else {
            return isard_system::platform::error("a model task without a format and a URL");
        };
        let tasks = match format {
            ModelFormat::Glb => &mut self.glb,
            ModelFormat::Collada => &mut self.collada,
            ModelFormat::Ifc => &mut self.ifc,
        };

        tasks.start(Task {
            input: url.as_bytes().into(),
            ..task
        });
    }

    fn cancel(&mut self, id: u32) {
        for tasks in self.each() {
            tasks.cancel(id);
        }
    }

    fn forget(&mut self, id: u32) {
        for tasks in self.each() {
            tasks.forget(id);
        }
    }

    fn finished(&mut self) -> Vec<(u32, Output)> {
        // The page hands each result to `taskArrived`: none is waited for here
        Vec::new()
    }
}
