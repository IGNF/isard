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
trait Sample: Copy + Send + Sync {
    fn to_f64(self) -> f64;
    fn from_f64(v: f64) -> Self;
}

macro_rules! integer_sample {
    ($($t:ty),*) => {
        $(impl Sample for $t {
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
    fn to_f64(self) -> f64 {
        f64::from(self)
    }

    fn from_f64(v: f64) -> Self {
        v as f32
    }
}

impl Sample for f64 {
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
    let empty = |v: f64| v.is_nan() || nodata == Some(v);
    let pixel = |x: usize, y: usize| &data[(y * width + x) * bands..][..bands];

    if !f.is_finite() || f.x < 0.0 || f.y < 0.0 || f.x >= width as f64 || f.y >= height as f64 {
        return false;
    }

    let near = pixel(f.x as usize, f.y as usize);

    if near.iter().any(|v| empty(v.to_f64())) {
        return false;
    }

    // Between the four centers round it, held to the edge's
    let c = f - 0.5;
    let (x0, y0) = (c.x.floor().max(0.0) as usize, c.y.floor().max(0.0) as usize);
    let (x1, y1) = ((x0 + 1).min(width - 1), (y0 + 1).min(height - 1));
    let (tx, ty) = ((c.x - x0 as f64).clamp(0.0, 1.0), (c.y - y0 as f64).clamp(0.0, 1.0));
    let corners = [pixel(x0, y0), pixel(x1, y0), pixel(x0, y1), pixel(x1, y1)];

    if nearest || corners.iter().any(|p| p.iter().any(|v| empty(v.to_f64()))) {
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

/// The target's samples, of the source's type
fn warp<T: Sample + Default>(
    raster: &Raster,
    data: &[T],
    source: Georef,
    target: Georef,
    size: (u32, u32),
    nearest: bool,
) -> Vec<T> {
    let (width, height) = (size.0 as usize, size.1 as usize);
    let bands = raster.bands;
    let shape = (raster.width as usize, raster.height as usize, bands);
    let fill = T::from_f64(raster.nodata.unwrap_or(f64::NAN));
    let mut out = vec![T::default(); width * height * bands];

    rows(&mut out, width, bands, |row, samples| {
        samples.chunks_exact_mut(bands).enumerate().for_each(|(column, pixel)| {
            let p = target.place(column as f64 + 0.5, row as f64 + 0.5);
            let g = target.crs.crs.inverse(p);
            let f = source.pixel_of(source.crs.crs.forward(g.x, g.y));

            if !sample(data, shape, raster.nodata, f, nearest, pixel) {
                pixel.fill(fill);
            }
        });
    });

    out
}

/// A raster from `from` (its own CRS, or another one named) to `to`, its pixels `resolution` of `to`'s units across
/// (default: as many along its diagonal as the source has)
pub(crate) fn reproject(
    raster: &Raster,
    from: Named,
    to: Named,
    resolution: Option<f64>,
    nearest: bool,
) -> Result<Raster, String> {
    let source = Georef {
        crs: from,
        ..raster.georef
    };
    let (north_west, south_east) =
        bounds(&source, raster.width, raster.height, to).ok_or("the image is out of the target CRS")?;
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
    let samples = match &raster.samples {
        Samples::U8(v) => Samples::U8(warp(raster, v, source, target, size, nearest)),
        Samples::U16(v) => Samples::U16(warp(raster, v, source, target, size, nearest)),
        Samples::I16(v) => Samples::I16(warp(raster, v, source, target, size, nearest)),
        Samples::I32(v) => Samples::I32(warp(raster, v, source, target, size, nearest)),
        Samples::F32(v) => Samples::F32(warp(raster, v, source, target, size, nearest)),
        Samples::F64(v) => Samples::F64(warp(raster, v, source, target, size, nearest)),
    };
    // What the pixels out of the source hold: its no-data value, else NaN for floats and 0 for integers
    let nodata = raster.nodata.or(match samples {
        Samples::F32(_) | Samples::F64(_) => Some(f64::NAN),
        _ => Some(0.0),
    });

    Ok(Raster {
        width: size.0,
        height: size.1,
        bands: raster.bands,
        samples,
        georef: target,
        nodata,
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

/// A one-band raster of heights (in `crs`: its own, or another one named) moved to the other system, at each pixel's
/// center
pub(crate) fn heights(raster: &mut Raster, crs: Named, heights: Heights) -> Result<(), String> {
    if raster.bands != 1 {
        return Err(format!("{} bands: heights are one", raster.bands));
    }

    raster.georef.crs = crs;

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
mod tests;
