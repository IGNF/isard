use super::*;

/// The value ecCodes reads at index `k` of the file's order (rows from the south), in our rows from the north
fn at_file(g: &Grid, k: usize) -> f32 {
    let (i, j) = (k % g.width, k / g.width);

    g.values[(g.height - 1 - j) * g.width + i]
}

fn check(file: &[u8], u: ([f32; 3], [f32; 3], f32, f32), v: ([f32; 3], f32, f32)) {
    let grids = read(file).unwrap();

    assert_eq!(grids.len(), 2);

    let [a, b] = &grids[..] else { unreachable!() };

    assert_eq!((a.name.as_str(), b.name.as_str()), ("UGRD", "VGRD"));
    assert_eq!(a.standard_name.as_deref(), Some("eastward_wind"));
    assert_eq!(a.level, Some(("height above ground".into(), 10.0)));
    // 22 October 2026 at 00:00 UTC, 3 hours ahead
    assert_eq!(a.time, Some(1_792_627_200_000.0 + 3.0 * 3_600_000.0));
    assert_eq!((a.width, a.height), (81, 61));
    assert_eq!(a.bounds, [-10.0, 40.0, 10.0, 55.0]);

    let near = |x: f32, y: f32| (x - y).abs() < 2e-3;

    for k in 0..3 {
        assert!(near(at_file(a, k), u.0[k]), "u[{k}] {} {}", at_file(a, k), u.0[k]);
        assert!(
            near(at_file(a, 2000 + k), u.1[k]),
            "u[{}] {}",
            2000 + k,
            at_file(a, 2000 + k)
        );
        assert!(near(at_file(b, k), v.0[k]), "v[{k}] {}", at_file(b, k));
    }
    assert!(near(at_file(a, 81 * 61 - 1), u.2));
    assert!(near(at_file(b, 81 * 61 - 1), v.1));

    let mean = |g: &Grid| g.values.iter().map(|&x| f64::from(x)).sum::<f64>() / g.values.len() as f64;

    assert!((mean(a) - f64::from(u.3)).abs() < 1e-4, "{}", mean(a));
    assert!((mean(b) - f64::from(v.2)).abs() < 1e-4, "{}", mean(b));
}

#[test]
fn simple_packing_is_read_as_ec_codes_reads_it() {
    check(
        include_bytes!("../../tests/data/gfs_europe_simple.grib2"),
        ([-0.4829, -1.0129, -1.3029], [0.3871, -0.1329, 1.7471], 3.7871, 5.44611),
        ([-4.8452, -4.7952, -5.0552], 6.4948, 1.56165),
    );
}

#[test]
fn complex_packing_is_read_as_ec_codes_reads_it() {
    check(
        include_bytes!("../../tests/data/gfs_europe_complex.grib2"),
        ([-0.4804, -1.0117, -1.3007], [0.3868, -0.1367, 1.7462], 3.7852, 5.44613),
        ([-4.842, -4.7952, -5.053], 6.4939, 1.56167),
    );
}

#[test]
fn spatial_differences_of_order_2_are_undone_as_ec_codes_does() {
    check(
        include_bytes!("../../tests/data/gfs_europe_spatial.grib2"),
        ([-0.4804, -1.0117, -1.3007], [0.3868, -0.1367, 1.7462], 3.7852, 5.44613),
        ([-4.842, -4.7952, -5.0608], 6.5017, 1.56161),
    );
}

#[test]
fn a_global_model_s_file_is_read_as_ec_codes_reads_it() {
    // NOAA's GFS every degree, 10 m wind at 0, 6, 12, 18 and 24 hours (the Wind example's): spatial differences
    // of order 2 as the model packs them, rows from the north
    let grids = read(include_bytes!("../../../../examples/wind/gfs-wind-10m.grib2")).unwrap();
    let mean = |g: &Grid| g.values.iter().map(|&x| f64::from(x)).sum::<f64>() / g.values.len() as f64;

    assert_eq!(grids.len(), 10);
    assert_eq!((grids[0].width, grids[0].height), (360, 181));
    assert_eq!(grids[0].bounds, [0.0, -90.0, 359.0, 90.0]);
    assert!((mean(&grids[0]) - 0.19556).abs() < 1e-4, "{}", mean(&grids[0]));
    assert!((grids[0].values[0] - 2.785).abs() < 1e-3 && (grids[0].values[12345] - -1.085).abs() < 1e-3);
    assert_eq!(grids[9].name, "VGRD");
    assert_eq!(grids[9].time, Some(1_792_627_200_000.0 + 24.0 * 3_600_000.0));
    assert!((mean(&grids[9]) - 0.19888).abs() < 1e-4, "{}", mean(&grids[9]));
    assert!((grids[9].values[12345] - 0.308).abs() < 1e-3);
}

