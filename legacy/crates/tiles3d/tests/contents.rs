//! What a 3D tile's content decodes into, against its characterization (`tests/fixtures/tiles3d-contents.json`,
//! recorded on `isard_tiles3d::decode` before it moves to `isard-layers::city::tiles3d`, slice 20): for the b3dm, i3dm,
//! cmpt and pnts samples of `legacy/crates/tiles3d/data` (`CesiumGS`'s), the anchor, each primitive's vertices, indices,
//! uvs, features, image and color, the images, the points and the features' properties, as checksums of their exact
//! bytes. The new reader must give the same bytes; an intended difference is written next to its case.
//! `ISARD_RECORD_CONTENTS=1` writes the fixture again.

#![cfg(feature = "native")]

use glam::DMat4;
use isard_tiles3d::decode::{Mesh, decode_here};
use serde_json::{Value as Json, json};

/// The samples decoded, by file name in `legacy/crates/tiles3d/data`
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

/// Each sample decoded as the native engine decodes it (y up, at the identity), or its error
fn cases() -> Json {
    SAMPLES
        .iter()
        .map(|&file| {
            let bytes = std::fs::read(format!("{}/legacy/crates/tiles3d/data/{file}", root())).expect("a sample");
            // A sample refused (an i3dm whose glTF is by URL) is recorded with its error
            let decoded = decode_here(&bytes, &DMat4::IDENTITY, true)
                .map_or_else(|error| json!({ "error": error }), |mesh| described(&mesh));

            (file.to_owned(), decoded)
        })
        .collect::<serde_json::Map<_, _>>()
        .into()
}

#[test]
fn the_contents_decode_as_recorded() {
    let path = format!("{}/tests/fixtures/tiles3d-contents.json", root());
    let cases = cases();

    if std::env::var_os("ISARD_RECORD_CONTENTS").is_some() {
        let text = serde_json::to_string_pretty(&json!({ "cases": cases })).expect("JSON");

        std::fs::write(&path, text + "\n").expect("fixture written");
    }

    let fixture: Json = serde_json::from_str(&std::fs::read_to_string(&path).expect("fixture")).expect("JSON");
    let recorded = fixture["cases"].as_object().expect("cases");

    assert_eq!(recorded.len(), SAMPLES.len());
    for (name, recorded) in recorded {
        assert!(
            &cases[name] == recorded,
            "{name}: the content decodes otherwise than recorded"
        );
    }
}
