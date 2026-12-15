//! GeoTIFF read and written (the `tiff` crate, pure Rust): one image, its samples interleaved, of 8 or 16-bit
//! unsigned integers, 16 or 32-bit signed ones, 32 or 64-bit floats, georeferenced by its pixel scale and one tie point
//! (no rotation) in a CRS of its GeoKeys built in. Written back Deflate-compressed, with GDAL's no-data value.

use crate::Named;
use glam::DVec2;
use std::fs::File;
use std::io::{BufReader, BufWriter, Seek, Write};
use std::path::Path;
use tiff::decoder::{Decoder, DecodingResult, Limits};
use tiff::encoder::colortype::{self, ColorType};
use tiff::encoder::compression::DeflateLevel;
use tiff::encoder::{Compression, TiffEncoder, TiffValue};
use tiff::tags::Tag;

/// The GeoKeys read and written: the model's type (projected 1, geographic 2), the raster's (a pixel an area 1, a
/// point 2), the geographic and the projected CRS's codes
const GT_MODEL_TYPE: u16 = 1024;
const GT_RASTER_TYPE: u16 = 1025;
const GEOGRAPHIC_TYPE: u16 = 2048;
const PROJECTED_CS_TYPE: u16 = 3072;
/// `ModelTransformationTag`: a matrix in place of the scale and tie point (a rotated image)
const MODEL_TRANSFORMATION: u16 = 34264;

/// An image's samples, interleaved (each pixel's bands together), its rows from the north
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Samples {
    U8(Vec<u8>),
    U16(Vec<u16>),
    I16(Vec<i16>),
    I32(Vec<i32>),
    F32(Vec<f32>),
    F64(Vec<f64>),
}

/// Where an image is: its CRS, its north-west corner and the size of a pixel (in the CRS's units, both positive)
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Georef {
    pub crs: Named,
    pub origin: DVec2,
    pub pixel: DVec2,
}

impl Georef {
    /// The CRS's coordinates of a place on the image (pixels from its north-west corner: a pixel's center at + 0.5)
    pub fn place(&self, column: f64, row: f64) -> DVec2 {
        DVec2::new(
            self.origin.x + column * self.pixel.x,
            self.origin.y - row * self.pixel.y,
        )
    }

    /// The place on the image (pixels from its north-west corner) of the CRS's coordinates
    pub fn pixel_of(&self, p: DVec2) -> DVec2 {
        DVec2::new(
            (p.x - self.origin.x) / self.pixel.x,
            (self.origin.y - p.y) / self.pixel.y,
        )
    }
}

/// A georeferenced image
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Raster {
    pub width: u32,
    pub height: u32,
    pub bands: usize,
    pub samples: Samples,
    pub georef: Georef,
    /// The samples that mean no data (GDAL's tag)
    pub nodata: Option<f64>,
}

/// Its GeoKeys' CRS (a projected one, else a geographic one) and whether a pixel is a point
fn geokeys(keys: &[u16]) -> Result<(Named, bool), String> {
    let value = |key: u16| {
        keys.get(4..)
            .unwrap_or_default()
            .as_chunks::<4>()
            .0
            .iter()
            .find(|entry| entry[0] == key && entry[1] == 0)
            .map(|entry| entry[3])
    };
    let point = value(GT_RASTER_TYPE) == Some(2);
    let code = value(PROJECTED_CS_TYPE).or_else(|| value(GEOGRAPHIC_TYPE));

    match code {
        Some(32767) | None => Err("its CRS is not an EPSG code (user-defined GeoKeys): --from names it".into()),
        Some(code) => Ok((Named::epsg(u32::from(code))?, point)),
    }
}

