//! KTX2 images transcoded for each GPU (`formats::ktx2`, feature `ktx2`): the Lille tile's image, byte for byte what
//! Basis Universal's own transcoder gives (`data/ktx2.json`, made by `bun scripts/test/ktx2-fixture.ts`).

#![cfg(feature = "ktx2")]

use basisu::TargetFormat;
use isard_graphic_engine::formats::gltf;
use isard_graphic_engine::formats::ktx2::{Formats, transcode};
use serde_json::Value;

/// The KTX2 image of the Lille tile (`data/lille_ktx2.glb`), as `gltf::decode` lists it
fn image() -> Vec<u8> {
    let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/data/lille_ktx2.glb")).unwrap();
    let mesh = gltf::decode(&bytes, &glam::DMat4::IDENTITY, &[], &[]).unwrap();
    let (bytes, mime) = &mesh.images[0];

    assert_eq!(mime, "image/ktx2");

    bytes.to_vec()
}

/// FNV-1a of `bytes`, 32 bits, as the fixture's script computes it
fn fingerprint(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811c_9dc5, |hash, &byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    })
}

#[test]
fn each_gpu_gets_its_format_and_the_bytes_the_reference_transcodes() {
    let fixture: Value =
        serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/data/ktx2.json")).unwrap())
            .unwrap();
    let image = image();
    let none = Formats::default();

    // An image compressed as ETC1S: never ASTC or BC7, which the transcoder gives wrong colors in (`ktx2::target`)
    for (gpu, formats, format, name) in [
        (
            "a phone's or Apple's",
            Formats {
                astc: true,
                etc: true,
                ..none
            },
            TargetFormat::Etc1Rgb,
            "etc1",
        ),
        (
            "a desktop's",
            Formats {
                bptc: true,
                s3tc: true,
                ..none
            },
            TargetFormat::Bc1Rgb,
            "bc1",
        ),
        (
            "ASTC alone",
            Formats { astc: true, ..none },
            TargetFormat::Rgba32,
            "uncompressed",
        ),
        (
            "BC7 alone",
            Formats { bptc: true, ..none },
            TargetFormat::Rgba32,
            "uncompressed",
        ),
        ("no block format", none, TargetFormat::Rgba32, "uncompressed"),
    ] {
        let transcoded = transcode(&image, formats).unwrap();
        let levels: Vec<Value> = transcoded
            .levels
            .iter()
            .map(|level| {
                serde_json::json!({
                    "width": level.width,
                    "height": level.height,
                    "fingerprint": fingerprint(&level.data),
                })
            })
            .collect();

        assert_eq!(transcoded.format, format, "{gpu}");
        assert_eq!(Value::from(levels), fixture["formats"][name], "{gpu}: its levels");
    }
}

#[test]
fn not_ktx2_is_an_error() {
    assert!(transcode(b"not a KTX2 file", Formats::default()).is_err());
}

#[test]
fn a_file_that_says_it_has_no_level_is_an_error() {
    let mut image = image();

    // `levelCount`: 0 asks the reader to make the levels, which KTX 2.0 (3.7) does not allow a block format
    image[40..44].fill(0);
    assert!(transcode(&image, Formats::default()).is_err());
}
