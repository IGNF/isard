//! A tileset JSON as downloaded: read by `Tiles3dSource` as the root tileset, then again under one of its tiles (an
//! external tileset) and under the tiles naming a tileset (itself, maybe), the placeholders of implicit tiling
//! expanded from memory, and the streaming's traversal over Lille.
#![no_main]

use isard_graphic_engine::spatial::CHILDREN_IN_CONTENT;
use isard_graphic_engine::streaming::{Motion, Source, Streaming};
use isard_layers::city::tiles3d::source::{ROOT, Tiles3dSource};
use isard_layers::city::tiles3d::tileset::Content;
use isard_map::camera::volumes::StreamedVolumes;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let url = "https://example.org/a/tileset.json?key=1";
    let mut source = Tiles3dSource::new(url);
    if source.read(ROOT, data, url).is_err() {
        return;
    }
    let last = source.len() as u64 - 1;
    let _ = source.read(last, data, "https://example.org/a/b/external.json");
    // External tilesets followed by their own URLs, as the engine does: a tileset naming itself is refused
    for _ in 0..8 {
        let unread = (0..source.len() as u64).rev().find_map(|key| {
            let mut children = Vec::new();
            source.children(key, &mut children);
            match source.content(key) {
                Some(Content::Tileset(url)) if !source.expandable(key) && children.is_empty() => Some((key, url.clone())),
                _ => None,
            }
        });
        let Some((key, url)) = unread else {
            break;
        };
        if source.read(key, data, &url).is_err() {
            break;
        }
    }
    traverse(&mut source);
});

/// The streaming's traversal over Lille, a few updates: each tile's content given back as it is asked, its tileset's
/// children read again from the source (those in memory expanded, the others without children)
fn traverse(source: &mut Tiles3dSource) {
    let mut camera = isard_map::camera::Camera::new(3.06, 50.63, 16.0);
    camera.width = 640.0;
    camera.height = 400.0;
    let view = camera.view();
    let mut streaming = Streaming::<()>::new(glam::DVec3::ZERO, 16.0, usize::MAX);
    for _ in 0..8 {
        let read: &Tiles3dSource = source;
        let volumes = StreamedVolumes::new(&view, None, move |key| read.volume(key));
        let motion = Motion {
            changed: true,
            moving: false,
        };

        streaming.update(read, &volumes, motion, 0.0);
        for load in streaming.take_work().load {
            if streaming.tree().has(load.node, CHILDREN_IN_CONTENT) {
                let children = source.read(load.key, &[], "").unwrap_or_default();
                streaming.children_loaded(load.node, &*source, &children);
            } else if load.node % 3 > 0 {
                let _ = streaming.loaded(load.node, (), 1);
            }
        }
    }
}
