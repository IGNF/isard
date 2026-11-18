use super::*;
use glam::DVec3;

/// A grid where the CRS is ECEF itself around the origin: base = (x, y, 0), up = z
fn identity() -> Grid {
    let nodes = Grid::nodes([0.0, 0.0], [100.0, 100.0], 2);

    Grid {
        min: [0.0, 0.0],
        max: [100.0, 100.0],
        side: 2,
        vertical_scale: 1.0,
        base: nodes.iter().map(|&[x, y]| DVec3::new(x, y, 0.0)).collect(),
        up: vec![DVec3::Z; 4],
    }
}

fn record(format: u8, x: i32, rgb: [u16; 3]) -> Vec<u8> {
    let mut r = vec![0u8; [30, 36, 38][usize::from(format - 6)]];

    r[0..4].copy_from_slice(&x.to_le_bytes());
    r[4..8].copy_from_slice(&200i32.to_le_bytes());
    r[8..12].copy_from_slice(&(-50i32).to_le_bytes());
    r[12..14].copy_from_slice(&999u16.to_le_bytes());
    r[14] = 0x32;
    r[16] = 6;
    if format >= 7 {
        for (i, c) in rgb.iter().enumerate() {
            r[30 + 2 * i..32 + 2 * i].copy_from_slice(&c.to_le_bytes());
        }
    }

    r
}

fn layout(format: u8) -> Layout {
    Layout {
        format,
        record_length: [30, 36, 38][usize::from(format - 6)],
        scale: [0.1; 3],
        offset: [10.0, 0.0, 5.0],
    }
}

#[test]
fn records_become_vertices() {
    let records = [record(7, 100, [65535, 32768, 0]), record(7, 300, [256, 0, 0])].concat();
    let v = vertices(&records, &layout(7), &identity()).unwrap();

    assert_eq!(v.len(), 2 * STRIDE);

    let f = |at: usize| f32::from_le_bytes(v[at..at + 4].try_into().unwrap());

    // x = 100 × 0.1 + 10, y = 20, z = -5 + 5
    assert_eq!([f(0), f(4), f(8)], [20.0, 20.0, 0.0]);
    assert_eq!(&v[COLOR..COLOR + 4], &[255, 128, 0, 6]);
    assert_eq!(u16::from_le_bytes([v[INTENSITY], v[INTENSITY + 1]]), 999);
    assert_eq!(&v[RETURNS..RETURNS + 2], &[2, 3]);
    assert_eq!(f(STRIDE), 40.0);
}

#[test]
fn colors_on_8_bits_are_kept() {
    let records = [record(8, 0, [200, 100, 50]), record(8, 1, [255, 0, 0])].concat();
    let v = vertices(&records, &layout(8), &identity()).unwrap();

    assert_eq!(&v[COLOR..COLOR + 3], &[200, 100, 50]);

    // Without colors: white
    let v = vertices(&record(6, 0, [0; 3]), &layout(6), &identity()).unwrap();

    assert_eq!(&v[COLOR..COLOR + 4], &[255, 255, 255, 6]);
}

#[test]
fn layouts_are_checked() {
    let l = layout(7);

    assert_eq!(Layout::parse(&l.numbers()).unwrap(), l);
    assert!(Layout::parse(&[5.0, 30.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0]).is_err());
    assert!(Layout::parse(&[7.0, 30.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0]).is_err());
    assert!(Layout::parse(&[7.0, 36.0, f64::NAN, 1.0, 1.0, 0.0, 0.0, 0.0]).is_err());
    assert!(Layout::parse(&[7.0, 36.0]).is_err());
    assert!(vertices(&[0; 31], &layout(6), &identity()).is_err());
}
