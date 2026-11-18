use super::*;

#[test]
fn a_cf_file_is_read_with_its_scale_fill_values_and_times() {
    let grids = read(include_bytes!("../../tests/data/wind_cf.nc")).unwrap();

    // u10 and v10, at two times each
    assert_eq!(grids.len(), 4);

    let u: Vec<&Grid> = grids.iter().filter(|g| g.name == "u10").collect();
    let v: Vec<&Grid> = grids.iter().filter(|g| g.name == "v10").collect();

    assert_eq!((u.len(), v.len()), (2, 2));
    assert_eq!(u[0].standard_name.as_deref(), Some("eastward_wind"));
    assert_eq!((u[0].width, u[0].height), (5, 4));
    // Latitudes 49 to 47.5 from the north: rows as they are
    assert_eq!(u[0].bounds, [1.0, 47.5, 3.0, 49.0]);
    // The first time at 22 October 2026 00:00 UTC, the next 3 hours later
    assert_eq!(u[0].time, Some(1_792_627_200_000.0));
    assert_eq!(u[1].time, Some(1_792_627_200_000.0 + 3.0 * 3_600_000.0));
    // Shorts scaled by 0.01: the point's index times 0.5, plus the time's index; the fill value none
    assert!((u[0].values[3] - 1.5).abs() < 1e-4);
    assert!(u[0].values[7].is_nan());
    assert!((u[1].values[7] - 4.5).abs() < 1e-4);
    assert!((v[1].values[19] - -20.0).abs() < 1e-6);
}

#[test]
fn malformed_files_are_errors() {
    let file = include_bytes!("../../tests/data/wind_cf.nc");

    for cut in 0..file.len() {
        let _ = read(&file[..cut]);
    }

    let mut version = file.to_vec();

    version[3] = 3;
    assert!(read(&version).is_err());
    assert!(read(b"CDF\x01\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0").is_err());
}

#[test]
fn records_are_those_the_file_holds() {
    let file = include_bytes!("../../tests/data/wind_cf.nc");
    // Its count of records (2) after the magic number
    let with = |records: [u8; 4]| {
        let mut bytes = file.to_vec();

        bytes[4..8].copy_from_slice(&records);
        read(&bytes).map(|grids| grids.len())
    };

    assert_eq!(with([0, 0, 0, 2]), Ok(4));
    // Streaming (all ones): the records that follow, the same two; a count past them, those two too
    assert_eq!(with([0xff; 4]), Ok(4));
    assert_eq!(with([0x7f, 0xff, 0xff, 0xff]), Ok(4));
}
