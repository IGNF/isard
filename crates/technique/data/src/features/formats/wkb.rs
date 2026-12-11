//! Well-Known Binary geometries written into a layer's columns: points, lines, polygons, their multis and collections,
//! either byte order, with Z, M or both (ISO codes 1001 to 3007, or the extended flags of `EWKB`, an SRID read
//! past); Z kept as the height, M left out. A kind takes what GeoJSON's reader takes (`geojson`), the rest read past.

use crate::features::geometry::{GeometryWriter, Kind};
use std::fmt;

/// Why WKB cannot be read
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The bytes end inside a geometry
    Truncated,
    /// A geometry type WKB does not have (its code)
    Type(u32),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Truncated => f.write_str("a WKB geometry cut short"),
            Self::Type(code) => write!(f, "a WKB geometry of type {code}"),
        }
    }
}

impl std::error::Error for Error {}

/// One geometry's bytes written into the current feature of `writer`
///
/// # Errors
/// When the bytes end inside the geometry, or a type is not WKB's
pub fn write(bytes: &[u8], writer: &mut GeometryWriter) -> Result<(), Error> {
    Reader {
        bytes,
        at: 0,
        little: true,
    }
    .geometry(writer)
}

/// Bytes of a `GeoPackage` geometry's envelope, by its indicator (flags bits 1 to 3)
const ENVELOPES: [usize; 5] = [0, 32, 48, 48, 64];

/// A `GeoPackage` geometry blob (its `GP` header: version, flags, SRS id, envelope; then WKB) written into the current
/// feature of `writer`; false for an empty geometry or bytes that are not one (what a blob cut short holds before its
/// end written)
pub fn write_geopackage(blob: &[u8], writer: &mut GeometryWriter) -> bool {
    if !blob.starts_with(b"GP") {
        return false;
    }

    let flags = blob.get(3).copied().unwrap_or(0);
    let Some(&envelope) = ENVELOPES.get(usize::from((flags >> 1) & 7)) else {
        return false;
    };

    if flags & 0x10 != 0 {
        return false;
    }
    blob.get(8 + envelope..).is_some_and(|wkb| write(wkb, writer).is_ok())
}

/// The bytes of one geometry and those nested in it
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    little: bool,
}

