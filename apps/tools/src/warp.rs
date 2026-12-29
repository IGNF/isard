//! A GeoTIFF reprojected (each pixel of the new grid taken back to the source's: its center to longitude and latitude
//! by the target's inverse, to the source's grid by its forward projection, sampled there bilinearly or at the nearest
//! pixel), and a GeoTIFF of heights moved between altitudes and ellipsoidal heights. The rows are shared among the
//! machine's threads.

use crate::raster::{Georef, Raster, Samples};
use crate::{Heights, Named};
use glam::DVec2;

/// Points along each side of the source sampled for the target's bounds
const EDGE_SAMPLES: usize = 64;
/// Pixels at most in a target: some 4 GB of 32-bit floats
const MAX_PIXELS: f64 = 1e9;

/// A sample's number, and back (rounded and held in range for an integer)
trait Sample: Copy + Default + Send + Sync {
    /// An integer's least and largest values; None for a float
    const RANGE: Option<(f64, f64)>;

    fn to_f64(self) -> f64;
    fn from_f64(v: f64) -> Self;
}

macro_rules! integer_sample {
    ($($t:ty),*) => {
        $(impl Sample for $t {
            const RANGE: Option<(f64, f64)> = Some((<$t>::MIN as f64, <$t>::MAX as f64));

            fn to_f64(self) -> f64 {
                f64::from(self)
            }

            fn from_f64(v: f64) -> Self {
                v.round().clamp(f64::from(<$t>::MIN), f64::from(<$t>::MAX)) as $t
            }
        })*
    };
}

integer_sample!(u8, u16, i16, i32);

impl Sample for f32 {
    const RANGE: Option<(f64, f64)> = None;

    fn to_f64(self) -> f64 {
        f64::from(self)
    }

    fn from_f64(v: f64) -> Self {
        v as f32
    }
}

impl Sample for f64 {
    const RANGE: Option<(f64, f64)> = None;

    fn to_f64(self) -> f64 {
        self
    }

    fn from_f64(v: f64) -> Self {
        v
    }
}

/// `f` over each row of an image `width` pixels of `bands` samples wide (the row's index, its samples), the rows
/// shared among the threads
fn rows<T: Send>(samples: &mut [T], width: usize, bands: usize, f: impl Fn(usize, &mut [T]) + Sync) {
    let row = (width * bands).max(1);
    let rows = samples.len() / row;
    let threads = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let per_thread = rows.div_ceil(threads).max(1);

    std::thread::scope(|scope| {
        samples
            .chunks_mut(per_thread * row)
            .enumerate()
            .for_each(|(chunk, part)| {
                let f = &f;

                scope.spawn(move || {
                    part.chunks_mut(row)
                        .enumerate()
                        .for_each(|(i, samples)| f(chunk * per_thread + i, samples));
                });
            });
    });
}

/// The bounds in `to` of the source, from points along its sides and across it: north-west and south-east corners
fn bounds(source: &Georef, width: u32, height: u32, to: Named) -> Option<(DVec2, DVec2)> {
    let steps = (0..=EDGE_SAMPLES).map(|i| i as f64 / EDGE_SAMPLES as f64);
    let points: Vec<DVec2> = steps
        .clone()
        .flat_map(|u| steps.clone().map(move |v| (u, v)))
        .map(|(u, v)| source.place(u * f64::from(width), v * f64::from(height)))
        .map(|p| {
            let g = source.crs.crs.inverse(p);

            to.crs.forward(g.x, g.y)
        })
        .filter(|p| p.is_finite())
        .collect();
    let min = points.iter().copied().reduce(DVec2::min)?;
    let max = points.iter().copied().reduce(DVec2::max)?;

    Some((DVec2::new(min.x, max.y), DVec2::new(max.x, min.y)))
}

/// Whether a pixel has no data: every band of it (as `gdalwarp` reads several bands: a pure red's zeros are data), or
/// a transparent one of red, green, blue and alpha
fn is_empty<T: Sample>(pixel: &[T], nodata: Option<f64>) -> bool {
    let transparent = matches!(pixel, [_, _, _, alpha] if T::RANGE.is_some() && alpha.to_f64() == 0.0);

    transparent
        || pixel.iter().all(|v| {
            let v = v.to_f64();

            v.is_nan() || nodata == Some(v)
        })
}

