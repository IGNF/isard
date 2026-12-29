//! The layers' order as the page's former TypeScript kept it (`data/layer-order.json`, recorded from it): each
//! operation replayed on `Layers`, then the order compared with what was recorded

use isard_graphic_engine::renderer::frame::LayerFrame;
use isard_graphic_engine::renderer::graph::Layering;
use isard_map::camera::View;
use isard_map::ground::kept::KeptAltitudes;
use isard_map::map::layer::FrameScene;
use isard_map::map::layer::Layer;
use isard_map::map::layers::{Layers, Rank};
use isard_map::map::update::FrameLoading;
use serde_json::Value;
use std::collections::BTreeMap;

/// A layer known by its name in the fixture
struct Named(String);

impl Layer for Named {
    fn update(&mut self, _frame: &LayerFrame<'_, View, KeptAltitudes>, _loading: &FrameLoading<'_>) -> bool {
        false
    }

    fn lists<'a>(&'a self, _scene: &mut FrameScene<'a>, _layering: Layering) {}

    fn forget(&mut self, _id: u32) {}
}

#[test]
fn each_scenario_orders_the_layers_as_it_was_recorded() {
    let path = format!("{}/data/layer-order.json", env!("CARGO_MANIFEST_DIR"));
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();

    for scenario in fixture["scenarios"].as_array().unwrap() {
        let name = scenario["name"].as_str().unwrap();
        let mut layers = Layers::default();
        let mut ids = BTreeMap::new();

        for (i, op) in scenario["ops"].as_array().unwrap().iter().enumerate() {
            let layer = op["layer"].as_str().unwrap();
            let id = ids.get(layer).copied().unwrap_or(0);

            match op["op"].as_str().unwrap() {
                "add" => {
                    let id = layers.add(Named(layer.to_owned()));

                    ids.insert(layer, id);
                    if op["labels"].as_bool() == Some(true) {
                        layers.set_rank(id, Rank::Labels);
                    }
                }
                "keepOnTop" => layers.set_rank(id, Rank::KeptOnTop),
                "move" => layers.move_layer(id, op["before"].as_str().map(|before| ids[before])),
                "remove" => layers.remove(id),
                "toBottom" => layers.move_to_bottom(id),
                // Made again, the same layer of the map: another one put at its id's place
                "replace" => {
                    let index = layers.index_of(id).expect("a layer of the map");

                    *layers.get_mut(index).expect("a layer at its place") = Named(layer.to_owned());
                }
                other => panic!("{name}: unknown operation {other}"),
            }

            let order: Vec<&str> = layers.iter().map(|(_, l)| l.0.as_str()).collect();
            let recorded: Vec<&str> = op["order"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap())
                .collect();

            assert_eq!(order, recorded, "{name}, operation {i}");
        }
    }
}
