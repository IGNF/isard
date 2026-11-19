use super::*;

#[test]
fn every_pass_reads_what_a_pass_before_wrote() {
    assert_eq!(unwritten(FRAME), None);
    assert_eq!(unwritten(PICK), None);
}

#[test]
fn a_pass_reading_ahead_is_found() {
    let nodes = [
        Node {
            name: "shadows",
            layers: None,
            reads: &[Resource::SunMap],
            writes: &[Resource::Frame],
        },
        Node {
            name: "sun depth",
            layers: Some(Pass::Depth),
            reads: &[],
            writes: &[Resource::SunMap],
        },
    ];

    assert_eq!(unwritten(&nodes), Some(("shadows", Resource::SunMap)));
}

#[test]
fn every_write_of_the_frame_is_read_but_its_outputs() {
    // What leaves the frame: the canvas, and what is read back on a later frame
    let outputs = [Resource::Canvas, Resource::DepthReadback, Resource::Frame];

    for node in FRAME {
        for write in node.writes {
            assert!(
                outputs.contains(write) || FRAME.iter().any(|n| n.reads.contains(write)),
                "{} writes {write:?}, which nothing reads",
                node.name
            );
        }
    }
}

#[test]
fn the_blocks_are_drawn_in_the_depths_the_frame_the_lights_and_the_ids() {
    // An extrusion layer's and a vector style's alike
    for source in [crate::draw::Blocks::Batches, crate::draw::Blocks::Tiles] {
        let passes = crate::draw::Material::Blocks {
            translucent: false,
            source,
        }
        .passes();
        let nodes: Vec<&str> = FRAME
            .iter()
            .filter(|n| n.layers.is_some_and(|p| passes.has(p)))
            .map(|n| n.name)
            .collect();

        assert_eq!(
            nodes,
            [
                "sun depth",
                "scene depth",
                "viewshed depths",
                "projector depths",
                "frame",
                "lights",
                "above shadows",
                "ids"
            ]
        );
    }
    assert_eq!(drawn_in(PICK, Pass::Pick).count(), 1);
}
