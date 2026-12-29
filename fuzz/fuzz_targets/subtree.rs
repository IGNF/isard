//! A subtree file of implicit tiling (binary `subt` or JSON) read by `Tiles3dSource` under the placeholder of a
//! quadtree (or octree: first byte odd) tileset around Lille, then the placeholders it leaves expanded from memory and
//! the streaming's traversal. Input: the scheme byte, then the subtree file.
#![no_main]

use isard_graphic_engine::spatial::CHILDREN_IN_CONTENT;
use isard_graphic_engine::streaming::{Motion, Source, Streaming};
use isard_layers::city::tiles3d::source::{ROOT, Tiles3dSource};
use isard_layers::city::tiles3d::tileset::Content;
use isard_map::camera::volumes::StreamedVolumes;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let [scheme, file @ ..] = data else {
        return;
    };
    let scheme = if scheme % 2 == 0 { "QUADTREE" } else { "OCTREE" };
    let r = f64::to_radians;
    let json = format!(
        r#"{{"asset":{{"version":"1.1"}},"geometricError":1000,"root":{{
            "boundingVolume":{{"region":[{},{},{},{},0,100]}},"geometricError":500,"refine":"REPLACE",
            "content":{{"uri":"content/{{level}}/{{x}}/{{y}}.glb"}},
            "implicitTiling":{{"subdivisionScheme":"{scheme}","subtreeLevels":3,"availableLevels":6,
                "subtrees":{{"uri":"subtrees/{{level}}/{{x}}/{{y}}.subtree"}}}}}}}}"#,
        r(3.0),
        r(50.58),
        r(3.12),
        r(50.68)
    );
    let url = "https://example.org/implicit/tileset.json";
    let mut source = Tiles3dSource::new(url);
    let root = source.read(ROOT, json.as_bytes(), url).expect("the fixed tileset")[0].key;
    if source
        .read(root, file, "https://example.org/implicit/subtrees/0/0/0.subtree")
        .is_err()
    {
        return;
    }
    for _ in 0..64 {
        let Some(key) = (0..source.len() as u64).find(|&k| source.expandable(k)) else {
            break;
        };
        let _ = source.read(key, &[], "");
    }
    // Deeper subtrees from the same bytes
    for _ in 0..4 {
        let unread = (0..source.len() as u64).rev().find(|&key| {
            let mut children = Vec::new();
            source.children(key, &mut children);
            matches!(source.content(key), Some(Content::Tileset(_))) && children.is_empty()
        });
        let Some(key) = unread else {
            break;
        };
        if source
            .read(key, file, "https://example.org/implicit/subtrees/x.subtree")
            .is_err()
        {
            break;
        }
    }
    let mut camera = isard_map::camera::Camera::new(3.015, 50.5925, 17.0);
    camera.width = 640.0;
    camera.height = 400.0;
    let view = camera.view();
    let mut streaming = Streaming::<()>::new(glam::DVec3::ZERO, 16.0, usize::MAX);
    for _ in 0..8 {
        let volumes = StreamedVolumes::new(&view, None, |key| source.volume(key));
        let motion = Motion {
            changed: true,
            moving: false,
        };

        streaming.update(&source, &volumes, motion, 0.0);
        for load in streaming.take_work().load {
            if streaming.tree().has(load.node, CHILDREN_IN_CONTENT) {
                let children = source.read(load.key, &[], "").unwrap_or_default();
                streaming.children_loaded(load.node, &source, &children);
            } else if load.node % 3 > 0 {
                let _ = streaming.loaded(load.node, (), 1);
            }
        }
    }
});
