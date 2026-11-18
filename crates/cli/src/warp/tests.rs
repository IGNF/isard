use super::*;
use crate::raster::tests::heights as l93_heights;

/// A 40 × 20 image of floats in longitudes and latitudes over Paris (0.001° pixels): each pixel its longitude's index
/// plus its latitude's times 1000
fn ramp() -> Raster {
    let (width, height) = (40u32, 20u32);

    Raster {
        width,
        height,
        bands: 1,
        samples: Samples::F64(
            (0..height)
                .flat_map(|r| (0..width).map(move |c| f64::from(c) + 1000.0 * f64::from(r)))
                .collect(),
        ),
        georef: Georef {
            crs: Named::WGS84,
            origin: DVec2::new(2.33, 48.86),
            pixel: DVec2::splat(0.001),
        },
        nodata: None,
    }
}

#[test]
fn reprojected_into_lambert_93_and_back() {
    let source = ramp();
    let l93 = Named::epsg(2154).unwrap();
    let warped = reproject(&source, Named::WGS84, l93, None, false).unwrap();

    // As many pixels along the diagonal, some 70 m wide here
    assert!(
        warped.georef.pixel.x > 50.0 && warped.georef.pixel.x < 90.0,
        "{:?}",
        warped.georef
    );

    let Samples::F64(v) = &warped.samples else { panic!() };
    // Each pixel of the new grid holds the ramp's value where its center falls on the source
    let checked = (0..warped.height)
        .flat_map(|r| (0..warped.width).map(move |c| (c, r)))
        .filter(|&(c, r)| {
            let value = v[(r * warped.width + c) as usize];
            let g = l93
                .crs
                .inverse(warped.georef.place(f64::from(c) + 0.5, f64::from(r) + 0.5));
            let f = source.georef.pixel_of(g) - 0.5;
            let inside = f.x > 0.0 && f.y > 0.0 && f.x < 39.0 && f.y < 19.0;

            if inside {
                assert!((value - (f.x + 1000.0 * f.y)).abs() < 1e-6, "{c} {r}: {value} {f}");
            } else if f.x < -0.5 || f.y < -0.5 || f.x > 39.5 || f.y > 19.5 {
                assert!(value.is_nan(), "{c} {r}: {value}");
            }

            inside
        });

    assert!(checked.count() > 20);
    assert!(warped.nodata.unwrap().is_nan());

    // Back, to the nearest pixel
    let back = reproject(&warped, l93, Named::WGS84, Some(0.001), true).unwrap();

    assert!(
        (back.georef.origin - source.georef.origin).length() < 0.002,
        "{:?}",
        back.georef
    );
}

#[test]
fn no_data_kept_out_of_the_interpolation() {
    let source = l93_heights();
    let warped = reproject(&source, source.georef.crs, source.georef.crs, Some(5.0), false).unwrap();

    // The same grid: the same values, the empty ones its no-data value
    assert_eq!((warped.width, warped.height), (3, 2));

    let Samples::F32(v) = &warped.samples else { panic!() };

    assert_eq!(v[..4], [35.0, 36.0, 37.0, 38.0]);
    assert_eq!(v[4..], [-9999.0, -9999.0]);
}

#[test]
fn heights_of_a_relief() {
    let mut raster = l93_heights();
    let crs = raster.georef.crs;

    heights(&mut raster, crs, Heights::Ellipsoidal).unwrap();

    let Samples::F32(v) = &raster.samples else { panic!() };
    let n = isard_geodesy::geoid::height(2.3461, 48.8462);

    // Some 44 m over Paris, the empty pixels left alone
    assert!((f64::from(v[0]) - 35.0 - n).abs() < 0.01, "{v:?}");
    assert!(v[4].is_nan());
    assert_eq!(v[5].to_bits(), (-9999.0f32).to_bits());

    let mut colors = Raster {
        bands: 3,
        ..l93_heights()
    };

    assert!(heights(&mut colors, crs, Heights::Altitude).is_err());
}
