//! Benchmarks of the generic formats' hot paths: glTF binaries decoded (meshopt and its quantization and filters,
//! Draco, an image in KTX2 and its transcoding; plain buffer views), the meshopt streams alone, a model posed, the tiles
//! of an `MBTiles` file read by their position, those of `GeoTIFF` files.
//! `cargo bench -p isard-graphic-engine --all-features`

use criterion::{Criterion, criterion_group, criterion_main};
use glam::{DMat4, DVec3};
use isard_graphic_engine::formats::bytes::ReadBytes;
use isard_graphic_engine::formats::gltf::{self, write_glb};
#[cfg(feature = "draco")]
use isard_graphic_engine::formats::gltf::{Gltf, parse_glb};
use isard_graphic_engine::formats::meshopt::{self, Filter, Mode};
use isard_graphic_engine::formats::sqlite::{SqlValue, SqliteFile};
use isard_graphic_engine::formats::tiff;
use std::hint::black_box;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

const NOQ: &[u8] = include_bytes!("../data/lille_noq.glb");
const Q: &[u8] = include_bytes!("../data/lille_q.glb");
const VPF: &[u8] = include_bytes!("../data/lille_vpf.glb");
#[cfg(feature = "draco")]
const DRACO: &[u8] = include_bytes!("../data/lille_draco.glb");
#[cfg(feature = "ktx2")]
const KTX2: &[u8] = include_bytes!("../data/lille_ktx2.glb");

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

    let plain = plain_glb(300);

    group.bench_function("glb plain", |b| {
        b.iter(|| gltf::decode(black_box(&plain), &root, &[], &[]));
    });
    group.finish();
}

/// A glTF binary of a grid of `side` × `side` vertices, its positions, texture coordinates and indices as they are
fn plain_glb(side: u32) -> Vec<u8> {
    let at = |i: u32| ((i % side) as f32, (i / side) as f32);
    let vertices = side * side;
    let mut bin: Vec<u8> = (0..vertices)
        .flat_map(|i| [at(i).0, at(i).1, 0.0])
        .chain((0..vertices).flat_map(|i| [at(i).0, at(i).1]))
        .flat_map(f32::to_le_bytes)
        .collect();
    let indices: Vec<u32> = (0..vertices - side)
        .filter(|i| i % side < side - 1)
        .flat_map(|i| [i, i + 1, i + side, i + 1, i + side + 1, i + side])
        .collect();

    bin.extend(indices.iter().flat_map(|i| i.to_le_bytes()));

    let (positions, uvs, count) = (vertices * 12, vertices * 8, indices.len());
    let json = serde_json::json!({
        "asset": {"version": "2.0"},
        "buffers": [{"byteLength": bin.len()}],
        "bufferViews": [
            {"buffer": 0, "byteLength": positions},
            {"buffer": 0, "byteOffset": positions, "byteLength": uvs},
            {"buffer": 0, "byteOffset": positions + uvs, "byteLength": 4 * count}
        ],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": vertices, "type": "VEC3"},
            {"bufferView": 1, "componentType": 5126, "count": vertices, "type": "VEC2"},
            {"bufferView": 2, "componentType": 5125, "count": count, "type": "SCALAR"}
        ],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "TEXCOORD_0": 1}, "indices": 2}]}],
        "nodes": [{"mesh": 0}]
    });

    write_glb(&json.to_string(), &bin)
}

/// A file in memory
struct Memory(&'static [u8]);

impl ReadBytes for Memory {
    #[expect(clippy::unused_async_trait_impl, reason = "answered at once")]
    async fn read_bytes(&self, offset: u64, length: u64) -> Result<Vec<u8>, String> {
        let start = (offset as usize).min(self.0.len());
        let end = (start + length as usize).min(self.0.len());

        Ok(self.0[start..end].to_vec())
    }
}

/// The fifty tiles of a level of an `MBTiles` file, each found by its position in the index
fn archives(c: &mut Criterion) {
    let bytes = Memory(include_bytes!("../../../../tests/fixtures/archives/tiles.mbtiles"));
    let file = SqliteFile::new();
    let tiles = async || {
        let mut found = 0;

        for i in 0..64 {
            let position = [3, i % 8, i / 8].map(SqlValue::Integer);
            let columns = ["zoom_level", "tile_column", "tile_row"];

            found += usize::from(file.first(&bytes, "tiles", &columns, &position).await?.is_some());
        }

        Ok::<_, String>(found)
    };

    c.bench_function("mbtiles tiles", |b| {
        b.iter(|| {
            let Poll::Ready(found) = pin!(tiles()).poll(&mut Context::from_waker(Waker::noop())) else {
                panic!("a read in memory never waits");
            };

            assert_eq!(found, Ok(50));
        });
    });
}

/// Every tile of a `GeoTIFF` of elevations (Deflate, floats with their predictor) and of one of an image (LZW,
/// horizontal differencing), from the bytes of the file to its samples
fn tiffs(c: &mut Criterion) {
    let dem = Memory(include_bytes!("../../../../tests/fixtures/cog/dem-deflate.tif"));
    let image = Memory(include_bytes!("../../../../tests/fixtures/cog/rgb-lzw.tif"));

    for (name, bytes) in [("tiff floats", dem), ("tiff lzw", image)] {
        let Poll::Ready(Ok(file)) = pin!(tiff::read(&bytes)).poll(&mut Context::from_waker(Waker::noop())) else {
            panic!("{name}: not read");
        };
        let directory = &file.directories[0];
        let tiles = directory.tiles().expect("its tiles");
        let decoding = directory.decoding(file.little).expect("a decoding read");
        let (width, height) = (tiles.tile.0 as usize, tiles.tile.1 as usize);

        c.bench_function(name, |b| {
            b.iter(|| {
                for (&offset, &length) in tiles.offsets.iter().zip(&tiles.counts) {
                    let tile = &bytes.0[offset as usize..(offset + length) as usize];

                    black_box(
                        decoding
                            .samples(black_box(tile), width, height)
                            .expect("a tile decoded"),
                    );
                }
            });
        });
    }
}

/// A skinned model posed at each frame's time
#[cfg(feature = "animation")]
fn posing(c: &mut Criterion) {
    use isard_graphic_engine::scene::rig;

    let mesh = gltf::Mesh::from_glb(include_bytes!("../data/RiggedSimple.glb"), &DMat4::IDENTITY).expect("a glb");
    let model = mesh.rig.expect("its rig");
    let mut palette = Vec::new();
    let mut seconds = 0.0;

    c.bench_function("model posed", |b| {
        b.iter(|| {
            seconds += 1.0 / 60.0;
            rig::pose(&model, Some(0), seconds, &mut palette);
        });
    });
}

#[cfg(not(feature = "animation"))]
fn posing(_: &mut Criterion) {}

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

criterion_group!(benches, decoding, meshopt_streams, archives, tiffs, posing);
criterion_main!(benches);
