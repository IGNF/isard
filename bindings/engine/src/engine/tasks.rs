//! The page's task host given to the engine (`setTasks`): one host for the tasks of every kind, each kind of task of the
//! map getting it with its name (`isard_system::web::tasks::WebTasks`), which receives its results itself. The model
//! files' results alone come back here (`taskArrived`, `taskFailed`): an IFC file gives several.

use crate::city::prepared_image::prepared_images;
use crate::engine::Engine;
use crate::weather::grids::GridReads;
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
const STREET_WIND: &str = "streetWind";

#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r"
/** What the engine is told of a task that ended: its number, its words (undefined when it failed), what its worker
 * prepared beside them (the images of a 3D Tiles content, one per index of the mesh's images: an `ImageBitmap`, a
 * `CompressedTexture`, or null for one that could not be read), why it failed */
export type OnTaskEnded = (id: number, words: BigUint64Array | undefined, attached: unknown, error?: string) => void;

/** The page's side of the engine's tasks (`setTasks`, and per layer `setVectorTileTasks` with tasks named `'vectors'`
 * and `addPlaced` with tasks named `'place'`): its pool of workers, or the page itself without them. `task`
 * names the kind of task (`'tiles3d'`, `'pointCloud'`, a model's `'glb'`, `'collada'` or `'ifc'`, `'grids'`,
 * `'streetWind'`), `id` one task of that kind */
export interface TaskHost {
  /** The state the tasks named `task` share, in place of the one before (`state`: a view of the engine's memory valid
   * during the call only) */
  broadcast(task: string, version: number, state: Uint8Array<ArrayBuffer>): void;
  /** Runs task `id` (`input`: a view of the engine's memory valid during the call only: copied to be kept or posted);
   * the tasks of one `affinity` run on the same worker, the `urgent` ones (among the first the view wants) are
   * downloaded before the others. `answer`: called once with its result, never during `start` nor once it is
   * cancelled; undefined for the tasks whose result goes back by a call of their own (a model's: `taskArrived`,
   * `taskFailed`; a vector tile's; a placed tile's) */
  start(
    task: string,
    id: number,
    input: Uint8Array<ArrayBuffer>,
    affinity: bigint | undefined,
    urgent: boolean,
    answer?: OnTaskEnded,
  ): void;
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
        let layered = &mut self.map_view.layered;
        let asks_a_frame = |task| {
            let redraw = self.map_view.redraw.clone();

            Box::new(WebTasks::answered(host.clone(), task, move |_, _| redraw()))
        };

        layered.model_files.set_host(Box::new(ModelTasks::new(host)));
        layered
            .point_cloud_tasks
            .borrow_mut()
            .set_host(asks_a_frame(POINT_CLOUD));
        layered.street_wind_tasks.set_host(asks_a_frame(STREET_WIND));

        // A tile's images wait beside its words, closed if the tile is let go (`PreparedImage`)
        let (prepared, redraw) = (
            layered.tiles3d_tasks.borrow().prepared_images(),
            self.map_view.redraw.clone(),
        );
        let tiles3d = WebTasks::answered(host.clone(), TILES3D, move |id, images| {
            if let Some(images) = images.dyn_ref().filter(|images: &&js_sys::Array| images.length() > 0) {
                prepared.borrow_mut().insert(id, prepared_images(images));
            }
            redraw();
        });

        layered.tiles3d_tasks.borrow_mut().set_host(Box::new(tiles3d));
        GridReads::set_host(&self.grid_reads, host);
    }

    /// The model file of layer `id` gave a result (`TaskHost.start`): its words, taken in by the next frame.
    /// `attached`: what a worker prepared beside the words, the images of a glTF binary (one per index of the mesh's
    /// images: an `ImageBitmap`, a `CompressedTexture`, or null), or the storey of an IFC file (`{ storey, summary? }`:
    /// its index, and with the first one the file's summary as JSON). `last`: false for an IFC file's storeys before
    /// its last
    #[wasm_bindgen(js_name = taskArrived)]
    pub fn task_arrived(
        &mut self,
        id: u32,
        words: &[u64],
        #[wasm_bindgen(
            unchecked_param_type = "(ImageBitmap | import('./isard_ktx2.js').CompressedTexture | null)[] | { storey: number; summary?: string } | undefined"
        )]
        attached: &JsValue,
        last: bool,
    ) {
        self.model_task_arrived(id, words, attached, last);
        (self.map_view.redraw)();
    }

    /// The model file of layer `id` failed (`TaskHost.start`): the layer left empty
    #[wasm_bindgen(js_name = taskFailed)]
    pub fn task_failed(&mut self, id: u32, error: &str) {
        self.model_failed(id, error);
        (self.map_view.redraw)();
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
