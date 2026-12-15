//! The layers of things placed in a vector basemap's tiles around the view (`isard_layers::city::placed::layer`:
//! trees, street lamps, street furniture). Each fills model layers the page added (`addModels`, a built-in model each),
//! choosing their instances at each frame's streaming step; its tasks run on the page's basemap workers
//! (`PlacedTaskHost`, the tile read once there for every job) or natively on the application's threads. It goes with
//! the first of its model layers.

use crate::engine::Engine;
use crate::render::layers::models::ModelFileLayer;
use isard_layers::city::placed::layer::{PlacedLayer, PlacedOptions};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r#"
/** The page's side of a layer of placed things' tasks (`addPlaced`): the basemap worker of the tile */
export interface PlacedTaskHost {
  /** Runs task `request` (`input`: `PlacingTask::to_bytes`, a view of the engine's memory valid during the call only:
   * copied to be posted): its words given back by `placedArrived`, a failure by `placedFailed` */
  start(request: number, input: Uint8Array<ArrayBuffer>): void;
  /** Task `request` is no longer wanted: aborted, nothing given back */
  cancel(request: number): void;
}
"#;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
extern "C" {
    /// The page's side of a layer of placed things' tasks
    pub type PlacedTaskHost;

    /// Runs task `request` on the basemap worker of its tile
    #[wasm_bindgen(method)]
    fn start(this: &PlacedTaskHost, request: u32, input: &[u8]);

    /// Task `request` is no longer wanted: aborted
    #[wasm_bindgen(method)]
    fn cancel(this: &PlacedTaskHost, request: u32);
}

/// `Tasks` on the page's basemap workers, the results given back through the page's own call (`placedArrived`)
#[cfg(target_arch = "wasm32")]
struct PagePlacedTasks(PlacedTaskHost);

#[cfg(target_arch = "wasm32")]
impl isard_system::Tasks for PagePlacedTasks {
    fn broadcast(&mut self, _version: u32, _state: &[u8]) {}

    fn start(&mut self, task: isard_system::Task) {
        self.0.start(task.id, &task.input);
    }

    fn cancel(&mut self, id: u32) {
        self.0.cancel(id);
    }

    fn forget(&mut self, _id: u32) {}

    fn finished(&mut self) -> Vec<(u32, isard_system::Output)> {
        Vec::new()
    }
}

impl Engine {
    /// Things placed as `options` says (`PlacedOptions::parse`) into the model layers `models`, their tasks run by
    /// `host`
    ///
    /// # Errors
    ///
    /// The options are not a placed layer's, or not as many model layers as they say
    pub fn add_placed(
        &mut self,
        models: Vec<u32>,
        options: &str,
        host: Box<dyn isard_system::Tasks>,
    ) -> Result<(), String> {
        let options = PlacedOptions::parse(options)?;

        if models.len() != options.model_layers() {
            return Err(format!(
                "{} model layers for placed things that fill {}",
                models.len(),
                options.model_layers()
            ));
        }
        let first = models[0];

        self.map.placed.insert(first, (models, PlacedLayer::new(options, host)));
        (self.redraw)();
        Ok(())
    }

    /// The frame's part of the placed things: each layer's tiles followed, its instances chosen again into its model
    /// layers when they change; a layer whose first model layer was removed removed with it
    pub(crate) fn place_things(&mut self) {
        let camera = self.map.nav.camera.clone();
        let mut chosen = Vec::new();

        self.map.placed.retain(|_, (models, layer)| {
            let kept = self.map.layers.iter().any(|(id, _)| *id == models[0]);

            if kept {
                chosen.extend(layer.frame(&camera).map(|instances| (models.clone(), instances)));
            } else {
                layer.cancel_all();
            }
            kept
        });
        for (models, instances) in chosen {
            for (id, instances) in models.into_iter().zip(instances) {
                if let Some(layer) = self.layer_mut::<ModelFileLayer>(id) {
                    layer.set_placed_instances(instances);
                }
            }
        }
    }

    /// Task `request` of a layer of placed things finished: its output taken in by the next frame
    #[cfg(target_arch = "wasm32")]
    fn placed_task_arrived(&mut self, request: u32, output: isard_system::Output) {
        let owner = self.map.placed.values_mut().find(|(_, layer)| layer.has_task(request));

        if let Some((_, layer)) = owner {
            layer.arrived(request, output);
        }
        (self.redraw)();
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
    /// Things placed in a vector basemap's tiles around the view into the model layers `models` (built-in models, the
    /// full ones then the simplified ones), as `options` says (a JSON object: `PlacedOptions::parse`), their tasks run
    /// by `host` (the basemap worker of each tile)
    ///
    /// # Errors
    ///
    /// The options are not a placed layer's, or not as many model layers as they say
    #[wasm_bindgen(js_name = addPlaced)]
    pub fn add_placed_on_page(&mut self, models: Vec<u32>, options: &str, host: PlacedTaskHost) -> Result<(), JsError> {
        self.add_placed(models, options, Box::new(PagePlacedTasks(host)))
            .map_err(|e| JsError::new(&e))
    }

    /// Task `request` of a layer of placed things finished (`PlacedTaskHost.start`): what it placed
    /// (`placed::layer::to_words`), taken in by the next frame
    #[wasm_bindgen(js_name = placedArrived)]
    pub fn placed_arrived(&mut self, request: u32, words: Box<[u64]>) {
        self.placed_task_arrived(request, Ok(words));
    }

    /// Task `request` of a layer of placed things failed: its tile left empty
    #[wasm_bindgen(js_name = placedFailed)]
    pub fn placed_failed(&mut self, request: u32, message: String) {
        self.placed_task_arrived(request, Err(message));
    }
}
