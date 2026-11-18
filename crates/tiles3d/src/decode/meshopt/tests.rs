use super::*;

#[test]
fn spec_example_of_4_bit_deltas() {
    // Appendix A: 16 deltas in 4-bit sentinel coding, two explicit bytes for elements 3 and 4
    let bytes = [0x17, 0x5f, 0xf0, 0xbc, 0x77, 0xa9, 0x21, 0x00, 0x34, 0xb5];
    let mut reader = Reader {
        data: &bytes,
        at: 0,
        end: bytes.len(),
    };
    let mut deltas = [0u8; 16];

    group_deltas(&mut reader, 2, &mut deltas).unwrap();

    let decoded: Vec<i8> = deltas
        .iter()
        .map(|&d| ((d >> 1) ^ (d & 1).wrapping_neg()) as i8)
        .collect();

    assert_eq!(decoded, [-1, -4, -3, 26, -91, 0, -6, 6, -4, -4, 5, -5, 1, -1, 0, 0]);
    assert_eq!(reader.at, bytes.len());
}

#[test]
fn exponential_filter() {
    // e = -2, m = 6: 1.5
    let mut data = ((-2i32 << 24) | 6).to_le_bytes().to_vec();

    exponential(&mut data);
    assert_eq!(f32::from_le_bytes([data[0], data[1], data[2], data[3]]), 1.5);
}

#[test]
fn index_sequence_with_two_baselines() {
    // 5, then 7 on baseline 0 (delta +5, +2), then 3 on baseline 1 (+3)
    let zig = |delta: i32, baseline: u32| (((delta << 1) ^ (delta >> 31)) as u32) << 1 | baseline;
    let mut data = vec![0xd1];

    for v in [zig(5, 0), zig(2, 0), zig(3, 1)] {
        data.push(v as u8);
    }
    data.extend([0; 4]);

    let out = index_sequence(&data, 3, 4).unwrap();
    let values: Vec<u32> = out.as_chunks::<4>().0.iter().map(|&c| u32::from_le_bytes(c)).collect();

    assert_eq!(values, [5, 7, 3]);
}

#[test]
fn corrupt_streams_are_errors() {
    assert!(vertex_buffer(&[0xa0, 1, 2], 10, 4).is_err());
    assert!(index_buffer(&[0xe1], 3, 2).is_err());
    assert!(
        decode(&View {
            data: &[0x00; 64],
            count: 4,
            stride: 4,
            mode: Mode::Attributes,
            filter: Filter::None
        })
        .is_err()
    );
}

/// Encodes one group of 16 deltas in the given mode (0: zeros, 1: 2-bit, 2: 4-bit, 3: raw)
fn encode_group(deltas: &[u8], bits: u8, out: &mut Vec<u8>) {
    match bits {
        0 => {}
        3 => out.extend_from_slice(deltas),
        _ => {
            let width = if bits == 1 { 2 } else { 4 };
            let sentinel = (1u8 << width) - 1;
            let mut packed = vec![0u8; 2 * width];
            let mut extra = Vec::new();

            for (i, &d) in deltas.iter().enumerate() {
                let v = if d >= sentinel {
                    extra.push(d);

                    sentinel
                } else {
                    d
                };
                let bit = i * width;

                packed[bit / 8] |= v << (8 - width - bit % 8);
            }
            out.extend(packed);
            out.extend(extra);
        }
    }
}

/// A reference encoder of the attribute stream (the decoder read backwards), each group in its smallest mode
fn encode_vertices(data: &[u8], count: usize, stride: usize) -> Vec<u8> {
    let mut out = vec![0xa0];
    let max_block = ((8192 / stride) & !15).min(256);
    let mut last = data[..stride].to_vec();
    let mut offset = 0;

    while offset < count {
        let block = max_block.min(count - offset);
        let groups = block.div_ceil(16);

        for byte in 0..stride {
            let mut deltas = vec![0u8; groups * 16];
            let mut previous = last[byte];

            for i in 0..block {
                let value = data[(offset + i) * stride + byte];
                let delta = value.wrapping_sub(previous) as i8;

                // Zigzag
                deltas[i] = ((delta << 1) ^ (delta >> 7)) as u8;
                previous = value;
            }
            last[byte] = previous;

            let mut header = vec![0u8; groups.div_ceil(4)];
            let mut body = Vec::new();

            for (group, chunk) in deltas.chunks(16).enumerate() {
                let bits = (0..4u8)
                    .min_by_key(|&bits| {
                        if bits == 0 && chunk.iter().any(|&d| d != 0) {
                            return usize::MAX;
                        }

                        let mut v = Vec::new();

                        encode_group(chunk, bits, &mut v);

                        v.len()
                    })
                    .unwrap();

                header[group / 4] |= bits << ((group % 4) * 2);
                encode_group(chunk, bits, &mut body);
            }
            out.extend(header);
            out.extend(body);
        }
        offset += block;
    }
    // Tail: the baseline, padded to 32 bytes
    out.extend(std::iter::repeat_n(0, stride.max(32) - stride));
    out.extend_from_slice(&data[..stride]);

    out
}

