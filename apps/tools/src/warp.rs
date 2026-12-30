//! A GeoTIFF reprojected (each pixel of the new grid taken back to the source's: its center to longitude and latitude
//! by the target's inverse, to the source's grid by its forward projection; the source's pixels under it are averaged
//! there, which between pixels of the same size is the bilinear interpolation, or the nearest one is taken), and a
//! GeoTIFF of heights moved between altitudes and ellipsoidal heights. The rows are shared among the machine's threads.

use crate::raster::{Alpha, Georef, Raster, Samples};
use crate::{Heights, Named};
use glam::DVec2;
use isard_geodesy::crs::{Crs, WEB_MERCATOR_MAX_LATITUDE, WEB_MERCATOR_WORLD, wrap_degrees};
use isard_geodesy::geoid;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Steps of the grid of points (65 × 65, the sides included) taken over the source to find the target's bounds
const GRID_STEPS: usize = 64;
/// Pixels at most in a target: 4 GB of 32-bit floats in memory
const MAX_PIXELS: f64 = 1e9;
/// Pixels of a row that share the size measured on the source for the one in their middle (`footprint`), where the size
/// at both their ends is about the same: each measure takes three projections
const FOOTPRINT_COLUMNS: usize = 32;
/// How much two sizes may differ and still be about the same: 10 % of a length, isard's own choice
const FOOTPRINT_TOLERANCE: f64 = 0.1;
/// Bands at most in a source (`Raster::check_writable`)
const MAX_BANDS: usize = 4;
/// The weight under which the pixels with data count for nothing, as in `gdalwarp` (`gdalwarpkernel.cpp`)
const LEAST_WEIGHT: f64 = 1e-5;

/// A sample's number, and back (rounded and held in range for an integer)
trait Sample: Copy + Default + Send + Sync {
    /// An integer's least and largest values; None for a float
    const RANGE: Option<(f64, f64)>;

    fn to_f64(self) -> f64;
    fn from_f64(v: f64) -> Self;
    /// The value beside it, which `gdalwarp` takes for a sample that would mean no data (`AvoidNoData`)
    fn beside(self) -> Self;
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

