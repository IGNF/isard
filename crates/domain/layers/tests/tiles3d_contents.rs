//! What a 3D tile's content decodes into (`city::tiles3d::content`), against its characterization
//! (`tests/fixtures/tiles3d-contents.json`, recorded on the former `isard_tiles3d::decode` before it moved here, slice
//! 20): for the b3dm, i3dm, cmpt and pnts samples of `data/tiles3d` (`CesiumGS`'s) and the Lille tile compressed with
//! Draco, the anchor, each primitive's vertices, indices, uvs, features, image and color, the images, the points and
//! the features' properties, as checksums of their exact bytes; and a SOG file written here (`tiles3d/sog_file.rs`), its
//! splats' bytes. An intended difference is written next to its case. Then the Lille tile compressed by gltfpack and
//! gltf-pipeline (the graphic engine's `data/`) against the b3dm.

#[path = "tiles3d/sog_file.rs"]
mod sog_file;

use glam::{DMat4, DVec3};
use isard_graphic_engine::formats::draco;
use isard_layers::city::tiles3d::content::{Mesh, decode, draco_requests};
use isard_layers::city::tiles3d::task;
use serde_json::{Value as Json, json};

/// The samples decoded, by file name in `data/tiles3d` (the glb in the graphic engine's `data/`)
const SAMPLES: [&str; 18] = [
    "lille_L11_00.b3dm",
    "instancedOrientation.i3dm",
    "instancedQuantized.i3dm",
    "instancedScaleNonUniform.i3dm",
    "instancedWithBatchTable.i3dm",
    "composite.cmpt",
    "compositeOfComposite.cmpt",
    "compositeOfInstanced.cmpt",
    "pointCloudConstantColor.pnts",
    "pointCloudDraco.pnts",
    "pointCloudNoColor.pnts",
    "pointCloudNormals.pnts",
    "pointCloudNormalsOctEncoded.pnts",
    "pointCloudQuantizedOctEncoded.pnts",
    "pointCloudRGB.pnts",
    "pointCloudRGB565.pnts",
    "pointCloudRGBA.pnts",
    "lille_draco.glb",
];

fn root() -> String {
    format!("{}/../../..", env!("CARGO_MANIFEST_DIR"))
}

/// The bytes of a sample
fn sample(file: &str) -> Vec<u8> {
    let folder = if std::path::Path::new(file).extension().is_some_and(|e| e == "glb") {
        "../../technique/graphic-engine/data"
    } else {
        "data/tiles3d"
    };

    std::fs::read(format!("{}/{folder}/{file}", env!("CARGO_MANIFEST_DIR"))).expect("a sample")
}

/// The Lille tile, as a b3dm
fn lille() -> Mesh {
    decode(&sample("lille_L11_00.b3dm"), &DMat4::IDENTITY, true, &[], &[]).expect("the tile")
}

/// The Lille tile's `RTC_CENTER`: its glb were extracted from the b3dm without it, given back as the tile transform
fn lille_rtc() -> DMat4 {
    DMat4::from_translation(DVec3::new(
        4_056_896.270_481_2,
        202_047.449_822_138,
        4_900_910.163_547_64,
    ))
}

/// FNV-1a of `bytes`, in hexadecimal
fn checksum(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });

    format!("{hash:016x}")
}

/// The checksum of numbers' little-endian bytes
fn of_f32(values: &[f32]) -> String {
    checksum(&values.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>())
}

/// Numbers computed through `exp` and `ln`, whose last bit differs from one platform's libm to another's: their sum
/// and the sum of their squares, compared within a tolerance rather than byte for byte
fn moments(values: &[f32]) -> Json {
    let sum: f64 = values.iter().map(|&v| f64::from(v)).sum();
    let squares: f64 = values.iter().map(|&v| f64::from(v) * f64::from(v)).sum();

    json!([sum, squares])
}

/// Two `moments` within a relative 1e-6: the same numbers but for their last bits
fn same_moments(a: &Json, b: &Json) -> bool {
    let (Some(a), Some(b)) = (a.as_array(), b.as_array()) else {
        return false;
    };

    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| match (a.as_f64(), b.as_f64()) {
            (Some(a), Some(b)) => (a - b).abs() <= 1e-6 * a.abs().max(b.abs()).max(1.0),
            _ => false,
        })
}