/// A geometry's dimensions past x and y
#[derive(Clone, Copy)]
struct Dimensions {
    z: bool,
    m: bool,
}

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        let bytes = self.bytes.get(self.at..self.at + N).ok_or(Error::Truncated)?;

        let mut out = [0; N];

        out.copy_from_slice(bytes);
        self.at += N;
        Ok(out)
    }

    fn u32(&mut self) -> Result<u32, Error> {
        let bytes = self.take::<4>()?;

        Ok(if self.little {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        })
    }

    fn f64(&mut self) -> Result<f64, Error> {
        let bytes = self.take::<8>()?;

        Ok(if self.little {
            f64::from_le_bytes(bytes)
        } else {
            f64::from_be_bytes(bytes)
        })
    }

    /// A position, written or read past; a NaN height (WKB's empty value) as none
    fn position(&mut self, dimensions: Dimensions, writer: Option<&mut GeometryWriter>) -> Result<(), Error> {
        let (x, y) = (self.f64()?, self.f64()?);
        let z = if dimensions.z { Some(self.f64()?) } else { None };

        if dimensions.m {
            self.f64()?;
        }
        if let Some(writer) = writer {
            writer.position(x, y, z.filter(|z| !z.is_nan()));
        }

        Ok(())
    }

    /// A list of positions, a line or a ring: started as a part when written
    fn positions(&mut self, dimensions: Dimensions, mut writer: Option<&mut GeometryWriter>) -> Result<(), Error> {
        let count = self.u32()?;

        if let Some(writer) = writer.as_deref_mut() {
            writer.part();
        }
        for _ in 0..count {
            self.position(dimensions, writer.as_deref_mut())?;
        }

        Ok(())
    }

    /// A polygon's rings: a polygon started for the polygons, its rings as lines for the lines
    fn rings(&mut self, dimensions: Dimensions, mut writer: Option<&mut GeometryWriter>) -> Result<(), Error> {
        let count = self.u32()?;

        if let Some(writer) = writer.as_deref_mut() {
            writer.polygon();
        }
        for _ in 0..count {
            self.positions(dimensions, writer.as_deref_mut())?;
        }

        Ok(())
    }

    fn geometry(&mut self, writer: &mut GeometryWriter) -> Result<(), Error> {
        self.little = self.take::<1>()?[0] == 1;

        let raw = self.u32()?;

        // Extended (EWKB): flags in the high bits, an SRID after the type
        if raw & 0x2000_0000 != 0 {
            self.u32()?;
        }

        let code = raw & 0x0fff_ffff;
        let iso = code / 1000;
        let dimensions = Dimensions {
            z: raw & 0x8000_0000 != 0 || iso == 1 || iso == 3,
            m: raw & 0x4000_0000 != 0 || iso == 2 || iso == 3,
        };
        let kind = writer.kind();

        match code % 1000 {
            1 => self.position(dimensions, (kind == Kind::Points).then_some(writer)),
            2 => self.positions(dimensions, (kind == Kind::Lines).then_some(writer)),
            3 => self.rings(dimensions, (kind != Kind::Points).then_some(writer)),
            // The multis and the collections: each part a geometry of its own
            4..=7 => {
                for _ in 0..self.u32()? {
                    self.geometry(writer)?;
                }
                Ok(())
            }
            _ => Err(Error::Type(code)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A little-endian geometry's header
    fn header(code: u32) -> Vec<u8> {
        let mut bytes = vec![1];

        bytes.extend(code.to_le_bytes());
        bytes
    }

    fn numbers(bytes: &mut Vec<u8>, values: &[f64]) {
        bytes.extend(values.iter().flat_map(|v| v.to_le_bytes()));
    }

    #[test]
    fn a_multipolygon_with_z_as_polygons_and_as_lines() {
        // ISO MultiPolygon Z of one triangle
        let mut bytes = header(1006);

        bytes.extend(1u32.to_le_bytes());
        bytes.extend(header(1003));
        bytes.extend(1u32.to_le_bytes());
        bytes.extend(4u32.to_le_bytes());
        numbers(
            &mut bytes,
            &[0.0, 0.0, 1.0, 1.0, 0.0, 2.0, 1.0, 1.0, 3.0, 0.0, 0.0, 1.0],
        );

        for (kind, offsets) in [
            (Kind::Polygons, vec![vec![0, 1], vec![0, 1], vec![0, 4]]),
            (Kind::Lines, vec![vec![0, 1], vec![0, 4]]),
            (Kind::Points, vec![vec![0, 0]]),
        ] {
            let mut writer = GeometryWriter::new(kind);

            writer.feature();
            write(&bytes, &mut writer).unwrap();

            let geometry = writer.finish();

            assert_eq!(geometry.offsets, offsets);
            if kind != Kind::Points {
                assert_eq!(geometry.heights, Some(vec![1.0, 2.0, 3.0, 1.0]));
            }
        }
    }

    #[test]
    fn a_big_endian_ewkb_point_with_an_srid() {
        let mut bytes = vec![0];

        bytes.extend((0x2000_0001u32).to_be_bytes());
        bytes.extend(2154u32.to_be_bytes());
        bytes.extend(700_000.0f64.to_be_bytes());
        bytes.extend(6_600_000.0f64.to_be_bytes());

        let mut writer = GeometryWriter::new(Kind::Points);

        writer.feature();
        write(&bytes, &mut writer).unwrap();
        assert_eq!(writer.finish().positions, [700_000.0, 6_600_000.0]);
        assert_eq!(
            write(&bytes[..10], &mut GeometryWriter::new(Kind::Points)),
            Err(Error::Truncated)
        );
    }
}
