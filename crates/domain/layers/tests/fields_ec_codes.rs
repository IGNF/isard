//! The Wind example's file read through the crate's public API, as the page reads it: NOAA's GFS every degree, as
//! ecCodes reads it.

use isard_data::grids::Grid;
use isard_layers::fields::grib::read;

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