/// What a decoded tile is, as checksums of its bytes
fn described(mesh: &Mesh) -> Json {
    let anchor = mesh.anchor.to_array();
    let primitives: Vec<Json> = mesh
        .primitives
        .iter()
        .map(|p| {
            json!({
                "vertices": p.positions.len() / 3,
                "positions": of_f32(&p.positions),
                "uvs": of_f32(&p.uvs),
                "indices": [p.indices.len(), checksum(&p.indices.iter().flat_map(|i| i.to_le_bytes()).collect::<Vec<_>>())],
                "features": p.features.as_deref().map(of_f32),
                "image": p.image,
                "color": of_f32(&p.color),
            })
        })
        .collect();
    let images: Vec<Json> = mesh
        .images
        .iter()
        .map(|(bytes, mime)| json!([mime, bytes.len(), checksum(bytes)]))
        .collect();
    let points: Vec<Json> = mesh
        .points
        .iter()
        .map(|p| {
            json!({
                "count": p.colors.len(),
                "positions": of_f32(&p.positions),
                "colors": checksum(p.colors.as_flattened()),
                "normals": of_f32(p.normals.as_flattened()),
            })
        })
        .collect();
    let properties = mesh.properties.as_ref().map(|p| {
        json!({
            "names": p.names,
            "features": p.features.len(),
            "values": checksum(format!("{:?}", p.features).as_bytes()),
        })
    });

    json!({
        "anchor": checksum(&anchor.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>()),
        "primitives": primitives,
        "images": images,
        "points": points,
        "splats": mesh.splats.len(),
        "properties": properties,
    })
}

/// What a decoded tile's splats are, as checksums of their bytes, piece by piece
fn described_splats(mesh: &Mesh) -> Json {
    let pieces: Vec<Json> = mesh
        .splats
        .iter()
        .map(|s| {
            json!({
                "count": s.colors.len(),
                "positions": moments(&s.positions),
                "covariances": moments(s.covariances.as_flattened()),
                "colors": checksum(s.colors.as_flattened()),
            })
        })
        .collect();

    json!({
        "anchor": checksum(&mesh.anchor.to_array().iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>()),
        "pieces": pieces,
    })
}

/// Each sample decoded as the native engine decodes it (y up, at the identity), or its error
fn cases() -> Json {
    SAMPLES
        .iter()
        .map(|&file| {
            // A sample refused (an i3dm whose glTF is by URL) is recorded with its error
            let decoded = task::decode(&sample(file), &DMat4::IDENTITY, true)
                .map_or_else(|error| json!({ "error": error }), |mesh| described(&mesh));

            (file.to_owned(), decoded)
        })
        .collect::<serde_json::Map<_, _>>()
        .into()
}

/// A decoded tile's description without its anchor and positions
fn without_positions(case: &Json) -> Json {
    let mut case = case.clone();

    if let Some(case) = case.as_object_mut() {
        case.remove("anchor");
    }
    for primitive in case["primitives"].as_array_mut().into_iter().flatten() {
        primitive.as_object_mut().map(|p| p.remove("positions"));
    }

    case
}

/// Every sample as recorded on the former reader; those whose numbers this crate's tests read otherwise as stated in
/// the fixture (`float_roundtrip`): their anchor and positions only
#[test]
fn the_contents_decode_as_recorded() {
    let path = format!("{}/tests/fixtures/tiles3d-contents.json", root());
    let cases = cases();
    let fixture: Json = serde_json::from_str(&std::fs::read_to_string(&path).expect("fixture")).expect("JSON");
    let recorded = fixture["cases"].as_object().expect("cases");
    let stated = &fixture["float_roundtrip"]["cases"];

    assert_eq!(recorded.len(), SAMPLES.len());
    for (name, recorded) in recorded {
        let expected = match stated.get(name) {
            Some(stated) => {
                assert_eq!(without_positions(stated), without_positions(recorded), "{name}");
                stated
            }
            None => recorded,
        };

        assert!(
            &cases[name] == expected,
            "{name}: the content decodes otherwise than recorded: {}",
            cases[name]
        );
    }
}

/// A SOG file's splats, as the former decoder gave them for the same file (`sog`, recorded in the fixture)
#[test]
fn a_sog_file_decodes_as_recorded() {
    let path = format!("{}/tests/fixtures/tiles3d-contents.json", root());
    let fixture: Json = serde_json::from_str(&std::fs::read_to_string(&path).expect("fixture")).expect("JSON");
    let mesh = decode(&sog_file::sog(64), &DMat4::IDENTITY, true, &[], &[]).expect("the SOG file");

    let (described, recorded) = (described_splats(&mesh), &fixture["sog"]["splats"]);

    assert_eq!(mesh.splats.iter().map(|s| s.colors.len()).sum::<usize>(), 64 * 64);
    assert_eq!(described["anchor"], recorded["anchor"]);
    for (piece, recorded) in described["pieces"]
        .as_array()
        .expect("pieces")
        .iter()
        .zip(recorded["pieces"].as_array().expect("pieces"))
    {
        assert_eq!(
            (&piece["count"], &piece["colors"]),
            (&recorded["count"], &recorded["colors"])
        );
        assert!(
            same_moments(&piece["positions"], &recorded["positions"])
                && same_moments(&piece["covariances"], &recorded["covariances"]),
            "the SOG file decodes otherwise than recorded: {piece}"
        );
    }
}

