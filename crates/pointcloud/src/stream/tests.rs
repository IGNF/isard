use super::*;

#[test]
fn styles_take_the_page_s_numbers() {
    let s = Style::parse(&[
        2.0,
        3.0,
        10.0,
        0.0,
        1.0,
        1.5,
        2.0,
        30.0,
        90.0,
        f64::NAN,
        f64::NAN,
        4.0,
        1e6,
        8.0,
    ]);

    assert_eq!(s.color_by, Some(ColorBy::Elevation));
    assert_eq!((s.size, s.max_size, s.adaptive, s.round), (3.0, 10.0, false, true));
    assert_eq!(s.edl, (1.5, 2.0));
    assert_eq!(s.elevation, [30.0, 90.0]);
    assert!(s.intensity[0].is_nan());
    assert_eq!((s.max_error, s.budget, s.rate), (4.0, 1_000_000, 8.0));

    // Nothing given, or out of range: the defaults
    let d = Style::parse(&[
        -1.0,
        -2.0,
        f64::NAN,
        1.0,
        1.0,
        -1.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        -5.0,
        -1.0,
    ]);

    assert_eq!(d.color_by, None);
    assert_eq!(
        (d.size, d.max_size, d.edl, d.max_error, d.budget, d.rate),
        (2.0, 4.0, (0.0, 1.4), 1.5, 3_000_000, 0.0)
    );
    assert_eq!(Style::parse(&[]).budget, 3_000_000);
}

#[test]
fn the_bucket_holds_requests_to_their_rate() {
    let mut b = Bucket::default();
    // A second's worth at once, then one every 125 ms at 8 a second
    let first: usize = (0..20).filter(|_| b.take(8.0, 1000.0)).count();

    assert_eq!(first, 8);
    assert!(!b.take(8.0, 1100.0));
    assert!(b.take(8.0, 1130.0));
    assert!(!b.take(8.0, 1130.0));
    // No limit
    assert!((0..100).all(|_| b.take(0.0, 0.0)));
}

#[test]
fn an_offset_raises_the_ground_of_the_altitudes() {
    let units = |geoid, offset| Units {
        geoid,
        vertical: 1.0,
        metres: 1.0,
        offset,
    };
    let (lon, lat) = (2.329, 48.8634);

    assert_eq!(units(false, 0.0).ground(lon, lat), 0.0);
    assert_eq!(units(false, -2.5).ground(lon, lat), -2.5);
    // Over the geoid: its height, then the offset
    let geoid = units(true, 0.0).ground(lon, lat);

    assert!(geoid > 40.0 && geoid < 50.0, "{geoid}");
    assert!((units(true, -2.5).ground(lon, lat) - (geoid - 2.5)).abs() < 1e-9);
}

#[test]
fn grids_get_a_node_every_125_metres() {
    assert_eq!(grid_side(10.0), 2);
    assert_eq!(grid_side(250.0), 3);
    assert_eq!(grid_side(1000.0), 9);
    assert_eq!(grid_side(50_000.0), 9);
}

#[test]
fn intensities_range_over_their_bulk() {
    let mut v = Vec::new();

    for i in 0..1000u16 {
        let mut vertex = [0u8; STRIDE];

        vertex[INTENSITY..INTENSITY + 2].copy_from_slice(&(if i == 999 { 60_000 } else { i }).to_le_bytes());
        v.extend(vertex);
    }

    let [lo, hi] = intensity_range(&v).unwrap();

    assert!((lo - 16.0).abs() < 1.0 && (hi - 976.0).abs() < 1.0, "{lo} {hi}");
    assert_eq!(intensity_range(&[]), None);
    assert_eq!(intensity_range(&[0; STRIDE]), Some([0.0, 16.0]));
}
