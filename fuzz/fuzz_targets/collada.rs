//! A COLLADA document as downloaded (`addModels`): the paths of its images, then its mesh, each image given. Any input must
//! give a mesh or an error, never a panic, a hang or a huge allocation.
#![no_main]

use glam::DMat4;
use isard_graphic_engine::formats::collada;
use libfuzzer_sys::fuzz_target;
use std::collections::HashMap;

fuzz_target!(|data: &[u8]| {
    let Ok(paths) = collada::image_paths(data) else {
        return;
    };
    let images: HashMap<String, Vec<u8>> = paths.into_iter().map(|path| (path, vec![0xFF, 0xD8, 0xFF])).collect();
    let _ = collada::decode(data, &images, &DMat4::IDENTITY);
});
