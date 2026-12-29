//! GeoTIFF read and written (the `tiff` crate, pure Rust): one image, its samples interleaved, of 8 or 16-bit
//! unsigned integers, 16 or 32-bit signed ones, 32 or 64-bit floats, georeferenced by its pixel scale and one tie point
//! (no rotation) in a CRS of its GeoKeys built in. Written back Deflate-compressed, with GDAL's no-data value.

use crate::Named;
use glam::DVec2;
use isard_layers::xyz::cog::no_data;
use std::fs::File;
use std::io::{BufReader, BufWriter, Seek, Write};
use std::path::Path;
use tiff::decoder::{Decoder, DecodingResult, Limits};
use tiff::encoder::colortype::{self, ColorType};
use tiff::encoder::compression::DeflateLevel;
use tiff::encoder::{Compression, TiffEncoder, TiffKind, TiffValue};
use tiff::tags::{ExtraSamples, Tag};

/// The GeoKeys read and written: the model's type (projected 1, geographic 2), the raster's (a pixel an area 1, a
/// point 2), the geographic and the projected CRS's codes
const GT_MODEL_TYPE: u16 = 1024;
const GT_RASTER_TYPE: u16 = 1025;
const GEOGRAPHIC_TYPE: u16 = 2048;
const PROJECTED_CS_TYPE: u16 = 3072;
/// The code of a CRS the GeoKeys describe themselves, without an EPSG code
const USER_DEFINED: u16 = 32767;
/// `ModelTransformationTag`: a matrix in place of the scale and tie point (a rotated image)
const MODEL_TRANSFORMATION: u16 = 34264;
/// Bytes of samples past which a file is a `BigTIFF`: the offsets of a classic one, of 32 bits, stop at 4 GB, and
/// Deflate can leave noise a little larger than it was
const CLASSIC_BYTES: usize = 4_000_000_000;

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

/// How an image's colors stand with its alpha, the last of its bands
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Alpha {
    /// The colors are as they were before the alpha (TIFF's unassociated alpha)
    Straight,
    /// The colors are already multiplied by it (TIFF's associated alpha)
    Premultiplied,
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
    /// None if its last band is no alpha: a fourth one can be the infrared
    pub alpha: Option<Alpha>,
}

/// Its GeoKeys' CRS (a projected one, else a geographic one; an error for none or one not built in) and whether a pixel
/// is a point
fn geokeys(keys: &[u16]) -> (Result<Named, String>, bool) {
    let value = |key: u16| {
        keys.get(4..)
            .unwrap_or_default()
            .as_chunks::<4>()
            .0
            .iter()
            .find(|entry| entry[0] == key && entry[1] == 0)
            .map(|entry| entry[3])
    };
    let code = value(PROJECTED_CS_TYPE).or_else(|| value(GEOGRAPHIC_TYPE));
    let crs = match code {
        Some(USER_DEFINED) | None => Err("its GeoKeys name no EPSG code".into()),
        Some(code) => Named::epsg(u32::from(code)),
    };

    (crs, value(GT_RASTER_TYPE) == Some(2))
}