/// The source's samples at a place on its grid (pixels from its north-west corner, a pixel's center at + 0.5) into
/// `out`; false out of it or where it has no data
fn sample<T: Sample>(
    data: &[T],
    (width, height, bands): (usize, usize, usize),
    nodata: Option<f64>,
    f: DVec2,
    nearest: bool,
    out: &mut [T],
) -> bool {
    let pixel = |x: usize, y: usize| &data[(y * width + x) * bands..][..bands];

    if !f.is_finite() || f.x < 0.0 || f.y < 0.0 || f.x >= width as f64 || f.y >= height as f64 {
        return false;
    }

    let near = pixel(f.x as usize, f.y as usize);

    if is_empty(near, nodata) {
        return false;
    }

    // Between the four centers round it, held to the edge's
    let c = f - 0.5;
    let (x0, y0) = (c.x.floor().max(0.0) as usize, c.y.floor().max(0.0) as usize);
    let (x1, y1) = ((x0 + 1).min(width - 1), (y0 + 1).min(height - 1));
    let (tx, ty) = ((c.x - x0 as f64).clamp(0.0, 1.0), (c.y - y0 as f64).clamp(0.0, 1.0));
    let corners = [pixel(x0, y0), pixel(x1, y0), pixel(x0, y1), pixel(x1, y1)];

    let cannot_blend = |p: &&[T]| is_empty(p, nodata) || p.iter().any(|v| v.to_f64().is_nan());

    if nearest || corners.iter().any(cannot_blend) {
        out.copy_from_slice(near);

        return true;
    }

    out.iter_mut().enumerate().for_each(|(b, o)| {
        let [a, b2, c2, d] = corners.map(|p| p[b].to_f64());
        let top = a + (b2 - a) * tx;
        let bottom = c2 + (d - c2) * tx;

        *o = T::from_f64(top + (bottom - top) * ty);
    });

    true
}

/// How the target tells the pixels the source does not cover, or where it has no data
#[derive(Clone, Copy, Debug, PartialEq)]
struct Outside {
    /// What their samples hold
    fill: f64,
    /// The no-data value written with the image
    nodata: Option<f64>,
    /// Whether an alpha band is added, 0 there and opaque elsewhere
    alpha: bool,
}

/// How to tell them without giving a meaning to a value the data uses. The source's no-data value if its samples can
/// hold it; else NaN for floats, the alpha of colors (added to three bands), and for one band of integers the end of
/// their type the data does not reach (what is interpolated stays between its least and largest values). Integers
/// that reach both ends: 0, which nothing tells apart, as `gdalwarp` leaves it
#[expect(clippy::float_cmp, reason = "a value stored exactly, or not")]
fn outside<T: Sample>(data: &[T], bands: usize, nodata: Option<f64>) -> Outside {
    let none = Outside {
        fill: 0.0,
        nodata: None,
        alpha: false,
    };
    let of = |value: f64| Outside {
        fill: value,
        nodata: Some(value),
        ..none
    };
    let held = nodata.filter(|&v| {
        let stored = T::from_f64(v).to_f64();

        stored == v || (stored.is_nan() && v.is_nan())
    });

    match (held, T::RANGE, bands) {
        (Some(value), ..) => of(value),
        (None, None, _) => of(f64::NAN),
        (None, Some(_), 3) => Outside { alpha: true, ..none },
        (None, Some((least, largest)), 1) => {
            let reached = |end: f64| data.iter().any(|v| v.to_f64() == end);

            [least, largest].into_iter().find(|&end| !reached(end)).map_or(none, of)
        }
        (None, Some(_), _) => none,
    }
}

