//! The bytes of a GRIB2 or NetCDF file as downloaded, read into grids by `isard_layers::fields::read`. Any input must give grids or an
//! error, never a panic, a hang or a huge allocation.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = isard_layers::fields::read(data);
});