#[test]
fn ccsds_packing_is_read_as_ec_codes_reads_it() {
    // Météo-France's AROME, 10 m wind at 18:00 UTC on 24 October 2026 over Brittany (81 × 61 points 0.025°
    // apart), packed by ecCodes with CCSDS as the model packs it (12 bits, preprocessed, blocks of 32, 128 a
    // reference), six points missing in its bitmap
    let grids = read(include_bytes!("../../tests/data/arome_ccsds.grib2")).unwrap();
    let [u, v] = &grids[..] else {
        panic!("{} grids", grids.len())
    };
    let near = |x: f32, y: f32| (x - y).abs() < 1e-4;
    let mean = |g: &Grid| {
        let valid: Vec<f64> = g
            .values
            .iter()
            .filter(|x| x.is_finite())
            .map(|&x| f64::from(x))
            .collect();

        (
            valid.iter().sum::<f64>() / valid.len() as f64,
            g.values.len() - valid.len(),
        )
    };

    assert_eq!((u.name.as_str(), v.name.as_str()), ("UGRD", "VGRD"));
    assert_eq!((u.width, u.height), (81, 61));
    assert_eq!(u.time, Some(1_792_864_800_000.0));
    // Rows from the north as in the file (scanning mode 0)
    assert!(near(u.values[5], 15.84044) && near(u.values[100], 14.84044) && near(u.values[81 * 61 - 1], 9.54356));
    assert!(u.values[0].is_nan() && u.values[30 * 81 + 40].is_nan());
    assert!(near(v.values[5], 9.96261) && near(v.values[100], 10.65011) && near(v.values[81 * 61 - 1], 7.05636));

    let ((mu, missing), (mv, _)) = (mean(u), mean(v));

    assert_eq!(missing, 6);
    assert!(
        (mu - 9.219_525).abs() < 1e-5 && (mv - 6.961_392).abs() < 1e-5,
        "{mu} {mv}"
    );
}

#[test]
fn malformed_messages_are_errors() {
    let file = include_bytes!("../../tests/data/gfs_europe_spatial.grib2");

    // Cut short anywhere: an error or fewer fields, never a panic
    for cut in (0..file.len()).step_by(97) {
        let _ = read(&file[..cut]);
    }
    // Another edition
    let mut edition = file.to_vec();

    edition[7] = 1;
    assert!(read(&edition).is_err());
    assert!(crate::read(b"GRIB").unwrap().is_empty());
    // A message shorter than its own first section (found by fuzzing)
    assert!(read(b"GRIB\0\0\0\x02\0\0\0\0\0\0\0\x05").is_err());
    assert!(crate::read(b"nope").is_err());
}

#[test]
fn packings_asking_more_than_their_data_are_errors_not_allocations() {
    // 2^27 points of 16 bits in 4 octets
    let simple = Packing {
        points: 1 << 27,
        bits: 16,
        ..Packing::default()
    };

    assert!(unpack(&simple, &[0; 4], None, 1 << 27).is_err());

    // A constant field of 0 bits: its value everywhere, none where the bitmap has nothing
    let constant = Packing {
        points: 10,
        reference: 3.0,
        ..Packing::default()
    };
    let values = unpack(&constant, &[], Some(&[0b1010_0000, 0]), 10).unwrap();

    assert_eq!(values[0], 3.0);
    assert!(values[1].is_nan());
    assert_eq!(values[2], 3.0);

    // Groups whose lengths wrap round to the points: an error
    let groups = Packing {
        template: 2,
        points: 4,
        groups: 2,
        length_reference: u32::MAX,
        last_length: 5,
        ..Packing::default()
    };

    assert!(unpack(&groups, &[0; 16], None, 4).is_err());
}
