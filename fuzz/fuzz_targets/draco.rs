//! A Draco stream of a tile as downloaded: read as a mesh, then as points. Any input must give a geometry or an error,
//! never a panic, a hang or a huge allocation.
#![no_main]

use isard_graphic_engine::formats::draco::{Request, decode};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    for points in [false, true] {
        let _ = decode(&Request {
            mesh: 0,
            primitive: 0,
            data: data.to_vec(),
            position: 0,
            uv: (!points).then_some(1),
            color: points.then_some(1),
            normal: points.then_some(2),
            points,
        });
    }
});
