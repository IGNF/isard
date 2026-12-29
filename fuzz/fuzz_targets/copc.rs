//! The bytes of a COPC file as downloaded: its head (header and VLRs) read by `Copc::parse`, and as hierarchy pages of
//! the Paris tile's octree read into a point cloud's tree (`isard_layers::lidar::source`), then the tree streamed for a
//! view (`graphic-engine::streaming`). The same bytes are read as the hierarchy files of an EPT and of the two Potree
//! formats too. Any input must give a head, nodes or an error, never a panic, a hang or a huge allocation.
#![no_main]

use glam::DVec3;
use isard_graphic_engine::streaming::{Motion, Streaming};
use isard_layers::lidar::copc::{Copc, Head, Info, Key, Page, parse_page};
use isard_layers::lidar::frame::Units;
use isard_layers::lidar::{ept, potree, potree1};
use isard_layers::lidar::source::{Content, Files, PointCloudSource};
use isard_map::camera::Camera;
use isard_map::camera::volumes::StreamedVolumes;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = Copc::parse(data).map(|head| matches!(head, Head::Ready(_)));
    let info = Info {
        center: [652_500.0, 6_861_500.0, 522.21],
        halfsize: 500.0,
        spacing: 6.8,
        root_page: Page { offset: 0, size: 32 },
    };
    let units = Units {
        geoid: false,
        vertical: 1.0,
        metres: 1.0,
        offset: 44.0,
    };
    // Paris: a kilometre some 0.0137° of longitude and 0.009° of latitude
    let inverse = |xy: &[f64]| -> Result<Vec<f64>, String> {
        Ok(xy
            .chunks(2)
            .flat_map(|p| [2.3434 + (p[0] - 652_000.0) / 1000.0 * 0.0137, 48.8487 + (p[1] - 6_861_000.0) / 1000.0 * 0.009])
            .collect())
    };
    // The other formats' hierarchies, read into the same octree
    let others = [
        ept::parse_hierarchy(data),
        potree::parse_hierarchy(data, Key::ROOT),
        potree1::parse_hierarchy(data, Key::ROOT, 5),
    ];

    for entries in others.into_iter().flatten() {
        let mut source = PointCloudSource::new(Files::One("cloud".to_owned()));
        let page = source.read_head(0, info, units, inverse).expect("a head")[0].key;
        let _ = source.read_page(page, &entries, inverse);
    }

    let Ok(entries) = parse_page(data) else {
        return;
    };
    let mut camera = Camera::new(2.35, 48.853, 18.0);

    camera.width = 640.0;
    camera.height = 400.0;
    camera.pitch = 50.0;

    let view = camera.view();
    let mut source = PointCloudSource::new(Files::One("paris.copc.laz".to_owned()));
    let mut streaming: Streaming<()> = Streaming::new(DVec3::ZERO, 1.5, usize::MAX);

    streaming.policy.max_weight = 3_000_000;
    for update in 0..8u32 {
        let volumes = StreamedVolumes::new(&view, None, |key| source.volume(key)).foveal();

        let motion = Motion {
            changed: update == 0,
            moving: false,
        };

        streaming.update(&source, &volumes, motion, f64::from(update) * 1000.0);
        for (k, load) in streaming.take_work().load.into_iter().enumerate() {
            let children = match source.content(load.key) {
                Some(Content::Head { .. }) => source.read_head(load.key, info, units, inverse),
                // Every page given the same entries: the root's, and those under the nodes that have one
                Some(Content::Page { .. }) => source.read_page(load.key, &entries, inverse),
                // A node's points loaded, failed or missing in turn
                Some(Content::Points { .. }) => {
                    match k % 3 {
                        0 => {
                            let _ = streaming.loaded(load.node, (), 0);
                        }
                        1 => streaming.failed(load.node, 0.0),
                        _ => streaming.missing(load.node),
                    }
                    continue;
                }
                _ => continue,
            };

            match children {
                Ok(children) => streaming.children_loaded(load.node, &source, &children),
                Err(_) => streaming.missing(load.node),
            }
        }
    }
});
