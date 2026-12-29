//! KTX2 images transcoded for each GPU (`formats::ktx2`, feature `ktx2`): three images, byte for byte what Basis
//! Universal's own transcoder gives (`data/ktx2.json`, made by `bun scripts/test/ktx2-fixture.ts`).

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

/// The fixture: each image's levels in each format, as the reference transcodes them
fn fixture() -> Value {
    serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/data/ktx2.json")).unwrap()).unwrap()
}

/// `image` transcoded for a GPU of `formats` is in `format`, its levels those of `expected`
fn assert_transcoded(image: &[u8], formats: Formats, format: TargetFormat, expected: &Value) {
    let transcoded = transcode(image, formats).unwrap();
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

    assert_eq!(transcoded.format, format, "{formats:?}");
    assert_ne!(levels.len(), 0);
    assert_eq!(&Value::from(levels), expected, "{formats:?}: its levels");
}

const NONE: Formats = Formats {
    astc: false,
    bptc: false,
    etc: false,
    s3tc: false,
};
const PHONE: Formats = Formats {
    astc: true,
    etc: true,
    ..NONE
};
const DESKTOP: Formats = Formats {
    bptc: true,
    s3tc: true,
    ..NONE
};

#[test]
fn an_etc1s_image_goes_to_etc_or_s3tc_as_the_reference_transcodes_it() {
    // Never ASTC or BC7, which the transcoder gives wrong colors in (`ktx2::target`)
    let (image, expected) = (image(), &fixture()["lille"]);

    assert_transcoded(&image, PHONE, TargetFormat::Etc1Rgb, &expected["etc1"]);
    assert_transcoded(&image, DESKTOP, TargetFormat::Bc1Rgb, &expected["bc1"]);
    for formats in [Formats { astc: true, ..NONE }, Formats { bptc: true, ..NONE }, NONE] {
        assert_transcoded(&image, formats, TargetFormat::Rgba32, &expected["uncompressed"]);
    }
}

#[test]
fn an_etc1s_image_with_alpha_keeps_it_as_the_reference_transcodes_it() {
    let image = include_bytes!("../data/alpha_etc1s.ktx2");
    let expected = &fixture()["alpha"];

    assert_transcoded(image, PHONE, TargetFormat::Etc2Rgba, &expected["etc2"]);
    assert_transcoded(image, DESKTOP, TargetFormat::Bc3Rgba, &expected["bc3"]);
    assert_transcoded(image, NONE, TargetFormat::Rgba32, &expected["uncompressed"]);
}

#[test]
fn a_uastc_image_goes_to_astc_or_bc7_as_the_reference_transcodes_it() {
    let image = include_bytes!("../data/uastc.ktx2");
    let expected = &fixture()["uastc"];

    assert_transcoded(image, PHONE, TargetFormat::Astc4x4Rgba, &expected["astc"]);
    assert_transcoded(image, DESKTOP, TargetFormat::Bc7Rgba, &expected["bc7"]);
    assert_transcoded(image, NONE, TargetFormat::Rgba32, &expected["uncompressed"]);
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
