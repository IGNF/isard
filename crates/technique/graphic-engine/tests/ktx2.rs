//! KTX2 images transcoded for each GPU (`formats::ktx2`, feature `ktx2`): the Lille tile's image.

#![cfg(feature = "ktx2")]

use isard_graphic_engine::formats::gltf;
use isard_graphic_engine::formats::ktx2::{Format, Formats, transcode};

/// The KTX2 image of the Lille tile (`lille_ktx2.glb`, with the 3D Tiles tests), as `gltf::decode` lists it
fn image() -> Vec<u8> {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../legacy/crates/tiles3d/data/lille_ktx2.glb"
    ))
    .unwrap();
    let mesh = gltf::decode(&bytes, &glam::DMat4::IDENTITY, &[], &[]).unwrap();
    let (bytes, mime) = &mesh.images[0];

    assert_eq!(mime, "image/ktx2");

    bytes.to_vec()
}

#[test]
fn each_gpu_gets_its_format_and_every_level() {
    let image = image();

    for (formats, format, bytes_per_block) in [
        (
            Formats {
                astc: true,
                ..Formats::default()
            },
            Format::Astc4x4,
            16,
        ),
        (
            Formats {
                bptc: true,
                ..Formats::default()
            },
            Format::Bc7,
            16,
        ),
        (
            Formats {
                etc: true,
                ..Formats::default()
            },
            Format::Etc2Rgb,
            8,
        ),
        (
            Formats {
                s3tc: true,
                ..Formats::default()
            },
            Format::Bc1,
            8,
        ),
    ] {
        let transcoded = transcode(&image, formats).unwrap();

        assert_eq!(transcoded.format, format);
        assert!(transcoded.levels.len() > 1);

        for level in &transcoded.levels {
            let blocks = level.width.div_ceil(4) * level.height.div_ceil(4);

            assert_eq!(level.data.len(), blocks as usize * bytes_per_block);
        }
    }

    let rgba = transcode(&image, Formats::default()).unwrap();
    let first = &rgba.levels[0];

    assert_eq!(rgba.format, Format::Rgba8);
    assert_eq!(first.data.len(), (first.width * first.height * 4) as usize);
}

#[test]
fn not_ktx2_is_an_error() {
    assert!(transcode(b"not a KTX2 file", Formats::default()).is_err());
}