/// The same tile compressed by gltfpack: meshopt alone, meshopt with 14-bit quantization, with the exponential
/// filter (`EXT_meshopt_compression`, `KHR_mesh_quantization`, `KHR_texture_transform`)
#[test]
fn meshopt_variants_decode_like_the_original() {
    let original = lille();
    let o = &original.primitives[0];

    for (name, bytes, tolerance) in [
        ("noq", sample("lille_noq.glb"), 0.01),
        ("q", sample("lille_q.glb"), 0.6),
        ("vpf", sample("lille_vpf.glb"), 0.6),
    ] {
        let mesh = decode(&bytes, &lille_rtc(), true, &[], &[]).unwrap();
        let p = &mesh.primitives[0];

        assert_eq!(p.indices.len(), o.indices.len());
        assert!(p.image.is_some());

        let shift = mesh.anchor - original.anchor;
        let at = |positions: &[f32], i: u32| {
            let i = i as usize * 3;

            DVec3::new(
                f64::from(positions[i]),
                f64::from(positions[i + 1]),
                f64::from(positions[i + 2]),
            )
        };

        // Every decoded triangle has a counterpart in the original within the quantization step
        for t in p.indices.as_chunks::<3>().0 {
            let corners = t.map(|i| at(&p.positions, i) + shift);
            let matched = o.indices.as_chunks::<3>().0.iter().any(|u| {
                corners
                    .iter()
                    .all(|c| u.iter().any(|&j| (at(&o.positions, j) - *c).length() < tolerance))
            });

            if !matched {
                let nearest = corners.map(|c| {
                    (0..o.positions.len() as u32 / 3)
                        .map(|j| (at(&o.positions, j) - c).length())
                        .fold(f64::MAX, f64::min)
                });

                panic!("{name}: triangle {t:?} without counterpart, nearest original vertices {nearest:?}");
            }
        }

        // Same texture coordinates range once the texture transform is applied
        let range = |uvs: &[f32]| uvs.iter().fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
        let (a, b) = (range(&p.uvs), range(&o.uvs));

        assert!((a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3, "{a:?} vs {b:?}");
    }
}

/// The tile compressed with Draco (gltf-pipeline): its geometry is decoded outside (workers), then given back
#[test]
fn draco_primitives_are_requested_then_used() {
    let bytes = sample("lille_draco.glb");
    let requests = draco_requests(&bytes).unwrap();

    assert_eq!(requests.len(), 1);

    let r = &requests[0];

    assert_eq!((r.mesh, r.primitive, r.position, r.uv), (0, 0, 0, Some(1)));
    assert!(r.data.len() > 100);
    // Without the decoded geometry, the tile cannot be built
    assert!(decode(&bytes, &DMat4::IDENTITY, true, &[], &[]).is_err());

    // With it (here a single triangle standing in for the Draco output), the usual path applies
    let geometry = draco::Geometry {
        mesh: 0,
        primitive: 0,
        positions: vec![0.0, 0.0, 0.0, 10.0, 0.0, 0.0, 0.0, 10.0, 0.0],
        uvs: vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0],
        indices: vec![0, 1, 2],
        ..draco::Geometry::default()
    };
    let mesh = decode(&bytes, &DMat4::IDENTITY, true, &[geometry], &[]).unwrap();

    assert_eq!(*mesh.primitives[0].indices, [0, 1, 2]);
    assert!(mesh.primitives[0].image.is_some());
}

/// The tile with a KTX2 texture (`KHR_texture_basisu`): the KTX2 image is the one handed over
#[test]
fn basisu_textures_prefer_the_ktx2_image() {
    let mesh = decode(&sample("lille_ktx2.glb"), &DMat4::IDENTITY, true, &[], &[]).unwrap();
    let (bytes, mime) = &mesh.images[mesh.primitives[0].image.unwrap()];

    assert_eq!(mime, "image/ktx2");
    assert_eq!(&bytes[..12], b"\xabKTX 20\xbb\r\n\x1a\n");
}

/// The Lille tile compressed by gltf-pipeline, its Draco decoded here: as many triangles as the original, its
/// texture coordinates kept, its extent within Draco's quantization of the original's
#[test]
fn a_draco_tile_decodes_like_the_original() {
    let original = lille();
    let mesh = task::decode(&sample("lille_draco.glb"), &lille_rtc(), true).unwrap();
    let (p, o) = (&mesh.primitives[0], &original.primitives[0]);

    assert_eq!(p.indices.len(), o.indices.len());
    assert!(p.image.is_some());

    let bounds = |positions: &[f32], shift: DVec3| {
        positions
            .as_chunks::<3>()
            .0
            .iter()
            .fold((DVec3::splat(f64::MAX), DVec3::splat(f64::MIN)), |(lo, hi), p| {
                let v = DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2])) + shift;

                (lo.min(v), hi.max(v))
            })
    };
    let (a, b) = (
        bounds(&p.positions, mesh.anchor - original.anchor),
        bounds(&o.positions, DVec3::ZERO),
    );

    // gltf-pipeline's 14-bit quantization of a tile 8 km across: a step of about half a metre
    let step = (b.1 - b.0).max_element() / f64::from(1 << 14);

    assert!(
        (a.0 - b.0).abs().max_element() < 2.5 * step && (a.1 - b.1).abs().max_element() < 2.5 * step,
        "{a:?} vs {b:?}"
    );
}
