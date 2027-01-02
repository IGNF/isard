//! The layers of things placed in a vector basemap's tiles around the view (`isard_layers::city::placed::layer`:
//! trees, street lamps, street furniture). Each fills model layers the page added (`addModels`, a built-in model each),
//! choosing their instances at each frame's streaming step; its tasks run on the page's task workers (tasks named
//! `place`, the tile kept by its worker for every one of them) or natively on the application's threads. It goes with
//! the first of its model layers.

use crate::engine::Engine;
use isard_layers::city::models::Instance;
use isard_layers::city::placed::models::{LAMP_HEAD, LAMP_LIGHT};
use isard_layers::city::placed::trees;
use isard_layers::layered_map::view_host::ViewHost;
use isard_system::platform;
use wasm_bindgen::prelude::*;

/// Whether trees grow on a style layer by default (`VectorTiles.trees`): its woods and forests, the grass of its parks
/// (`placed::trees::is_woodland`)
#[wasm_bindgen(js_name = isWoodland)]
#[must_use]
pub fn woodland(kind: &str, source_layer: &str, id: &str) -> bool {
    trees::is_woodland(kind, source_layer, id)
}

/// Metres between the trees of a style layer by default: 9 in woods and forests, 25 on grass
#[wasm_bindgen(js_name = treeSpacing)]
#[must_use]
pub fn tree_spacing(source_layer: &str, id: &str) -> f64 {
    trees::default_spacing(source_layer, id)
}

/// Metres from a built-in street lamp's foot to its head, the part lit at night (`placed::models::LAMP_HEAD`)
#[wasm_bindgen(js_name = lampHead)]
#[must_use]
pub fn lamp_head() -> f64 {
    LAMP_HEAD
}

/// The color of a street lamp's light at night by default, CSS (`placed::models::LAMP_LIGHT`)
#[wasm_bindgen(js_name = lampLight)]
#[must_use]
pub fn lamp_light() -> String {
    LAMP_LIGHT.to_owned()
}

/// The instances of trees standing at `points` (longitude, latitude pairs), each of the feature `features[i]` and
/// `heights[i]` metres high, all broadleaved or all `conifer`s (`placed::trees::standing`), as `setModelInstances`
/// takes them
#[wasm_bindgen(js_name = treeInstances)]
#[must_use]
pub fn tree_instances(points: &[f64], features: &[u32], heights: &[f64], conifer: bool) -> Vec<f64> {
    trees::standing(points.as_chunks::<2>().0, features, heights, conifer)
        .iter()
        .flat_map(Instance::numbers)
        .collect()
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
        self.map_view.layered.add_placed(models, options, host)?;
        (self.map_view.redraw)();
        Ok(())
    }

    /// The frame's part of the placed things (`Map::choose_placed`): the instances chosen set on their model layers
    pub(crate) fn choose_placed(&mut self) {
        let (chosen, wake_at) = self.map_view.layered.choose_placed(platform::now(), &platform::warn);

        for (id, instances) in chosen {
            self.set_placed_instances(id, instances);
        }
        if let Some(at) = wake_at {
            ViewHost::wake_at(self, at);
        }
    }

    /// Task `request` of a layer of placed things finished: its output taken in by the next frame
    #[cfg(target_arch = "wasm32")]
    fn placed_task_arrived(&mut self, request: u32, output: isard_system::Output) {
        let owner = self
            .map_view
            .layered
            .placed
            .values_mut()
            .find(|(_, layer)| layer.has_task(request));

        if let Some((_, layer)) = owner {
            layer.arrived(request, output);
        }
        (self.map_view.redraw)();
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl Engine {
    /// Things placed in a vector basemap's tiles around the view into the model layers `models` (built-in models, the
    /// full ones then the simplified ones), as `options` says (a JSON object: `PlacedOptions::parse`), their tasks run
    /// by `host` (the page's pool of task workers, tasks named `place`)
    ///
    /// # Errors
    ///
    /// The options are not a placed layer's, or not as many model layers as they say
    #[wasm_bindgen(js_name = addPlaced)]
    pub fn add_placed_on_page(
        &mut self,
        models: Vec<u32>,
        options: &str,
        host: &isard_system::web::tasks::TaskHost,
    ) -> Result<(), JsError> {
        let tasks = isard_system::web::tasks::WebTasks::new(host.clone(), "place");

        self.add_placed(models, options, Box::new(tasks))
            .map_err(|e| JsError::new(&e))
    }

    /// Task `request` of a layer of placed things finished (`TaskHost.start`): what it placed
    /// (`placed::layer::to_words`), taken in by the next frame
    #[wasm_bindgen(js_name = placedArrived)]
    pub fn placed_arrived(&mut self, request: u32, words: Box<[u64]>) {
        self.placed_task_arrived(request, Ok(words));
    }

    /// Task `request` of a layer of placed things failed: its tile left empty, told and asked for again later
    #[wasm_bindgen(js_name = placedFailed)]
    pub fn placed_failed(&mut self, request: u32, message: String) {
        self.placed_task_arrived(request, Err(message));
    }
}
