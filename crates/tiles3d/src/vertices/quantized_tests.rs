use super::*;
use crate::decode::Primitive;

fn primitive(positions: Vec<f32>, uvs: Vec<f32>) -> Primitive {
    Primitive {
        positions,
        uvs: uvs.into(),
        indices: Vec::new().into(),
        image: None,
        color: [1.0; 4],
        features: None,
        skin: None,
        morph: None,
    }
}

/// A vertex back from its words, as `tiles3d.wgsl` reads it
fn back(q: &Quantization, words: &[u32]) -> [f32; 5] {
    let &[a, b, c] = words else { unreachable!() };
    let x = a & POSITION_MAX;
    let y = (a >> POSITION_BITS) | ((b << (32 - POSITION_BITS)) & POSITION_MAX);
    let z = b >> (2 * POSITION_BITS - 32);
    let [u, v] = [c & 0xffff, c >> 16].map(|n| n as f32 / f32::from(u16::MAX));

    [
        q.min[0] + x as f32 * q.step[0],
        q.min[1] + y as f32 * q.step[1],
        q.min[2] + z as f32 * q.step[2],
        q.uv_min[0] + u * q.uv_range[0],
        q.uv_min[1] + v * q.uv_range[1],
    ]
}

#[test]
fn a_tile_of_ten_kilometres_back_within_five_millimetres() {
    let a = primitive(vec![-5000.0, 12.5, -40.0, 4999.0, 3.25, 60.0], vec![0.0, 1.0, 1.0, 0.0]);
    let b = primitive(
        vec![1234.567, -4321.0, 0.004, 5000.0, 5000.0, -59.9],
        vec![0.25, 0.75, 2.0, -1.0],
    );
    let q = Quantization::of([&a, &b]);

    for p in [&a, &b] {
        let words = q.quantized(p);

        assert_eq!(words.len() * 4, p.positions.len() / 3 * QUANTIZED_STRIDE);
        for (i, vertex) in words.as_chunks::<3>().0.iter().enumerate() {
            let got = back(&q, vertex);

            for k in 0..3 {
                assert!((got[k] - p.positions[i * 3 + k]).abs() < 0.005, "{got:?} {k}");
            }
            for k in 0..2 {
                assert!(
                    (got[3 + k] - p.uvs[i * 2 + k]).abs() < 3.0 / 65_535.0 * 3.0,
                    "{got:?} {k}"
                );
            }
        }
    }
}

#[test]
fn a_flat_tile_and_its_array_back() {
    let flat = primitive(vec![1.0, 2.0, 3.0, 4.0, 2.0, 3.0], vec![0.5, 0.5, 0.5, 0.5]);
    let q = Quantization::of([&flat]);

    assert_eq!(q.step[1], 1.0);
    assert_eq!(q.uv_range, [1.0, 1.0]);
    assert_eq!(Quantization::from_slice(&q.to_array()), Some(q));
    assert_eq!(Quantization::from_slice(&[0.0; 9]), None);
    assert_eq!(back(&q, &q.quantized(&flat)[3..]), [4.0, 2.0, 3.0, 0.5, 0.5]);
}
