use super::*;

/// A file of the system's temporary folder, unique to a test
pub(crate) fn temporary(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("isard-tools-{}-{name}", std::process::id()))
}

/// A 3 × 2 image of floats in Lambert-93, 5 m pixels, its north-west corner at the Panthéon
pub(crate) fn heights() -> Raster {
    Raster {
        width: 3,
        height: 2,
        bands: 1,
        samples: Samples::F32(vec![35.0, 36.0, 37.0, 38.0, f32::NAN, -9999.0]),
        georef: Georef {
            crs: Named::epsg(2154).unwrap(),
            origin: DVec2::new(652_010.0, 6_860_885.0),
            pixel: DVec2::splat(5.0),
        },
        nodata: Some(-9999.0),
    }
}

#[test]
fn written_and_read_again() {
    let path = temporary("heights.tif");
    let raster = heights();

    raster.write(&path).unwrap();

    let read = Raster::read(&path).unwrap();

    std::fs::remove_file(&path).unwrap();
    assert_eq!((read.width, read.height, read.bands), (3, 2, 1));
    assert_eq!(read.georef, raster.georef);
    assert_eq!(read.nodata, Some(-9999.0));

    let Samples::F32(v) = read.samples else {
        panic!("{:?}", read.samples)
    };

    assert_eq!(v[..4], [35.0, 36.0, 37.0, 38.0]);
    assert!(v[4].is_nan());
}

#[test]
fn colors_and_longitudes() {
    let path = temporary("rgb.tif");
    let raster = Raster {
        width: 2,
        height: 1,
        bands: 3,
        samples: Samples::U8(vec![255, 0, 0, 0, 0, 255]),
        georef: Georef {
            crs: Named::WGS84,
            origin: DVec2::new(2.0, 49.0),
            pixel: DVec2::splat(0.5),
        },
        nodata: None,
    };

    raster.write(&path).unwrap();

    let read = Raster::read(&path).unwrap();

    std::fs::remove_file(&path).unwrap();
    assert_eq!(read, raster);
    assert_eq!(raster.georef.place(1.0, 0.5), DVec2::new(2.5, 48.75));
    assert_eq!(raster.georef.pixel_of(DVec2::new(2.5, 48.75)), DVec2::new(1.0, 0.5));
}

#[test]
fn geokeys_read() {
    // Projected Lambert-93, a pixel a point
    let keys = [1, 1, 0, 3, 1024, 0, 1, 1, 1025, 0, 1, 2, 3072, 0, 1, 2154];

    assert_eq!(geokeys(&keys).unwrap(), (Named::epsg(2154).unwrap(), true));
    assert!(geokeys(&[1, 1, 0, 1, 3072, 0, 1, 32767]).is_err());
    assert!(geokeys(&[1, 1, 0, 1, 3072, 0, 1, 27572]).is_err());
}