#[test]
fn attributes_over_several_blocks_round_trip() {
    // 1000 vertices of 12 bytes (blocks of 256): smooth values (small deltas), noise (raw groups), constants
    let (count, stride) = (1000, 12);
    let mut r = 12_345u32;
    let data: Vec<u8> = (0..count * stride)
        .map(|i| {
            r = r.wrapping_mul(1_103_515_245).wrapping_add(12_345);

            match i % stride {
                0..4 => (i / stride / 3) as u8,
                4..8 => (r >> 16) as u8,
                _ => 7,
            }
        })
        .collect();
    let encoded = encode_vertices(&data, count, stride);
    let view = |data: &[u8], count: usize| {
        decode(&View {
            data,
            count,
            stride,
            mode: Mode::Attributes,
            filter: Filter::None,
        })
    };

    assert_eq!(view(&encoded, count).unwrap(), data);
    // Far more vertices than encoded: errors, never a huge allocation
    assert!(view(&encoded, usize::MAX / 2).is_err());
    assert!(view(&encoded, 1 << 40).is_err());

    // Truncated or flipped streams: errors or garbage, never a panic
    for cut in (0..encoded.len()).step_by(7) {
        let _ = view(&encoded[..cut], count);
        let mut flipped = encoded.clone();

        flipped[cut] ^= 0x5a;

        let _ = view(&flipped, count);
    }
}

#[test]
fn octahedral_filter() {
    // 8-bit: +z, +x and -z (folded corner); 16-bit: +y
    let mut data = vec![0, 0, 127, 0, 127, 0, 127, 0, 127, 127, 127, 0];

    octahedral(&mut data, 4).unwrap();

    let signed: Vec<i8> = data.iter().map(|&b| b as i8).collect();

    assert_eq!(signed, [0, 0, 127, 0, 127, 0, 0, 0, 0, 0, -127, 0]);

    let mut data: Vec<u8> = [0i16, 32767, 32767, 0].iter().flat_map(|v| v.to_le_bytes()).collect();

    octahedral(&mut data, 8).unwrap();

    let values: Vec<i16> = data.as_chunks::<2>().0.iter().map(|&c| i16::from_le_bytes(c)).collect();

    assert_eq!(values, [0, 32767, 0, 0]);
    assert!(octahedral(&mut [0; 12], 12).is_err());
}

#[test]
fn quaternion_filter() {
    // Identity, then 90° about z, the largest component (w, index 3) dropped; scale 32767 in the high bits
    let one = 32767i16;
    let w = one | 3;
    let mut data: Vec<u8> = [0, 0, 0, w, 0, 0, one, w]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();

    quaternion(&mut data, 8).unwrap();

    let values: Vec<i16> = data.as_chunks::<2>().0.iter().map(|&c| i16::from_le_bytes(c)).collect();

    assert_eq!(values[..4], [0, 0, 0, 32767]);

    let h = (std::f32::consts::FRAC_1_SQRT_2 * 32767.0).round() as i16;

    assert_eq!(values[4..], [0, 0, h, h]);

    // The dropped component is the first one: the others shift
    let mut data: Vec<u8> = [0i16, 0, 0, (one & !3)].iter().flat_map(|v| v.to_le_bytes()).collect();

    quaternion(&mut data, 8).unwrap();

    let values: Vec<i16> = data.as_chunks::<2>().0.iter().map(|&c| i16::from_le_bytes(c)).collect();

    assert_eq!(values, [32767, 0, 0, 0]);
}

#[test]
fn index_strides_and_filters_are_checked() {
    // Deltas +1, +2, +3 on baseline 0
    let data = [0xd1, 4, 8, 12, 0, 0, 0, 0];
    let view = |stride: usize, filter: Filter, count: usize| {
        decode(&View {
            data: &data,
            count,
            stride,
            mode: Mode::Indices,
            filter,
        })
    };

    // 16-bit output for stride 2
    assert_eq!(view(2, Filter::None, 3).unwrap(), [1, 0, 3, 0, 6, 0]);
    assert_eq!(view(4, Filter::None, 3).unwrap().len(), 12);
    assert!(view(3, Filter::None, 3).is_err());
    assert!(view(8, Filter::None, 3).is_err());
    assert!(view(4, Filter::Exponential, 3).is_err());
    // More indices than the stream can hold
    assert!(view(4, Filter::None, 1 << 40).is_err());
    assert!(index_buffer(&[0xe1; 20], 1 << 40, 4).is_err());
}
