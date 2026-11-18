use super::*;

const PARIS: &[u8] = include_bytes!("../../tests/data/paris_header.bin");

#[test]
fn reads_the_header_of_lidar_hd() {
    let h = Header::parse(PARIS).unwrap();

    assert_eq!(h.version, (1, 4));
    assert_eq!((h.point_format, h.record_length), (6, 30));
    assert_eq!((h.header_size, h.point_data_offset, h.vlr_count), (375, 1418, 3));
    assert_eq!(h.scale, [0.01; 3]);
    assert_eq!(h.min[..2], [652_000.0, 6_861_000.0]);
    assert_eq!(h.max[..2], [653_000.0, 6_862_000.0]);
    assert_eq!(h.point_count, 15_511_179);

    let vlrs = h.vlrs(PARIS).unwrap();
    let ids: Vec<(&str, u16)> = vlrs.iter().map(|v| (v.user.as_str(), v.record)).collect();

    assert_eq!(ids, [("copc", 1), ("laszip encoded", 22204), ("LASF_Projection", 2112)]);
    assert_eq!(vlrs[0].data.len(), 160);
}

#[test]
fn truncated_or_foreign_bytes_are_errors() {
    assert!(Header::parse(b"LASF").is_err());
    assert!(Header::parse(&PARIS[..300]).is_err());
    assert!(Header::parse(b"PK\x03\x04 and so on").is_err());

    let h = Header::parse(PARIS).unwrap();

    // The VLRs cut short
    assert!(h.vlrs(&PARIS[..1000]).is_err());

    // A VLR length running past the point data
    let mut bad = PARIS.to_vec();

    bad[375 + 20..375 + 22].copy_from_slice(&u16::MAX.to_le_bytes());
    assert!(h.vlrs(&bad).is_err());

    // Another version, a scale of zero
    let mut bad = PARIS.to_vec();

    bad[24] = 2;
    assert!(Header::parse(&bad).is_err());

    let mut bad = PARIS.to_vec();

    bad[131..139].copy_from_slice(&0.0f64.to_le_bytes());
    assert!(Header::parse(&bad).is_err());
}