impl Raster {
    /// A GeoTIFF's first image, in the CRS `named` by the command's `option`, else in its GeoKeys'
    pub fn read(path: &Path, option: &str, named: Option<Named>) -> Result<Self, String> {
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
        let keys = match decoder.find_tag(Tag::GeoKeyDirectoryTag).map_err(at)? {
            Some(keys) => keys.into_u16_vec().map_err(at)?,
            None => Vec::new(),
        };
        let (own, point) = geokeys(&keys);
        let crs = match named {
            Some(crs) => crs,
            None => own.map_err(|e| format!("{}: {e} ({option} names its CRS)", path.display()))?,
        };
        let nodata = decoder
            .find_tag(Tag::GdalNodata)
            .map_err(at)?
            .and_then(|v| v.into_string().ok());
        // Four bands say nothing of the last one: only this tag declares an alpha, as GDAL reads it
        // (`GTiffRasterBand`'s color interpretation, gtiffrasterband.cpp)
        let extra = decoder
            .find_tag(Tag::ExtraSamples)
            .map_err(at)?
            .and_then(|v| v.into_u16_vec().ok())
            .unwrap_or_default();
        let alpha = match extra.last().copied().and_then(ExtraSamples::from_u16) {
            Some(ExtraSamples::AssociatedAlpha) => Some(Alpha::Premultiplied),
            Some(ExtraSamples::UnassociatedAlpha) => Some(Alpha::Straight),
            _ => None,
        };
        let stored = decoder
            .find_tag_unsigned::<usize>(Tag::SamplesPerPixel)
            .map_err(at)?
            .unwrap_or(1);

        if stored > bands {
            // The `tiff` crate gives the colors alone of an image declared red, green, blue and other bands
            eprintln!("{}: {bands} of its {stored} bands read", path.display());
        }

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
            nodata: nodata.and_then(|text| no_data(text.trim_matches('\0'), matches!(samples, Samples::F32(_)))),
            samples,
            georef: Georef { crs, origin, pixel },
            alpha: alpha.filter(|_| stored == bands),
        })
    }

    /// Whether `write` has an encoding for its bands and their format: an error that names them otherwise
    pub fn check_writable(&self) -> Result<(), String> {
        let bands = self.bands;
        let (format, written): (_, &[usize]) = match self.samples {
            Samples::U8(_) => ("8-bit unsigned", &[1, 3, 4]),
            Samples::U16(_) => ("16-bit unsigned", &[1, 3, 4]),
            Samples::I16(_) => ("16-bit signed", &[1]),
            Samples::I32(_) => ("32-bit signed", &[1]),
            Samples::F32(_) => ("32-bit float", &[1, 3]),
            Samples::F64(_) => ("64-bit float", &[1]),
        };

        if written.contains(&bands) {
            Ok(())
        } else {
            Err(format!(
                "{bands} bands of {format} samples: not written ({written:?} are)"
            ))
        }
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

    /// Its image and tags through an encoder of the color type `C`, `extra` the bands past those of `C`
    fn encode<C: ColorType, W: Write + Seek, K: TiffKind>(
        &self,
        encoder: &mut TiffEncoder<W, K>,
        data: &[C::Inner],
        extra: &[ExtraSamples],
    ) -> tiff::TiffResult<()>
    where
        [C::Inner]: TiffValue,
    {
        let mut image = encoder.new_image::<C>(self.width, self.height)?;
        let g = self.georef;

        if !extra.is_empty() {
            image.extra_samples(extra)?;
        }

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

    /// Its samples through an encoder, by their type and bands
    fn encode_samples<W: Write + Seek, K: TiffKind>(&self, encoder: TiffEncoder<W, K>) -> Result<(), String> {
        let encoder = &mut encoder.with_compression(Compression::Deflate(DeflateLevel::Balanced));
        // Undeclared, an alpha has no meaning for GDAL, and the holes are black
        let alpha: &[ExtraSamples] = match self.alpha {
            Some(Alpha::Straight) => &[ExtraSamples::UnassociatedAlpha],
            Some(Alpha::Premultiplied) => &[ExtraSamples::AssociatedAlpha],
            None => &[],
        };
        // Four bands without an alpha are a first one and three others: `read` would not get the fourth of an image
        // declared as colors
        let others = &[ExtraSamples::Unspecified; 3];
        let written = match (&self.samples, self.bands) {
            (Samples::U8(v), 4) if self.alpha.is_none() => self.encode::<colortype::Gray8, _, _>(encoder, v, others),
            (Samples::U16(v), 4) if self.alpha.is_none() => self.encode::<colortype::Gray16, _, _>(encoder, v, others),
            (Samples::U8(v), 1) => self.encode::<colortype::Gray8, _, _>(encoder, v, &[]),
            (Samples::U8(v), 3 | 4) => self.encode::<colortype::RGB8, _, _>(encoder, v, alpha),
            (Samples::U16(v), 1) => self.encode::<colortype::Gray16, _, _>(encoder, v, &[]),
            (Samples::U16(v), 3 | 4) => self.encode::<colortype::RGB16, _, _>(encoder, v, alpha),
            (Samples::I16(v), 1) => self.encode::<colortype::GrayI16, _, _>(encoder, v, &[]),
            (Samples::I32(v), 1) => self.encode::<colortype::GrayI32, _, _>(encoder, v, &[]),
            (Samples::F32(v), 1) => self.encode::<colortype::Gray32Float, _, _>(encoder, v, &[]),
            (Samples::F32(v), 3) => self.encode::<colortype::RGB32Float, _, _>(encoder, v, &[]),
            (Samples::F64(v), 1) => self.encode::<colortype::Gray64Float, _, _>(encoder, v, &[]),
            (_, bands) => return Err(format!("{bands} bands: not written")),
        };

        written.map_err(|e| e.to_string())
    }

    /// Bytes of its samples in memory
    fn bytes(&self) -> usize {
        match &self.samples {
            Samples::U8(v) => size_of_val(v.as_slice()),
            Samples::U16(v) => size_of_val(v.as_slice()),
            Samples::I16(v) => size_of_val(v.as_slice()),
            Samples::I32(v) => size_of_val(v.as_slice()),
            Samples::F32(v) => size_of_val(v.as_slice()),
            Samples::F64(v) => size_of_val(v.as_slice()),
        }
    }

    /// Written to a GeoTIFF (a `BigTIFF` past 4 GB of samples); the file is not touched for bands that are not written
    /// (`check_writable`)
    pub fn write(&self, path: &Path) -> Result<(), String> {
        self.check_writable()?;

        let at = |e: String| format!("{}: {e}", path.display());
        let file = BufWriter::new(File::create(path).map_err(|e| at(e.to_string()))?);
        let written = if self.bytes() > CLASSIC_BYTES {
            TiffEncoder::new_big(file)
                .map_err(|e| e.to_string())
                .and_then(|encoder| self.encode_samples(encoder))
        } else {
            TiffEncoder::new(file)
                .map_err(|e| e.to_string())
                .and_then(|encoder| self.encode_samples(encoder))
        };

        written.map_err(at)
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
            alpha: None,
        }
    }

    #[test]
    fn written_and_read_again() {
        let path = temporary("heights.tif");
        let raster = heights();

        raster.write(&path).unwrap();

        let read = Raster::read(&path, "--from", None).unwrap();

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
            alpha: None,
        };

        raster.write(&path).unwrap();

        let read = Raster::read(&path, "--from", None).unwrap();

        std::fs::remove_file(&path).unwrap();
        assert_eq!(read, raster);
        assert_eq!(raster.georef.place(1.0, 0.5), DVec2::new(2.5, 48.75));
        assert_eq!(raster.georef.pixel_of(DVec2::new(2.5, 48.75)), DVec2::new(1.0, 0.5));
    }

    #[test]
    fn an_alpha_is_declared_as_it_is() {
        let path = temporary("rgba.tif");

        // TIFF 6: 1 for an associated alpha, 2 for an unassociated one
        for (alpha, declared) in [(Alpha::Premultiplied, 1), (Alpha::Straight, 2)] {
            let raster = Raster {
                width: 2,
                height: 1,
                bands: 4,
                samples: Samples::U8(vec![255, 0, 0, 255, 0, 0, 0, 0]),
                nodata: None,
                alpha: Some(alpha),
                ..heights()
            };

            raster.write(&path).unwrap();

            let mut decoder = Decoder::new(BufReader::new(File::open(&path).unwrap())).unwrap();
            let extra = decoder.get_tag_u16_vec(Tag::ExtraSamples).unwrap();
            let read = Raster::read(&path, "--from", None).unwrap();

            std::fs::remove_file(&path).unwrap();
            assert_eq!(extra, [declared]);
            assert_eq!(read, raster);
        }
    }

    #[test]
    fn an_infrared_band_is_no_alpha() {
        let path = temporary("infrared.tif");

        for samples in [
            Samples::U8(vec![90, 80, 70, 200, 40, 50, 60, 0]),
            Samples::U16(vec![900, 800, 700, 2000, 400, 500, 600, 0]),
        ] {
            let raster = Raster {
                width: 2,
                height: 1,
                bands: 4,
                samples,
                nodata: Some(0.0),
                ..heights()
            };

            raster.write(&path).unwrap();

            let read = Raster::read(&path, "--from", None).unwrap();

            std::fs::remove_file(&path).unwrap();
            assert_eq!(read, raster);
        }
    }

    #[test]
    fn a_big_tiff_reads_back() {
        let path = temporary("big.tif");
        let raster = heights();
        let file = BufWriter::new(File::create(&path).unwrap());

        raster.encode_samples(TiffEncoder::new_big(file).unwrap()).unwrap();

        let version = std::fs::read(&path).unwrap()[2];
        let read = Raster::read(&path, "--from", None).unwrap();

        std::fs::remove_file(&path).unwrap();
        // 43 where a classic TIFF has 42
        assert_eq!(version, 43);
        assert_eq!(read.georef, raster.georef);
    }

    #[test]
    fn geokeys_read() {
        // Projected Lambert-93, a pixel a point
        let keys = [1, 1, 0, 3, 1024, 0, 1, 1, 1025, 0, 1, 2, 3072, 0, 1, 2154];

        assert_eq!(geokeys(&keys), (Ok(Named::epsg(2154).unwrap()), true));
        assert!(geokeys(&[1, 1, 0, 1, 3072, 0, 1, 32767]).0.is_err());
        assert!(geokeys(&[1, 1, 0, 1, 3072, 0, 1, 27572]).0.is_err());
    }

    #[test]
    fn a_crs_without_an_epsg_code_is_named_by_the_option() {
        let path = temporary("user-defined.tif");
        let l93 = Named::epsg(2154).unwrap();
        // A code past 16 bits is written as a user-defined CRS
        let raster = Raster {
            georef: Georef {
                crs: Named {
                    code: 999_999,
                    crs: l93.crs,
                },
                ..heights().georef
            },
            ..heights()
        };

        raster.write(&path).unwrap();

        let unnamed = Raster::read(&path, "--crs", None).unwrap_err();
        let named = Raster::read(&path, "--crs", Some(l93)).unwrap();

        std::fs::remove_file(&path).unwrap();
        assert!(unnamed.contains("--crs"), "{unnamed}");
        assert_eq!(named.georef, heights().georef);
    }

    #[test]
    fn a_no_data_value_read_as_the_floats_hold_it() {
        // GDAL writes the decimal text: neither is a 32-bit float once parsed in 64 bits
        for (text, value) in [("-9999.9", -9999.9f32), ("-3.40282346638529e+38", f32::MIN)] {
            assert_eq!(no_data(text, true), Some(f64::from(value)), "{text}");
        }
    }

    #[test]
    fn bands_that_are_not_written_leave_the_output_alone() {
        let path = temporary("kept.tif");
        let two_bands = Raster {
            width: 1,
            height: 1,
            bands: 2,
            samples: Samples::U8(vec![1, 2]),
            ..heights()
        };

        std::fs::write(&path, "kept").unwrap();

        let error = two_bands.write(&path).unwrap_err();
        let kept = std::fs::read_to_string(&path).unwrap();

        std::fs::remove_file(&path).unwrap();
        assert!(error.starts_with("2 bands of 8-bit unsigned"), "{error}");
        assert_eq!(kept, "kept");
    }
}
