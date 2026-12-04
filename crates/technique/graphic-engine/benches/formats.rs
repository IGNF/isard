//! Benchmarks of the generic formats' hot paths: glTF binaries decoded (meshopt and its quantization and filters,
//! Draco, an image in KTX2 and its transcoding), the meshopt streams alone. `cargo bench -p isard-graphic-engine
//! --all-features`

use criterion::{Criterion, criterion_group, criterion_main};
use glam::{DMat4, DVec3};
use isard_graphic_engine::formats::gltf;
#[cfg(feature = "draco")]
use isard_graphic_engine::formats::gltf::{Gltf, parse_glb};
use isard_graphic_engine::formats::meshopt::{self, Filter, Mode};
use std::hint::black_box;

const NOQ: &[u8] = include_bytes!("../../../../legacy/crates/tiles3d/data/lille_noq.glb");
const Q: &[u8] = include_bytes!("../../../../legacy/crates/tiles3d/data/lille_q.glb");
const VPF: &[u8] = include_bytes!("../../../../legacy/crates/tiles3d/data/lille_vpf.glb");
#[cfg(feature = "draco")]
const DRACO: &[u8] = include_bytes!("../../../../legacy/crates/tiles3d/data/lille_draco.glb");
#[cfg(feature = "ktx2")]
const KTX2: &[u8] = include_bytes!("../../../../legacy/crates/tiles3d/data/lille_ktx2.glb");

fn decoding(c: &mut Criterion) {
    // The glb were extracted from a b3dm without its RTC_CENTER: given back in the root matrix, with y up turned to z
    let root = DMat4::from_translation(DVec3::new(
        4_056_896.270_481_2,
        202_047.449_822_138,
        4_900_910.163_547_64,
    )) * DMat4::from_rotation_x(std::f64::consts::FRAC_PI_2);
    let mut group = c.benchmark_group("decode");

    for (name, bytes) in [
        ("glb meshopt", NOQ),
        ("glb meshopt quantized", Q),
        ("glb meshopt filtered", VPF),
    ] {
        group.bench_function(name, |b| {
            b.iter(|| gltf::decode(black_box(bytes), &root, &[], &[]));
        });
    }

    // Draco: its requests, their geometry decoded, then the mesh
    #[cfg(feature = "draco")]
    group.bench_function("glb draco", |b| {
        b.iter(|| {
            let (json, bin) = parse_glb(black_box(DRACO)).expect("a glb");
            let geometry = Gltf::new(&json, bin, &[], &[])
                .draco_requests()
                .expect("Draco requests")
                .iter()
                .map(isard_graphic_engine::formats::draco::decode)
                .collect::<Result<Vec<_>, _>>()
                .expect("Draco geometry");

            Gltf::new(&json, bin, &geometry, &[]).mesh(&root)
        });
    });

    // KTX2: the mesh, then its image transcoded for a desktop GPU
    #[cfg(feature = "ktx2")]
    group.bench_function("glb ktx2", |b| {
        use isard_graphic_engine::formats::ktx2::{Formats, transcode};

        b.iter(|| {
            let mesh = gltf::decode(black_box(KTX2), &root, &[], &[]).expect("a glb");

            transcode(
                &mesh.images[0].0,
                Formats {
                    s3tc: true,
                    ..Formats::default()
                },
            )
        });
    });

    group.finish();
}

/// The meshopt-compressed buffer views of a glb: data, count, stride, mode, filter
fn meshopt_views(glb: &[u8]) -> Vec<(&[u8], usize, usize, Mode, Filter)> {
    let u32_at = |at: usize| u32::from_le_bytes([glb[at], glb[at + 1], glb[at + 2], glb[at + 3]]) as usize;
    let json_length = u32_at(12);
    let json: serde_json::Value = serde_json::from_slice(&glb[20..20 + json_length]).expect("glb JSON");
    let bin = &glb[20 + json_length + 8..];
    let mut out = Vec::new();

    for view in json["bufferViews"].as_array().into_iter().flatten() {
        let ext = &view["extensions"]["EXT_meshopt_compression"];

        if ext.is_null() {
            continue;
        }

        let at = |key: &str| ext[key].as_u64().unwrap_or(0) as usize;
        let (offset, length) = (at("byteOffset"), at("byteLength"));
        let mode = Mode::parse(ext["mode"].as_str().unwrap_or("")).expect("meshopt mode");
        let filter = Filter::parse(ext["filter"].as_str()).expect("meshopt filter");

        out.push((
            &bin[offset..offset + length],
            at("count"),
            at("byteStride"),
            mode,
            filter,
        ));
    }

    out
}

fn meshopt_streams(c: &mut Criterion) {
    let mut group = c.benchmark_group("meshopt");

    for (name, glb) in [("plain", NOQ), ("quantized", Q), ("filtered", VPF)] {
        let views = meshopt_views(glb);

        assert!(!views.is_empty(), "{name}: no meshopt view");
        group.bench_function(name, |b| {
            b.iter(|| {
                for &(data, count, stride, mode, filter) in &views {
                    let view = meshopt::View {
                        data,
                        count,
                        stride,
                        mode,
                        filter,
                    };

                    black_box(meshopt::decode(&view).expect("meshopt stream"));
                }
            });
        });
    }

    group.finish();
}

criterion_group!(benches, decoding, meshopt_streams);
criterion_main!(benches);
