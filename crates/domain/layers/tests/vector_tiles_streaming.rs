//! T5: what a sequence of views asks for and draws, characterized on the former page (`tests/fixtures/
//! vector-tiles-streaming.json`): a city view, a zoom in and out, a pan and back, each tile answered at once. The
//! streaming of `graphic-engine` over the vector tiles' tree (`vector_tiles::source`) must ask for the same tiles, in the
//! same order, and draw the same ones; a difference the file states (`stated`) is the one expected instead.

use isard_graphic_engine::spatial::SpatialTree;
use isard_graphic_engine::streaming::{Measure, Streaming, View};
use isard_layers::vector_tiles::source::VectorTileSource;
use isard_layers::xyz::source::key_tile;
use serde_json::Value as Json;

type Tile = [u32; 3];

/// A view wanting exactly its tiles, the first the most wanted: their ancestors refined, the rest out of view
struct Wants(Vec<Tile>);

impl View for Wants {
    fn measure<C>(&self, tree: &SpatialTree<C>, node: u32) -> Option<Measure> {
        let (z, x, y) = key_tile(tree.key(node));
        let z = u32::from(z);

        if let Some(rank) = self.0.iter().position(|&t| t == [z, x, y]) {
            return Some(Measure {
                error: 0.0,
                priority: rank as f64,
            });
        }

        let inside = |&[wz, wx, wy]: &Tile| wz > z && wx >> (wz - z) == x && wy >> (wz - z) == y;

        self.0.iter().any(inside).then_some(Measure {
            error: f64::INFINITY,
            priority: 0.0,
        })
    }
}

fn tiles(value: &Json) -> Vec<Tile> {
    serde_json::from_value(value.clone()).expect("tiles")
}

fn tile_of(streaming: &Streaming<()>, node: u32) -> Tile {
    let (z, x, y) = key_tile(streaming.tree().key(node));

    [u32::from(z), x, y]
}

#[test]
fn a_sequence_of_views_asks_for_and_draws_the_tiles_the_former_page_did() {
    let path = format!(
        "{}/../../../tests/fixtures/vector-tiles-streaming.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let fixture: Json = serde_json::from_str(&std::fs::read_to_string(path).expect("the fixture")).expect("JSON");
    let source = VectorTileSource {
        first_level: 0,
        deepest: 18,
    };
    let mut streaming = Streaming::<()>::new(glam::DVec3::ZERO, 1.0, usize::MAX);

    for (step, now) in fixture["steps"]
        .as_array()
        .expect("steps")
        .iter()
        .zip((0..).map(|t| f64::from(t) * 1000.0))
    {
        let view = Wants(tiles(&step["tiles"]));

        streaming.update(&source, &view, (true, false), now);

        let loads = streaming.take_work().load;
        let requested: Vec<Tile> = loads.iter().map(|load| tile_of(&streaming, load.node)).collect();
        let expected = tiles(
            step.get("stated")
                .map_or(&step["requested"], |stated| &stated["requested"]),
        );

        assert_eq!(requested, expected, "{}: asked for", step["name"]);

        for load in loads {
            assert!(streaming.loaded(load.node, (), 1).is_ok());
        }
        streaming.update(&source, &view, (false, false), now + 1.0);

        let mut drawn: Vec<Tile> = streaming
            .drawn()
            .iter()
            .map(|&node| tile_of(&streaming, node))
            .collect();

        drawn.sort_unstable();
        assert_eq!(drawn, tiles(&step["drawn"]), "{}: drawn", step["name"]);
    }
}
