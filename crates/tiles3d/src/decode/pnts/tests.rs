use super::super::{Mesh, decode as decode_tile, draco_requests};
use super::*;
use isard_geodesy::body as geodesy;

const RGB: &[u8] = include_bytes!("../../../tests/data/pointCloudRGB.pnts");

fn points(bytes: &[u8]) -> Mesh {
    decode_tile(bytes, &DMat4::IDENTITY, true, &[], &[]).unwrap()
}

/// The point `i` of a decoded tile, ECEF
fn at(mesh: &Mesh, i: usize) -> DVec3 {
    let p = &mesh.points[0].positions[i * 3..i * 3 + 3];

    mesh.anchor + DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]))
}

/// Cesium's point cloud samples (Apache-2.0): 1000 points in a 10 m sphere off Cape Canaveral
#[test]
fn decodes_positions_and_colors() {
    let mesh = points(RGB);

    assert!(mesh.primitives.is_empty());

    let p = &mesh.points[0];

    assert_eq!((p.positions.len(), p.colors.len(), p.normals.len()), (3000, 1000, 0));

    let center = DVec3::new(1_215_012.882_887_673_8, -4_736_313.051_199_594, 4_081_605.221_260_42);

    for i in 0..1000 {
        assert!((at(&mesh, i) - center).length() < 5.0 + 1e-3);
    }
    assert!(p.colors.iter().all(|c| c[3] == 255));
    assert!(p.colors.iter().any(|c| c[0] != c[1]));

    // y up does not apply to points
    let g = geodesy::from_ecef(mesh.anchor);

    assert!((g.x + 75.6).abs() < 0.5 && (g.y - 40.0).abs() < 1.0, "{g}");
}

#[test]
fn quantized_positions_and_oct_encoded_normals() {
    let plain = points(include_bytes!("../../../tests/data/pointCloudNormals.pnts"));
    let quantized = points(include_bytes!("../../../tests/data/pointCloudQuantizedOctEncoded.pnts"));
    let oct = points(include_bytes!("../../../tests/data/pointCloudNormalsOctEncoded.pnts"));

    // Same sphere: the quantized positions within the quantization step (10 m / 65535)
    for i in [0, 1, 500, 999] {
        assert!((at(&plain, i) - at(&quantized, i)).length() < 1e-3);
    }

    // Normals of unit length pointing out of the sphere, the oct-encoded ones close to the plain
    let center = DVec3::new(1_215_012.882_887_673_8, -4_736_313.051_199_594, 4_081_605.221_260_42);

    for i in [0, 10, 999] {
        let n = DVec3::from(plain.points[0].normals[i].map(f64::from));

        assert!((n.length() - 1.0).abs() < 1e-5);
        assert!(n.dot((at(&plain, i) - center).normalize()) > 0.99);

        let m = DVec3::from(oct.points[0].normals[i].map(f64::from));

        assert!(n.dot(m) > 0.999, "{n} {m}");
    }
}

#[test]
fn rgba_rgb565_constant_and_no_color() {
    let rgb = points(RGB);
    let rgba = points(include_bytes!("../../../tests/data/pointCloudRGBA.pnts"));

    assert!(rgba.points[0].colors.iter().any(|c| c[3] < 255));

    let c565 = points(include_bytes!("../../../tests/data/pointCloudRGB565.pnts"));

    // RGB565 rounds the RGB colors to 5 and 6 bits (a step of 8 or 4)
    for (a, b) in rgb.points[0].colors.iter().zip(&c565.points[0].colors) {
        assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 9), "{a:?} {b:?}");
    }

    let constant = points(include_bytes!("../../../tests/data/pointCloudConstantColor.pnts"));

    assert!(constant.points[0].colors.iter().all(|c| *c == [255, 255, 0, 51]));

    let none = points(include_bytes!("../../../tests/data/pointCloudNoColor.pnts"));

    assert!(none.points[0].colors.iter().all(|c| *c == [255; 4]));
}

#[test]
fn oct_decoding_covers_both_hemispheres() {
    assert_eq!(oct_decode(128, 128).map(|v| (v * 100.0).round()), [0.0, 0.0, 100.0]);

    let n = oct_decode(0, 0);

    assert!((glam::Vec3::from(n).length() - 1.0).abs() < 1e-5 && n[2] < 0.0);
    assert_eq!(oct_decode(255, 128).map(|v| (v * 10.0).round()), [10.0, 0.0, 0.0]);
}

#[test]
fn draco_points_are_requested_then_used() {
    let bytes = include_bytes!("../../../tests/data/pointCloudDraco.pnts");
    let requests = draco_requests(bytes).unwrap();

    assert_eq!(requests.len(), 1);

    let r = &requests[0];

    assert!(r.points);
    assert_eq!((r.position, r.color, r.normal, r.uv), (0, Some(1), Some(2), None));
    assert_eq!(r.data.len(), 15_300);
    assert!(decode_tile(bytes, &DMat4::IDENTITY, true, &[], &[]).is_err());

    // Stand-in output of the Draco module: positions, colors as bytes in floats, normals
    let geometry = DracoGeometry {
        mesh: 0,
        primitive: 0,
        positions: (0..3000).map(|i| (i % 7) as f32).collect(),
        uvs: Vec::new(),
        indices: Vec::new(),
        colors: [255.0, 0.0, 128.0].repeat(1000),
        normals: [0.0, 0.0, 1.0].repeat(1000),
    };
    let mesh = decode_tile(bytes, &DMat4::IDENTITY, true, &[geometry], &[]).unwrap();
    let p = &mesh.points[0];

    assert_eq!(p.colors[5], [255, 0, 128, 255]);
    assert_eq!(p.normals.len(), 1000);
}

#[test]
fn malformed_tables_are_errors() {
    let mut bad = RGB.to_vec();
    // POINTS_LENGTH past the binary body
    let text = String::from_utf8_lossy(&bad[28..28 + 148]).replace("1000", "9000");

    bad[28..28 + 148].copy_from_slice(text.as_bytes());
    assert!(decode_tile(&bad, &DMat4::IDENTITY, true, &[], &[]).is_err());
    assert!(decode_tile(&RGB[..100], &DMat4::IDENTITY, true, &[], &[]).is_err());

    let mut bad = RGB.to_vec();

    bad[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(decode_tile(&bad, &DMat4::IDENTITY, true, &[], &[]).is_err());
}

#[test]
fn mutated_tiles_never_panic() {
    let fixtures: [&[u8]; 4] = [
        RGB,
        include_bytes!("../../../tests/data/pointCloudQuantizedOctEncoded.pnts"),
        include_bytes!("../../../tests/data/pointCloudDraco.pnts"),
        include_bytes!("../../../tests/data/pointCloudRGB565.pnts"),
    ];
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = |n: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;

        (state % n.max(1) as u64) as usize
    };

    for fixture in fixtures {
        for _ in 0..500 {
            let mut bytes = fixture.to_vec();

            for _ in 0..=next(6) {
                let i = next(bytes.len().min(400));

                bytes[i] ^= 1 << next(8);
            }
            if next(4) == 0 {
                bytes.truncate(next(fixture.len()));
            }

            let _ = decode_tile(&bytes, &DMat4::IDENTITY, true, &[], &[]);
            let _ = draco_requests(&bytes);
        }
    }
}