/// The target's samples, of the source's type, and how those out of the source are told
fn warp<T: Sample>(
    raster: &Raster,
    data: &[T],
    samples_of: fn(Vec<T>) -> Samples,
    target: Georef,
    size: (u32, u32),
    nearest: bool,
) -> (Samples, Outside) {
    let (width, height) = (size.0 as usize, size.1 as usize);
    let (source, bands) = (raster.georef, raster.bands);
    let shape = (raster.width as usize, raster.height as usize, bands);
    let outside = outside(data, bands, raster.nodata);
    let fill = T::from_f64(outside.fill);
    let opaque = T::from_f64(T::RANGE.map_or(1.0, |(_, largest)| largest));
    let written = bands + usize::from(outside.alpha);
    let mut out = vec![T::default(); width * height * written];

    rows(&mut out, width, written, |row, samples| {
        samples
            .chunks_exact_mut(written)
            .enumerate()
            .for_each(|(column, pixel)| {
                let p = target.place(column as f64 + 0.5, row as f64 + 0.5);
                let g = target.crs.crs.inverse(p);
                let f = source.pixel_of(source.crs.crs.forward(g.x, g.y));

                let (own, alpha) = pixel.split_at_mut(bands);

                if sample(data, shape, raster.nodata, f, nearest, own) {
                    alpha.fill(opaque);
                } else {
                    pixel.fill(fill);
                }
            });
    });

    (samples_of(out), outside)
}

/// A raster in the CRS `to`, its pixels `resolution` of `to`'s units across
/// (default: as many along its diagonal as the source has)
pub(crate) fn reproject(raster: &Raster, to: Named, resolution: Option<f64>, nearest: bool) -> Result<Raster, String> {
    raster.check_writable()?;

    let (north_west, south_east) =
        bounds(&raster.georef, raster.width, raster.height, to).ok_or("the image is out of the target CRS")?;
    let extent = DVec2::new(south_east.x - north_west.x, north_west.y - south_east.y);
    let diagonal = f64::from(raster.width).hypot(f64::from(raster.height));
    let resolution = resolution.unwrap_or(extent.length() / diagonal);

    if !(resolution > 0.0 && resolution.is_finite()) {
        return Err(format!("a resolution of {resolution}: positive"));
    }

    // Whole pixels over it, a rounding error of the bounds left out
    let size = (extent / resolution - 1e-6).ceil().max(DVec2::ONE);

    if size.x * size.y > MAX_PIXELS {
        return Err(format!(
            "{} × {} pixels: too many (a larger --resolution)",
            size.x, size.y
        ));
    }

    let target = Georef {
        crs: to,
        origin: north_west,
        pixel: DVec2::splat(resolution),
    };
    let size = (size.x as u32, size.y as u32);
    let (samples, outside) = match &raster.samples {
        Samples::U8(v) => warp(raster, v, Samples::U8, target, size, nearest),
        Samples::U16(v) => warp(raster, v, Samples::U16, target, size, nearest),
        Samples::I16(v) => warp(raster, v, Samples::I16, target, size, nearest),
        Samples::I32(v) => warp(raster, v, Samples::I32, target, size, nearest),
        Samples::F32(v) => warp(raster, v, Samples::F32, target, size, nearest),
        Samples::F64(v) => warp(raster, v, Samples::F64, target, size, nearest),
    };

    Ok(Raster {
        width: size.0,
        height: size.1,
        bands: raster.bands + usize::from(outside.alpha),
        samples,
        georef: target,
        nodata: outside.nodata,
    })
}

/// Each height moved to the other system
fn convert<T: Sample>(data: &mut [T], width: usize, georef: Georef, nodata: Option<f64>, heights: Heights) {
    rows(data, width, 1, |row, samples| {
        samples.iter_mut().enumerate().for_each(|(column, h)| {
            let z = h.to_f64();

            if z.is_nan() || nodata == Some(z) {
                return;
            }

            let g = georef
                .crs
                .crs
                .inverse(georef.place(column as f64 + 0.5, row as f64 + 0.5));

            *h = T::from_f64(heights.convert(g.x, g.y, z));
        });
    });
}

/// A one-band raster of heights moved to the other system, at each pixel's center
pub(crate) fn heights(raster: &mut Raster, heights: Heights) -> Result<(), String> {
    if raster.bands != 1 {
        return Err(format!("{} bands: heights are one", raster.bands));
    }

    let (width, georef, nodata) = (raster.width as usize, raster.georef, raster.nodata);

    match &mut raster.samples {
        Samples::U8(_) | Samples::U16(_) => return Err("unsigned heights: a signed or float raster".into()),
        Samples::I16(v) => convert(v, width, georef, nodata, heights),
        Samples::I32(v) => convert(v, width, georef, nodata, heights),
        Samples::F32(v) => convert(v, width, georef, nodata, heights),
        Samples::F64(v) => convert(v, width, georef, nodata, heights),
    }

    Ok(())
}