impl Raster {
    /// A GeoTIFF's first image
    pub fn read(path: &Path) -> Result<Self, String> {
        let at = |e: tiff::TiffError| format!("{}: {e}", path.display());
        let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut decoder = Decoder::new(BufReader::new(file))
            .map_err(at)?
            .with_limits(Limits::unlimited());
        let (width, height) = decoder.dimensions().map_err(at)?;
        let bands = match decoder.colortype().map_err(at)? {
            tiff::ColorType::Gray(_) => 1,
            tiff::ColorType::GrayA(_) => 2,
            tiff::ColorType::RGB(_) => 3,
            tiff::ColorType::RGBA(_) => 4,
            tiff::ColorType::Multiband { num_samples, .. } => usize::from(num_samples),
            other => return Err(format!("{}: {other:?} pixels, not supported", path.display())),
        };

        if decoder.find_tag_unsigned::<u16>(Tag::PlanarConfiguration).map_err(at)? == Some(2) {
            return Err(format!(
                "{}: its bands in planes, not supported (interleaved only)",
                path.display()
            ));
        }
        if decoder
            .find_tag(Tag::Unknown(MODEL_TRANSFORMATION))
            .map_err(at)?
            .is_some()
            && decoder.find_tag(Tag::ModelPixelScaleTag).map_err(at)?.is_none()
        {
            return Err(format!(
                "{}: a rotated image (a transformation matrix), not supported",
                path.display()
            ));
        }

        let scale = decoder.get_tag_f64_vec(Tag::ModelPixelScaleTag).map_err(at)?;
        let tie = decoder.get_tag_f64_vec(Tag::ModelTiepointTag).map_err(at)?;
        let keys = decoder.get_tag_u16_vec(Tag::GeoKeyDirectoryTag).map_err(at)?;
        let (crs, point) = geokeys(&keys).map_err(|e| format!("{}: {e}", path.display()))?;
        let nodata = decoder
            .find_tag(Tag::GdalNodata)
            .map_err(at)?
            .and_then(|v| v.into_string().ok())
            .and_then(|s| s.trim_matches(char::from(0)).trim().parse().ok());
        let ([sx, sy, ..], [i, j, _, x, y, ..]) = (scale.as_slice(), tie.as_slice()) else {
            return Err(format!("{}: no pixel scale or tie point", path.display()));
        };
        let pixel = DVec2::new(*sx, sy.abs());
        // The tie point's pixel to the north-west corner; a pixel that is a point tied by its center
        let half = if point { 0.5 } else { 0.0 };
        let origin = DVec2::new(x - (i + half) * pixel.x, y + (j + half) * pixel.y);
        let samples = match decoder.read_image().map_err(at)? {
            DecodingResult::U8(v) => Samples::U8(v),
            DecodingResult::U16(v) => Samples::U16(v),
            DecodingResult::I16(v) => Samples::I16(v),
            DecodingResult::I32(v) => Samples::I32(v),
            DecodingResult::F32(v) => Samples::F32(v),
            DecodingResult::F64(v) => Samples::F64(v),
            _ => return Err(format!("{}: its sample format, not supported", path.display())),
        };

        Ok(Self {
            width,
            height,
            bands,
            samples,
            georef: Georef { crs, origin, pixel },
            nodata,
        })
    }

    /// Its GeoKeys
    fn geokeys(&self) -> Vec<u16> {
        let code = u16::try_from(self.georef.crs.code).unwrap_or(32767);
        let (model, key) = if self.georef.crs.crs.is_geographic() {
            (2, GEOGRAPHIC_TYPE)
        } else {
            (1, PROJECTED_CS_TYPE)
        };

        vec![
            1,
            1,
            0,
            3,
            GT_MODEL_TYPE,
            0,
            1,
            model,
            GT_RASTER_TYPE,
            0,
            1,
            1,
            key,
            0,
            1,
            code,
        ]
    }

    /// Its image and tags through an encoder of the color type `C`
    fn encode<C: ColorType, W: Write + Seek>(
        &self,
        encoder: &mut TiffEncoder<W>,
        data: &[C::Inner],
    ) -> tiff::TiffResult<()>
    where
        [C::Inner]: TiffValue,
    {
        let mut image = encoder.new_image::<C>(self.width, self.height)?;
        let g = self.georef;

        image
            .encoder()
            .write_tag(Tag::ModelPixelScaleTag, &[g.pixel.x, g.pixel.y, 0.0][..])?;
        image
            .encoder()
            .write_tag(Tag::ModelTiepointTag, &[0.0, 0.0, 0.0, g.origin.x, g.origin.y, 0.0][..])?;
        image
            .encoder()
            .write_tag(Tag::GeoKeyDirectoryTag, self.geokeys().as_slice())?;
        if let Some(nodata) = self.nodata {
            image
                .encoder()
                .write_tag(Tag::GdalNodata, nodata.to_string().as_str())?;
        }

        image.write_data(data)
    }

    /// Written to a GeoTIFF
    pub fn write(&self, path: &Path) -> Result<(), String> {
        let file = File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut encoder = TiffEncoder::new(BufWriter::new(file))
            .map_err(|e| e.to_string())?
            .with_compression(Compression::Deflate(DeflateLevel::Balanced));
        let written = match (&self.samples, self.bands) {
            (Samples::U8(v), 1) => self.encode::<colortype::Gray8, _>(&mut encoder, v),
            (Samples::U8(v), 3) => self.encode::<colortype::RGB8, _>(&mut encoder, v),
            (Samples::U8(v), 4) => self.encode::<colortype::RGBA8, _>(&mut encoder, v),
            (Samples::U16(v), 1) => self.encode::<colortype::Gray16, _>(&mut encoder, v),
            (Samples::U16(v), 3) => self.encode::<colortype::RGB16, _>(&mut encoder, v),
            (Samples::U16(v), 4) => self.encode::<colortype::RGBA16, _>(&mut encoder, v),
            (Samples::I16(v), 1) => self.encode::<colortype::GrayI16, _>(&mut encoder, v),
            (Samples::I32(v), 1) => self.encode::<colortype::GrayI32, _>(&mut encoder, v),
            (Samples::F32(v), 1) => self.encode::<colortype::Gray32Float, _>(&mut encoder, v),
            (Samples::F32(v), 3) => self.encode::<colortype::RGB32Float, _>(&mut encoder, v),
            (Samples::F64(v), 1) => self.encode::<colortype::Gray64Float, _>(&mut encoder, v),
            (_, bands) => {
                return Err(format!(
                    "{}: {bands} bands of this sample format, not written",
                    path.display()
                ));
            }
        };

        written.map_err(|e| format!("{}: {e}", path.display()))
    }
}

#[cfg(test)]
pub(crate) mod tests {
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
}