            fn beside(self) -> Self {
                if self == <$t>::MIN { self + 1 } else { self - 1 }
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

    fn beside(self) -> Self {
        if self == Self::MAX {
            self.next_down()
        } else {
            self.next_up()
        }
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

    fn beside(self) -> Self {
        if self == Self::MAX {
            self.next_down()
        } else {
            self.next_up()
        }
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

/// The bounds in `to` of the source, from points along its sides and across it: north-west and south-east corners.
/// None if no part of the source is in `to`
fn bounds(source: &Georef, width: u32, height: u32, to: Named) -> Option<(DVec2, DVec2)> {
    let steps = (0..=GRID_STEPS).map(|i| i as f64 / GRID_STEPS as f64);
    // Web Mercator's square ends at ±85.05°: past it the northing runs to infinity. `gdalwarp` stops there too for a
    // source in longitudes and latitudes
    let held = |lat: f64| {
        if to.crs == Crs::WebMercator {
            lat.clamp(-WEB_MERCATOR_MAX_LATITUDE, WEB_MERCATOR_MAX_LATITUDE)
        } else {
            lat
        }
    };
    let to_longitudes = (to.crs.is_geographic() || to.crs == Crs::WebMercator) && !source.crs.crs.is_geographic();
    let poles = [-90.0, 90.0].map(|pole| (to_longitudes && holds_pole(source, width, height, pole)).then_some(pole));
    let round_a_pole = poles.iter().any(Option::is_some);
    let middle = source
        .crs
        .crs
        .inverse(source.place(f64::from(width) / 2.0, f64::from(height) / 2.0));
    // Across the antimeridian, the longitudes go on past ±180° from the middle's; round a pole, they are all there
    let unrolled = |lon: f64| {
        if to_longitudes && !round_a_pole {
            middle.x + wrap_degrees(lon - middle.x)
        } else {
            lon
        }
    };
    let points: Vec<DVec2> = steps
        .clone()
        .flat_map(|u| steps.clone().map(move |v| (u, v)))
        .map(|(u, v)| source.place(u * f64::from(width), v * f64::from(height)))
        .map(|p| {
            let g = source.crs.crs.inverse(p);

            to.crs.forward(unrolled(g.x), held(g.y))
        })
        .filter(|p| p.is_finite())
        .collect();
    let mut min = points.iter().copied().reduce(DVec2::min)?;
    let mut max = points.iter().copied().reduce(DVec2::max)?;

    // Every longitude meets at a pole, and none of the points above falls on the pole or on the antimeridian
    for pole in poles.into_iter().flatten() {
        min = min.min(to.crs.forward(-180.0, held(pole)));
        max = max.max(to.crs.forward(180.0, held(pole)));
    }

    // A source in longitudes from 0° to 360° lands past Web Mercator's world: back into it, unless it crosses its edge
    if to.crs == Crs::WebMercator {
        let turns = (f64::midpoint(min.x, max.x) / WEB_MERCATOR_WORLD).round();
        let shift = DVec2::new(turns * WEB_MERCATOR_WORLD, 0.0);
        // To a millimetre: a side on the edge itself does not cross it
        let edge = WEB_MERCATOR_WORLD / 2.0 + 1e-3;

        if min.x - shift.x >= -edge && max.x - shift.x <= edge {
            (min, max) = (min - shift, max - shift);
        }
    }

    // Wholly past Web Mercator's last latitude, the points are all on one line
    min.cmplt(max)
        .all()
        .then(|| (DVec2::new(min.x, max.y), DVec2::new(max.x, min.y)))
}

/// Whether the pole at the latitude `pole` (90 or -90) is on the image
fn holds_pole(source: &Georef, width: u32, height: u32, pole: f64) -> bool {
    let at = source.pixel_of(source.crs.crs.forward(0.0, pole));

    at.cmpge(DVec2::ZERO).all() && at.cmple(DVec2::new(f64::from(width), f64::from(height))).all()
}

/// Whether a pixel has no data: every band of it (a pure red's zeros are data), or a transparent one. As `gdalwarp`
/// with `-srcnodata`; with the file's own no-data value alone, it masks each band by itself
fn is_empty<T: Sample>(pixel: &[T], nodata: Option<f64>, alpha: Option<Alpha>) -> bool {
    let transparent = alpha.is_some() && pixel.last().is_some_and(|alpha| alpha.to_f64() == 0.0);

    transparent
        || pixel.iter().all(|v| {
            let v = v.to_f64();

            v.is_nan() || nodata == Some(v)
        })
}

/// What part of the source a target's pixel takes
#[derive(Clone, Copy, Debug, PartialEq)]
enum Taken {
    /// The pixel its center falls on
    Nearest,
    /// The mean of a box of this size about its center (pixels of the source, 1 at least each way)
    Mean(DVec2),
}

/// The size on the source (its pixels, across and down) of a target's pixel: from its center there, and the places a
/// quarter of a pixel to the right and below. At least one pixel: a box of one pixel averaged is the bilinear
/// interpolation
fn footprint(center: DVec2, right: DVec2, below: DVec2, source_size: DVec2) -> DVec2 {
    let (across, down) = (right - center, below - center);
    // A quarter of a pixel that crosses over half the source has jumped over the antimeridian
    let measurable = |step: DVec2| step.is_finite() && step.abs().cmple(source_size / 2.0).all();

    if !(measurable(across) && measurable(down)) {
        return DVec2::ONE;
    }

    (DVec2::new(across.x.hypot(down.x), across.y.hypot(down.y)) * 4.0).max(DVec2::ONE)
}

/// Whether two sizes (`footprint`) are the same but for `FOOTPRINT_TOLERANCE`
fn about_the_same(a: DVec2, b: DVec2) -> bool {
    (a - b).abs().cmple(a.max(b) * FOOTPRINT_TOLERANCE).all()
}

/// The source's samples at a place on its grid (pixels from its north-west corner, a pixel's center at + 0.5) into
/// `out`; false out of it or where the pixel there has no data. In a mean, colors not multiplied by their alpha weigh
/// as much as they are opaque
fn sample<T: Sample>(
    data: &[T],
    (width, height, bands): (usize, usize, usize),
    nodata: Option<f64>,
    alpha: Option<Alpha>,
    at: DVec2,
    taken: Taken,
    out: &mut [T],
) -> bool {
    let pixel = |x: usize, y: usize| &data[(y * width + x) * bands..][..bands];

    if !at.is_finite() || at.x < 0.0 || at.y < 0.0 || at.x >= width as f64 || at.y >= height as f64 {
        return false;
    }

    let near = pixel(at.x as usize, at.y as usize);

    if is_empty(near, nodata, alpha) {
        return false;
    }

    out.copy_from_slice(near);

    let Taken::Mean(size) = taken else {
        return true;
    };

    // Each pixel weighs the area of the box over it. Those without data are left out and the others weigh more for it,
    // as in `gdalwarp`
    let (low, high) = (at - size / 2.0, at + size / 2.0);
    let covered = |k: usize, low: f64, high: f64| high.min(k as f64 + 1.0) - low.max(k as f64);
    let columns = low.x.max(0.0) as usize..(high.x.ceil() as usize).min(width);
    let rows = low.y.max(0.0) as usize..(high.y.ceil() as usize).min(height);
    let mut sums = [0.0; MAX_BANDS];
    let mut weights = [0.0; MAX_BANDS];

    for y in rows {
        let height = covered(y, low.y, high.y);

        for x in columns.clone() {
            let samples = pixel(x, y);

            if is_empty(samples, nodata, alpha) {
                continue;
            }

            let weight = height * covered(x, low.x, high.x);
            let color_weight = match (alpha, samples.last()) {
                (Some(Alpha::Straight), Some(opacity)) => weight * opacity.to_f64(),
                _ => weight,
            };

            for (band, value) in samples.iter().map(|v| v.to_f64()).enumerate() {
                let weight = if band + 1 == bands { weight } else { color_weight };

                if !value.is_nan() {
                    sums[band] += weight * value;
                    weights[band] += weight;
                }
            }
        }
    }

    for (band, value) in out.iter_mut().enumerate() {
        if weights[band] >= LEAST_WEIGHT {
            *value = T::from_f64(sums[band] / weights[band]);
        }
    }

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

/// How to tell them without giving a meaning to a value the data uses. The alpha of a source that has one; the source's
/// no-data value if its samples can hold it; else NaN for floats, the alpha of colors (added to three bands), and for
/// one band of integers the end of their type the data does not reach (what is interpolated stays between its least and
/// largest values). Integers that reach both ends: 0, which nothing tells apart, as `gdalwarp` leaves it
#[expect(clippy::float_cmp, reason = "a value stored exactly, or not")]
fn outside<T: Sample>(data: &[T], bands: usize, nodata: Option<f64>, alpha: Option<Alpha>) -> Outside {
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

    if alpha.is_some() {
        // Already told by their alpha: a color of the no-data value there would be opaque
        return none;
    }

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

/// A pixel with data whose every band would mean no data (a mean of 0 between heights of -1 and 1, a height converted
/// to 0) moved to the values beside, as `gdalwarp` does
fn keep_from_nodata<T: Sample>(pixel: &mut [T], nodata: Option<f64>) {
    if nodata.is_some() && pixel.iter().all(|v| nodata == Some(v.to_f64())) {
        for v in pixel {
            *v = v.beside();
        }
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
    let outside = outside(data, bands, raster.nodata, raster.alpha);
    let fill = T::from_f64(outside.fill);
    let source_size = DVec2::new(f64::from(raster.width), f64::from(raster.height));
    let middle_longitude = source.place(source_size.x / 2.0, 0.0).x;
    let opaque = T::from_f64(T::RANGE.map_or(1.0, |(_, largest)| largest));
    let written = bands + usize::from(outside.alpha);
    let mut out = vec![T::default(); width * height * written];

    rows(&mut out, width, written, |row, samples| {
        // The place on the source of a place on the target's grid
        let on_source = |x: f64, y: f64| {
            let mut g = target.crs.crs.inverse(target.place(x, y));

            // A source in longitudes from 0° to 360° has 355° where the target gives -5°: the turn about its middle
            if source.crs.crs.is_geographic() {
                g.x -= 360.0 * ((g.x - middle_longitude) / 360.0 + 0.5).floor();
            }

            source.pixel_of(source.crs.crs.forward(g.x, g.y))
        };
        let y = row as f64 + 0.5;
        let size_at = |x: f64| {
            footprint(
                on_source(x, y),
                on_source(x + 0.25, y),
                on_source(x, y + 0.25),
                source_size,
            )
        };
        let mut size_at_start = if nearest { DVec2::ONE } else { size_at(0.0) };

        for (part, pixels) in samples.chunks_mut(FOOTPRINT_COLUMNS * written).enumerate() {
            let start = part * FOOTPRINT_COLUMNS;
            let columns = pixels.len() / written;
            let mut size = DVec2::ONE;
            let mut same_size = true;

            if !nearest {
                let size_at_end = size_at((start + columns) as f64);

                size = size_at(start as f64 + columns as f64 / 2.0);
                same_size = about_the_same(size, size_at_start) && about_the_same(size, size_at_end);
                size_at_start = size_at_end;
            }

            for (column, pixel) in pixels.chunks_exact_mut(written).enumerate() {
                let x = (start + column) as f64 + 0.5;
                let taken = if nearest {
                    Taken::Nearest
                } else if same_size {
                    Taken::Mean(size)
                } else {
                    // Beside a pole, the box turns and stretches from one pixel to the next
                    Taken::Mean(size_at(x))
                };
                let (own, added_alpha) = pixel.split_at_mut(bands);

                if sample(data, shape, raster.nodata, raster.alpha, on_source(x, y), taken, own) {
                    keep_from_nodata(own, outside.nodata);
                    added_alpha.fill(opaque);
                } else {
                    pixel.fill(fill);
                }
            }
        }
    });

    (samples_of(out), outside)
}

/// A raster in the CRS `to`, its pixels `resolution` of `to`'s units across
/// (default: as many along the diagonal of its bounds as the source has along its own, close to what
/// `GDALSuggestedWarpOutput` gives, which measures the source's diagonal in the target's CRS)
pub(crate) fn reproject(raster: &Raster, to: Named, resolution: Option<f64>, nearest: bool) -> Result<Raster, String> {
    raster.check_writable()?;

    let (mut north_west, south_east) =
        bounds(&raster.georef, raster.width, raster.height, to).ok_or("the image is out of the target CRS")?;
    let extent = DVec2::new(south_east.x - north_west.x, north_west.y - south_east.y);
    let diagonal = f64::from(raster.width).hypot(f64::from(raster.height));
    let resolution = resolution.unwrap_or(extent.length() / diagonal);

    if !(resolution > 0.0 && resolution.is_finite()) {
        return Err(format!("a resolution of {resolution}: positive"));
    }

    // Whole pixels over it, a rounding error of the bounds left out
    let mut size = (extent / resolution - 1e-6).ceil().max(DVec2::ONE);

    // A pixel larger than the image is centered on it: from its north-west corner, its center could fall past the image
    let middle = (north_west + south_east) / 2.0;

    if size.x <= 1.0 {
        north_west.x = middle.x - resolution / 2.0;
    }
    if size.y <= 1.0 {
        north_west.y = middle.y + resolution / 2.0;
    }

    // No latitude is past a pole: the rows end at the south one, or the last is left out where they start at the north
    // one. A source already in longitudes and latitudes keeps its rows as they are
    if to.crs.is_geographic() && !raster.georef.crs.crs.is_geographic() {
        let from_south_pole = size.y * resolution - 90.0;

        if from_south_pole <= 90.0 {
            north_west.y = north_west.y.max(from_south_pole);
        } else {
            size.y = (180.0 / resolution).floor().max(1.0);
        }
    }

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
        alpha: raster.alpha.or(outside.alpha.then_some(Alpha::Straight)),
    })
}

/// Each height moved to the other system; how many are outside the geoid's grids
fn convert<T: Sample>(data: &mut [T], width: usize, georef: Georef, nodata: Option<f64>, heights: Heights) -> usize {
    let outside = AtomicUsize::new(0);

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

            if !geoid::covers(g.x, g.y) {
                outside.fetch_add(1, Ordering::Relaxed);
            }
            *h = T::from_f64(heights.convert(g.x, g.y, z));
            keep_from_nodata(std::slice::from_mut(h), nodata);
        });
    });

    outside.into_inner()
}

/// A one-band raster of heights moved to the other system, at each pixel's center; how many are outside the geoid's
/// grids
pub(crate) fn heights(raster: &mut Raster, heights: Heights) -> Result<usize, String> {
    if raster.bands != 1 {
        return Err(format!("{} bands: heights are one", raster.bands));
    }

    let (width, georef, nodata) = (raster.width as usize, raster.georef, raster.nodata);

    Ok(match &mut raster.samples {
        Samples::U8(_) | Samples::U16(_) => return Err("unsigned heights: a signed or float raster".into()),
        Samples::I16(v) => convert(v, width, georef, nodata, heights),
        Samples::I32(v) => convert(v, width, georef, nodata, heights),
        Samples::F32(v) => convert(v, width, georef, nodata, heights),
        Samples::F64(v) => convert(v, width, georef, nodata, heights),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raster::tests::heights as l93_heights;

    /// A 40 × 20 image of floats in longitudes and latitudes over Paris (0.001° pixels): each pixel its longitude's
    /// index plus its latitude's times 1000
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
            alpha: None,
        }
    }

    #[test]
    fn reprojected_into_lambert_93_and_back() {
        let source = ramp();
        let l93 = Named::epsg(2154).unwrap();
        let pixel = reproject(&source, l93, None, false).unwrap().georef.pixel.x;

        // As many pixels along the diagonal, some 70 m wide here
        assert!(pixel > 50.0 && pixel < 90.0, "{pixel}");

        // Finer than the source each way (73 by 111 m): interpolated between its pixels, not averaged
        let warped = reproject(&source, l93, Some(50.0), false).unwrap();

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
        assert_eq!(outside(&[0u8, 12], 1, None, None).nodata, Some(255.0));
        assert_eq!(outside(&[0u8, 255], 1, None, None).nodata, None);
        // A value the samples cannot hold tells nothing
        assert_eq!(outside(&[3u8, 12], 1, Some(-9999.0), None).nodata, Some(0.0));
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

        assert_eq!(heights(&mut raster, Heights::Ellipsoidal), Ok(0));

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

    /// An image of one band of floats, `value` of each column and row
    fn floats(georef: Georef, (width, height): (u32, u32), value: impl Fn(u32, u32) -> f64) -> Raster {
        Raster {
            width,
            height,
            samples: Samples::F64(
                (0..height)
                    .flat_map(|row| (0..width).map(move |column| (column, row)))
                    .map(|(column, row)| value(column, row))
                    .collect(),
            ),
            georef,
            ..ramp()
        }
    }

    /// Pixels of `pixel` metres in Lambert-93 over Paris
    fn paris(pixel: f64) -> Georef {
        Georef {
            crs: Named::epsg(2154).unwrap(),
            origin: DVec2::new(652_000.0, 6_861_000.0),
            pixel: DVec2::splat(pixel),
        }
    }

    #[test]
    fn a_world_in_web_mercator_ends_with_its_square() {
        let georef = Georef {
            crs: Named::WGS84,
            origin: DVec2::new(-180.0, 90.0),
            pixel: DVec2::ONE,
        };
        let world = floats(georef, (360, 180), |_, row| f64::from(row));
        let mercator = reproject(&world, Named::epsg(3857).unwrap(), None, false).unwrap();
        let half = 20_037_508.342_789;
        let bottom = mercator.georef.place(0.0, f64::from(mercator.height)).y;

        assert!((mercator.georef.origin - DVec2::new(-half, half)).length() < 1e-3);
        assert!((mercator.width, mercator.height) == (285, 285), "{mercator:?}");
        assert!(bottom <= -half && bottom > -half - mercator.georef.pixel.y);

        // An image wholly past its last latitude has no place in it
        let polar = Georef {
            origin: DVec2::new(0.0, 90.0),
            pixel: DVec2::splat(0.1),
            ..world.georef
        };

        assert!(
            reproject(
                &floats(polar, (10, 10), |_, _| 1.0),
                Named::epsg(3857).unwrap(),
                None,
                false
            )
            .is_err()
        );
    }

    #[test]
    fn coarser_pixels_average_those_under_them() {
        // One column in ten at 100, the others at 0: a mean of 10
        let source = floats(
            paris(1.0),
            (200, 200),
            |column, _| {
                if column % 10 == 3 { 100.0 } else { 0.0 }
            },
        );
        let coarser = reproject(&source, source.georef.crs, Some(10.0), false).unwrap();
        let Samples::F64(v) = &coarser.samples else { panic!() };

        assert_eq!((coarser.width, coarser.height), (20, 20));
        assert!(v.iter().all(|v| (v - 10.0).abs() < 1e-6), "{v:?}");
    }

    #[test]
    fn a_jump_over_the_antimeridian_is_no_wide_pixel() {
        let size = DVec2::new(360.0, 180.0);
        let center = DVec2::new(359.9, 90.0);

        assert_eq!(footprint(center, DVec2::new(0.2, 90.0), center, size), DVec2::ONE);
        assert_eq!(
            footprint(
                center,
                center + DVec2::new(0.5, 0.0),
                center + DVec2::new(0.0, 0.75),
                size
            ),
            DVec2::new(2.0, 3.0)
        );
    }

    #[test]
    fn an_image_of_a_pole_covers_every_longitude_down_to_it() {
        // 200 × 200 pixels of 10 km in the Antarctic's grid, the pole at its center then off it
        for origin in [
            DVec2::new(-1_000_000.0, 1_000_000.0),
            DVec2::new(-1_300_000.0, 1_200_000.0),
        ] {
            let georef = Georef {
                crs: Named::epsg(3031).unwrap(),
                origin,
                pixel: DVec2::splat(10_000.0),
            };
            let source = floats(georef, (200, 200), |_, _| 1.0);
            let degrees = reproject(&source, Named::WGS84, None, false).unwrap();
            let bottom = degrees.georef.place(0.0, f64::from(degrees.height)).y;
            let east = degrees.georef.place(f64::from(degrees.width), 0.0).x;
            let Samples::F64(v) = &degrees.samples else { panic!() };
            let last_row = &v[v.len() - degrees.width as usize..];

            assert!((degrees.georef.origin.x + 180.0).abs() < 1e-9 && east >= 180.0 - 1e-6);
            assert!((bottom + 90.0).abs() < 1e-9, "{bottom}");
            assert!(last_row.iter().all(|v| (v - 1.0).abs() < 1e-12), "{last_row:?}");
        }
    }

    #[test]
    fn the_holes_of_an_image_with_an_alpha_stay_transparent() {
        // Its no-data tag is a white: filled with it, they would be opaque
        let source = Raster {
            bands: 4,
            samples: Samples::U8([10, 20, 30, 255].repeat(800)),
            nodata: Some(255.0),
            alpha: Some(Alpha::Straight),
            ..ramp()
        };
        let image = reproject(&source, Named::epsg(2154).unwrap(), None, false).unwrap();
        let Samples::U8(v) = &image.samples else { panic!() };
        let pixels = v.as_chunks::<4>().0;

        assert_eq!((image.bands, image.nodata), (4, None));
        assert!(pixels.contains(&[0; 4]) && pixels.contains(&[10, 20, 30, 255]));
        assert!(pixels.iter().all(|p| [[10, 20, 30, 255], [0; 4]].contains(p)));
    }

    #[test]
    fn beside_a_hole_the_other_neighbors_weigh_more() {
        // Four pixels, the last one empty, read at a quarter of a pixel from the first one's center towards it: the
        // weights are 9, 3, 3 and 1 sixteenths
        let data = [0.0, 10.0, 20.0, f64::NAN];
        let mut out = [0.0];

        assert!(sample(
            &data,
            (2, 2, 1),
            None,
            None,
            DVec2::splat(0.75),
            Taken::Mean(DVec2::ONE),
            &mut out
        ));
        assert!((out[0] - (3.0 * 10.0 + 3.0 * 20.0) / 15.0).abs() < 1e-12, "{out:?}");

        // On the empty one: a hole, as `gdalwarp -r bilinear` leaves it (`-r average` would fill it)
        assert!(!sample(
            &data,
            (2, 2, 1),
            None,
            None,
            DVec2::splat(1.25),
            Taken::Mean(DVec2::ONE),
            &mut out
        ));
    }

    #[test]
    fn an_infrared_band_is_averaged_as_the_others() {
        // No infrared at all is no transparency, and the no-data value stays the file's
        let image = warped(4, Samples::U8([10, 20, 30, 0].repeat(800)), Some(255.0));
        let Samples::U8(v) = &image.samples else { panic!() };
        let pixels = v.as_chunks::<4>().0;

        assert_eq!((image.bands, image.nodata, image.alpha), (4, Some(255.0), None));
        assert!(pixels.contains(&[255; 4]) && pixels.contains(&[10, 20, 30, 0]));
        assert!(pixels.iter().all(|p| [[10, 20, 30, 0], [255; 4]].contains(p)));
    }

    #[test]
    fn a_nearly_transparent_neighbor_does_not_wash_a_color_out() {
        // An opaque red beside a white all but transparent, four times coarser
        let source = Raster {
            width: 4,
            height: 4,
            bands: 4,
            samples: Samples::U8([255, 0, 0, 255, 255, 255, 255, 1].repeat(8)),
            alpha: Some(Alpha::Straight),
            ..floats(paris(1.0), (4, 4), |_, _| 0.0)
        };
        let coarser = |source: &Raster| reproject(source, source.georef.crs, Some(4.0), false).unwrap().samples;

        // 255 × 1 of white for 255 × 255 of red: 1 of green and blue
        assert_eq!(coarser(&source), Samples::U8(vec![255, 1, 1, 128]));

        // Colors already multiplied by their alpha are averaged as they are
        let premultiplied = Raster {
            samples: Samples::U8([255, 0, 0, 255, 1, 1, 1, 1].repeat(8)),
            alpha: Some(Alpha::Premultiplied),
            ..source
        };

        assert_eq!(coarser(&premultiplied), Samples::U8(vec![128, 1, 1, 128]));
    }

    #[test]
    fn an_image_of_a_pole_covers_web_mercator_to_the_antimeridian() {
        // 200 × 200 pixels of 10 km in the Arctic's grid, the pole at its center
        let georef = Georef {
            crs: Named::epsg(3995).unwrap(),
            origin: DVec2::new(-1_000_000.0, 1_000_000.0),
            pixel: DVec2::splat(10_000.0),
        };
        let source = floats(georef, (200, 200), |_, _| 1.0);
        let mercator = reproject(&source, Named::epsg(3857).unwrap(), None, false).unwrap();
        let half = 20_037_508.342_789;
        let east = mercator.georef.place(f64::from(mercator.width), 0.0).x;
        let Samples::F64(v) = &mercator.samples else { panic!() };
        let first_row = &v[..mercator.width as usize];

        assert!((mercator.georef.origin - DVec2::new(-half, half)).length() < 1e-3);
        assert!(east >= half - 1e-3 && east < half + mercator.georef.pixel.x, "{east}");
        assert!(first_row.iter().all(|v| (v - 1.0).abs() < 1e-12), "{first_row:?}");
    }

    #[test]
    fn a_mean_equal_to_the_no_data_value_is_no_hole() {
        // Heights of -1 and 1, no data at 0: their mean is moved as `gdalwarp` moves it
        let heights = |samples: Samples| Raster {
            width: 4,
            height: 4,
            samples,
            nodata: Some(0.0),
            ..floats(paris(1.0), (4, 4), |_, _| 0.0)
        };
        let coarser = |source: &Raster| reproject(source, source.georef.crs, Some(4.0), false).unwrap().samples;

        assert_eq!(
            coarser(&heights(Samples::I16([-1, 1].repeat(8)))),
            Samples::I16(vec![-1])
        );

        let Samples::F32(floats) = coarser(&heights(Samples::F32([-1.0, 1.0].repeat(8)))) else {
            panic!()
        };

        assert!(floats[0] > 0.0 && floats[0] < 1e-6, "{floats:?}");
        // The least of the type has none below it
        assert_eq!((0u8.beside(), 255u8.beside()), (1, 254));
    }

    #[test]
    fn longitudes_from_0_to_360_are_found_whichever_way_the_target_gives_them() {
        // Brittany at 355° to 360°, each pixel its column plus a hundred times its row
        let georef = Georef {
            crs: Named::WGS84,
            origin: DVec2::new(355.0, 49.0),
            pixel: DVec2::splat(0.1),
        };
        let source = floats(georef, (50, 20), |column, row| f64::from(column + 100 * row));
        let warped = reproject(&source, Named::epsg(2154).unwrap(), Some(1000.0), true).unwrap();
        let Samples::F64(v) = &warped.samples else { panic!() };
        // 4.45° W, 48.45° N, the center of a pixel (cs2cs EPSG:4326 EPSG:2154)
        let at = warped.georef.pixel_of(DVec2::new(149_917.638, 6_842_605.302));

        assert_eq!(v[at.y as usize * warped.width as usize + at.x as usize], 505.0);
    }

    #[test]
    fn longitudes_from_0_to_360_come_into_web_mercator_s_world() {
        // Five degrees of longitude from `west`, each pixel its column plus a hundred times its row
        let image = |west: f64| {
            let georef = Georef {
                crs: Named::WGS84,
                origin: DVec2::new(west, 49.0),
                pixel: DVec2::splat(0.1),
            };

            floats(georef, (50, 20), |column, row| f64::from(column + 100 * row))
        };
        let to_mercator = |west: f64| reproject(&image(west), Named::epsg(3857).unwrap(), Some(1000.0), true).unwrap();
        let brittany = to_mercator(355.0);
        let Samples::F64(v) = &brittany.samples else { panic!() };

        // 5° W, 49° N, then 4.45° W, 48.45° N, the center of a pixel (cs2cs EPSG:4326 EPSG:3857)
        assert!((brittany.georef.origin - DVec2::new(-556_597.453_966, 6_274_861.394_007)).length() < 1e-3);

        let at = brittany
            .georef
            .pixel_of(DVec2::new(-495_371.734_030, 6_182_047.999_177));

        assert_eq!(v[at.y as usize * brittany.width as usize + at.x as usize], 505.0);

        // Across the world's edge, it goes on past it in one piece: 178° E by the closed formula, the radius times the
        // longitude in radians
        let across = to_mercator(178.0).georef.origin.x;

        assert!((across - 6_378_137.0 * 178f64.to_radians()).abs() < 1e-3, "{across}");
    }

    #[test]
    fn an_image_across_180_degrees_without_the_pole_keeps_its_width() {
        // 100 × 100 km round 180° E, 70° N in the Arctic's grid (cs2cs EPSG:4326 EPSG:3413)
        let georef = Georef {
            crs: Named::epsg(3413).unwrap(),
            origin: DVec2::new(-1_597_098.0, 1_597_098.0),
            pixel: DVec2::splat(1000.0),
        };
        let source = floats(georef, (100, 100), |_, _| 1.0);
        let degrees = reproject(&source, Named::WGS84, None, false).unwrap();
        let east = degrees.georef.place(f64::from(degrees.width), 0.0).x;
        let Samples::F64(v) = &degrees.samples else { panic!() };

        // Its west and east corners, by cs2cs EPSG:3413 EPSG:4326
        assert!(
            (degrees.georef.origin.x - 178.148_926).abs() < 1e-3,
            "{:?}",
            degrees.georef
        );
        assert!((east - 181.851_074).abs() < degrees.georef.pixel.x, "{east}");
        assert_eq!(v[v.len() / 2 + degrees.width as usize / 2], 1.0);
    }

    #[test]
    fn a_height_converted_to_the_no_data_value_is_no_hole() {
        // 44 m above the ellipsoid over Paris, where the geoid is some 44 m above it: 0, the no-data value
        let mut raster = Raster {
            samples: Samples::I16(vec![44; 4]),
            nodata: Some(0.0),
            ..floats(paris(1.0), (2, 2), |_, _| 0.0)
        };

        heights(&mut raster, Heights::Altitude).unwrap();
        assert_eq!(raster.samples, Samples::I16(vec![-1; 4]));
    }

    #[test]
    fn a_pixel_larger_than_the_image_holds_its_mean() {
        let source = floats(paris(1.0), (10, 10), |column, _| f64::from(column));
        let coarser = reproject(&source, source.georef.crs, Some(25.0), false).unwrap();

        assert_eq!((coarser.width, coarser.height), (1, 1));
        assert_eq!(coarser.samples, Samples::F64(vec![4.5]));
    }

    #[test]
    fn beside_a_pole_each_pixel_averages_its_own_box() {
        // 300 × 300 pixels of 10 km round the North Pole, each the square of its row: the mean over a box of a height h
        // about the row y is y² + h² / 12
        let georef = Georef {
            crs: Named::epsg(3995).unwrap(),
            origin: DVec2::new(-1_500_000.0, 1_500_000.0),
            pixel: DVec2::splat(10_000.0),
        };
        let source = floats(georef, (300, 300), |_, row| (f64::from(row) + 0.5).powi(2));
        let degrees = reproject(&source, Named::WGS84, Some(5.0), false).unwrap();
        let Samples::F64(v) = &degrees.samples else { panic!() };

        assert_eq!(degrees.georef.origin, DVec2::new(-180.0, 90.0));

        // The first pixel of the second row, its center at 177.5° W, 82.5° N. cs2cs EPSG:4326 EPSG:3995 puts it at the
        // northing 815 235.185, a quarter of a pixel east at 814 264.704 and south at 951 579.650
        let row = (1_500_000.0 - 815_235.185) / 10_000.0;
        let height = (970.481_f64.hypot(136_344.465)) / 10_000.0 * 4.0;
        let box_height = ((v[degrees.width as usize] - row * row) * 12.0).sqrt();

        assert!((box_height - height).abs() < 3.0, "{box_height} for {height}");
    }
}