#[cfg(test)]
mod tests {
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
        let warped = reproject(&source, l93, None, false).unwrap();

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
        let back = reproject(&warped, Named::WGS84, Some(0.001), true).unwrap();

        assert!(
            (back.georef.origin - source.georef.origin).length() < 0.002,
            "{:?}",
            back.georef
        );

        let Samples::F64(v) = &back.samples else { panic!() };
        // Each pixel the ramp's value at its own center, to the half pixel the nearest one is off by
        let checked = (0..back.height)
            .flat_map(|r| (0..back.width).map(move |c| (c, r)))
            .filter(|&(c, r)| {
                let value = v[(r * back.width + c) as usize];
                let f = source
                    .georef
                    .pixel_of(back.georef.place(f64::from(c) + 0.5, f64::from(r) + 0.5))
                    - 0.5;
                let row = (value / 1000.0).round();

                if !value.is_nan() {
                    assert!((row - f.y).abs() < 1.0, "{c} {r}: {value} {f}");
                    assert!((value - 1000.0 * f.y - f.x).abs() < 1001.0, "{c} {r}: {value} {f}");
                }

                !value.is_nan()
            });

        assert!(checked.count() > 600);
    }

    /// `ramp`'s image turned by its projection into Lambert-93 (its corners out of the source), of other samples
    fn warped(bands: usize, samples: Samples, nodata: Option<f64>) -> Raster {
        let source = Raster {
            bands,
            samples,
            nodata,
            ..ramp()
        };

        reproject(&source, Named::epsg(2154).unwrap(), None, true).unwrap()
    }

    #[test]
    fn a_pure_red_is_no_hole() {
        let red = [255, 0, 0].repeat(800);
        // Told by the alpha: 0 is a color's
        let image = warped(3, Samples::U8(red.clone()), None);
        let Samples::U8(v) = &image.samples else { panic!() };
        let pixels = v.as_chunks::<4>().0;

        assert_eq!((image.bands, image.nodata), (4, None));
        assert!(pixels.contains(&[255, 0, 0, 255]) && pixels.contains(&[0; 4]));
        assert!(pixels.iter().all(|p| [[255, 0, 0, 255], [0; 4]].contains(p)));

        // With 0 its no-data value, only the pixels of zeros alone are empty
        let tagged = warped(3, Samples::U8(red), Some(0.0));
        let Samples::U8(v) = &tagged.samples else { panic!() };

        assert_eq!((tagged.bands, tagged.nodata), (3, Some(0.0)));
        assert!(v.as_chunks::<3>().0.contains(&[255, 0, 0]));
    }

    #[test]
    fn the_sea_level_of_a_dem_of_integers_is_data() {
        let image = warped(1, Samples::I16(vec![0; 800]), None);
        let Samples::I16(v) = &image.samples else { panic!() };

        assert_eq!(image.nodata, Some(f64::from(i16::MIN)));
        assert!(v.contains(&0) && v.contains(&i16::MIN));
        // The end of the type the data does not reach; neither when it reaches both
        assert_eq!(outside(&[0u8, 12], 1, None).nodata, Some(255.0));
        assert_eq!(outside(&[0u8, 255], 1, None).nodata, None);
        // A value the samples cannot hold tells nothing
        assert_eq!(outside(&[3u8, 12], 1, Some(-9999.0)).nodata, Some(0.0));
    }

    #[test]
    fn no_data_kept_out_of_the_interpolation() {
        let source = l93_heights();
        let warped = reproject(&source, source.georef.crs, Some(5.0), false).unwrap();

        // The same grid: the same values, the empty ones its no-data value
        assert_eq!((warped.width, warped.height), (3, 2));

        let Samples::F32(v) = &warped.samples else { panic!() };

        assert_eq!(v[..4], [35.0, 36.0, 37.0, 38.0]);
        assert_eq!(v[4..], [-9999.0, -9999.0]);
    }

    #[test]
    fn heights_of_a_relief() {
        let mut raster = l93_heights();

        heights(&mut raster, Heights::Ellipsoidal).unwrap();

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

        assert!(heights(&mut colors, Heights::Altitude).is_err());
    }
}
