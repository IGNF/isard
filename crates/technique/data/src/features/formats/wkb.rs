//! Well-Known Binary geometries written into a layer's columns: points, lines, polygons, their multis and collections,
//! either byte order, with Z, M or both (ISO codes 1001 to 3007, or the extended flags of `EWKB`, an SRID read
//! past); Z kept as the height, M left out. A kind takes what GeoJSON's reader takes (`geojson`), the rest read past.
//! Or written each in its own type (`write_mixed`, `write_geopackage_mixed`).

use super::MAX_DEPTH;
use crate::features::geometry::{GeometryWriter, Kind, Position};
use crate::features::mixed_geometries::MixedGeometries;
use std::fmt;

/// Why WKB cannot be read
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The bytes end inside a geometry
    Truncated,
    /// A geometry type not read here (its code): a curve, a surface, triangles, or none of WKB's
    Type(u32),
    /// Collections nested past `MAX_DEPTH`
    Depth,
    /// A position that is not one (an empty point is NaN, NaN), where a geometry is written in its own type
    Position,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Truncated => f.write_str("a WKB geometry cut short"),
            Self::Type(code) => write!(f, "a WKB geometry of type {code}, which is not read"),
            Self::Depth => write!(f, "a WKB geometry nested more than {MAX_DEPTH} deep"),
            Self::Position => f.write_str("a WKB position without numbers"),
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
        depth: 0,
    }
    .write(writer)
}

/// One geometry's bytes written in its own type, as none when they cannot be read
pub fn write_mixed(bytes: &[u8], geometries: &mut MixedGeometries) {
    let mut reader = Reader {
        bytes,
        at: 0,
        little: true,
        depth: 0,
    };

    geometries.geometry(|geometries| {
        let written = reader.write_mixed(None, geometries)?;

        written.then_some(()).ok_or(Error::Position)
    });
}

/// Bytes of a `GeoPackage` geometry's envelope, by its indicator (flags bits 1 to 3: OGC 12-128, 2.1.3)
const ENVELOPES: [usize; 5] = [0, 32, 48, 48, 64];

/// The WKB of a `GeoPackage` geometry blob, after its `GP` header (version, flags, SRS id, envelope); None for an empty
/// geometry or bytes that are not one
fn geopackage_wkb(blob: &[u8]) -> Option<&[u8]> {
    if !blob.starts_with(b"GP") {
        return None;
    }

    let flags = *blob.get(3)?;
    let envelope = ENVELOPES.get(usize::from((flags >> 1) & 7))?;

    if flags & 0x10 != 0 {
        return None;
    }

    blob.get(8 + envelope..)
}

/// A `GeoPackage` geometry blob written into the current feature of `writer`; false for an empty geometry or bytes that
/// are not one (what a blob cut short holds before its end written)
pub fn write_geopackage(blob: &[u8], writer: &mut GeometryWriter) -> bool {
    geopackage_wkb(blob).is_some_and(|wkb| write(wkb, writer).is_ok())
}

/// A `GeoPackage` geometry blob written in its own type, as none for an empty geometry or bytes that are not one
pub fn write_geopackage_mixed(blob: &[u8], geometries: &mut MixedGeometries) {
    match geopackage_wkb(blob) {
        Some(wkb) => write_mixed(wkb, geometries),
        None => geometries.none(),
    }
}

/// The bytes of one geometry and those nested in it
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    little: bool,
    /// How many geometries hold the one read
    depth: usize,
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

    /// A position; a NaN height (WKB's empty value) as none
    fn position(&mut self, dimensions: Dimensions) -> Result<Position, Error> {
        let (x, y) = (self.f64()?, self.f64()?);
        let z = if dimensions.z { Some(self.f64()?) } else { None };

        if dimensions.m {
            self.f64()?;
        }

        Ok((x, y, z.filter(|z| !z.is_nan())))
    }

    /// A position, written or read past
    fn write_position(&mut self, dimensions: Dimensions, writer: Option<&mut GeometryWriter>) -> Result<(), Error> {
        let (x, y, z) = self.position(dimensions)?;

        if let Some(writer) = writer {
            writer.position(x, y, z);
        }

        Ok(())
    }

    /// A list of positions, a line or a ring: started as a part when written
    fn write_positions(
        &mut self,
        dimensions: Dimensions,
        mut writer: Option<&mut GeometryWriter>,
    ) -> Result<(), Error> {
        let count = self.u32()?;

        if let Some(writer) = writer.as_deref_mut() {
            writer.part();
        }
        for _ in 0..count {
            self.write_position(dimensions, writer.as_deref_mut())?;
        }

        Ok(())
    }

    /// A polygon's rings: a polygon started for the polygons, its rings as lines for the lines
    fn write_rings(&mut self, dimensions: Dimensions, mut writer: Option<&mut GeometryWriter>) -> Result<(), Error> {
        let count = self.u32()?;

        if let Some(writer) = writer.as_deref_mut() {
            writer.polygon();
        }
        for _ in 0..count {
            self.write_positions(dimensions, writer.as_deref_mut())?;
        }

        Ok(())
    }

    /// A geometry's header: its byte order, its type's code and its dimensions
    fn header(&mut self) -> Result<(u32, Dimensions), Error> {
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

        Ok((code, dimensions))
    }

    /// What a geometry holds, one level deeper
    fn nested<T>(&mut self, read: impl FnOnce(&mut Self) -> Result<T, Error>) -> Result<T, Error> {
        if self.depth == MAX_DEPTH {
            return Err(Error::Depth);
        }
        self.depth += 1;

        let held = read(self)?;

        self.depth -= 1;
        Ok(held)
    }

    /// A count, written before what it counts, which `each` writes
    fn counted(
        &mut self,
        geometries: &mut MixedGeometries,
        mut each: impl FnMut(&mut Self, &mut MixedGeometries) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let count = self.u32()?;

        geometries.shapes.push(count);
        (0..count).try_for_each(|_| each(self, geometries))
    }

    /// The next geometry written in its own type, or as a part of a multi of `multi`'s type: its counts alone then,
    /// after those of the multi. False, with nothing written, for an empty point and for a multi or a collection that
    /// holds nothing else
    fn write_mixed(&mut self, multi: Option<u32>, geometries: &mut MixedGeometries) -> Result<bool, Error> {
        let start = geometries.shapes.len();
        let (code, dimensions) = self.header()?;
        let kind = code % 1000;

        match multi {
            None => geometries.shapes.push(kind),
            // A multi's parts are of its single type: points in a multipoint (4), lines in 5, polygons in 6
            Some(multi) if multi == kind + 3 => {}
            Some(_) => return Err(Error::Type(code)),
        }

        let write = |position: Position, geometries: &mut MixedGeometries| {
            if !position.0.is_finite() || !position.1.is_finite() {
                return Err(Error::Position);
            }
            geometries.position(position);
            Ok(())
        };
        let position =
            |reader: &mut Self, geometries: &mut MixedGeometries| write(reader.position(dimensions)?, geometries);
        let written = match kind {
            1 => {
                let point = self.position(dimensions)?;
                let empty = point.0.is_nan() && point.1.is_nan();

                if !empty {
                    write(point, geometries)?;
                }
                !empty
            }
            2 => {
                self.counted(geometries, position)?;
                true
            }
            3 => {
                self.counted(geometries, |reader, geometries| reader.counted(geometries, position))?;
                true
            }
            4..=7 => self.nested(|reader| reader.write_parts((kind != 7).then_some(kind), geometries))?,
            _ => return Err(Error::Type(code)),
        };

        if !written {
            geometries.shapes.truncate(start);
        }
        Ok(written)
    }

    /// The parts of a multi of `multi`'s type, or of a collection (None), after the count of those written; false when
    /// it has parts and all are empty
    fn write_parts(&mut self, multi: Option<u32>, geometries: &mut MixedGeometries) -> Result<bool, Error> {
        let count = self.u32()?;
        let count_at = geometries.shapes.len();
        let mut written = 0;

        geometries.shapes.push(0);
        for _ in 0..count {
            written += u32::from(self.write_mixed(multi, geometries)?);
        }
        geometries.shapes[count_at] = written;

        Ok(written > 0 || count == 0)
    }

    /// The next geometry written into the current feature of `writer`
    fn write(&mut self, writer: &mut GeometryWriter) -> Result<(), Error> {
        let (code, dimensions) = self.header()?;
        let kind = writer.kind();

        match code % 1000 {
            1 => self.write_position(dimensions, (kind == Kind::Points).then_some(writer)),
            2 => self.write_positions(dimensions, (kind == Kind::Lines).then_some(writer)),
            3 => self.write_rings(dimensions, (kind != Kind::Points).then_some(writer)),
            // The multis and the collections: each part a geometry of its own
            4..=7 => self.nested(|reader| (0..reader.u32()?).try_for_each(|_| reader.write(writer))),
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

    #[test]
    fn collections_nested_past_the_limit_are_an_error_not_a_stack_overflow() {
        let nested = |levels: usize| {
            let mut bytes: Vec<u8> = (0..levels)
                .flat_map(|_| [header(7), 1u32.to_le_bytes().to_vec()].concat())
                .collect();

            bytes.extend(header(1));
            numbers(&mut bytes, &[2.0, 48.0]);
            bytes
        };
        let points = |bytes: &[u8]| {
            let mut writer = GeometryWriter::new(Kind::Points);

            writer.feature();
            write(bytes, &mut writer).map(|()| writer.finish().positions)
        };

        assert_eq!(points(&nested(100)), Ok(vec![2.0, 48.0]));
        assert_eq!(points(&nested(100_000)), Err(Error::Depth));

        let mut mixed = MixedGeometries::default();

        write_mixed(&nested(100_000), &mut mixed);
        assert_eq!(mixed.shapes, [0]);
    }

    #[test]
    fn an_empty_point_is_a_feature_without_geometry() {
        // OGC 06-103r4 has no empty point; every writer (GEOS, PostGIS, GeoPackage 1.2, 2.1.3.1) makes it NaN, NaN
        let mut bytes = header(1);

        numbers(&mut bytes, &[f64::NAN, f64::NAN]);

        let mut writer = GeometryWriter::new(Kind::Points);

        writer.feature();
        write(&bytes, &mut writer).unwrap();

        let geometry = writer.finish();

        assert_eq!((geometry.offsets, geometry.positions), (vec![vec![0, 0]], vec![]));

        let mut mixed = MixedGeometries::default();

        write_mixed(&bytes, &mut mixed);
        assert_eq!(mixed.shapes, [0]);
        assert_eq!(mixed.positions, [] as [f64; 0]);
    }

    /// A multi or a collection of `parts`
    fn multi(code: u32, parts: &[Vec<u8>]) -> Vec<u8> {
        [
            header(code),
            (parts.len() as u32).to_le_bytes().to_vec(),
            parts.concat(),
        ]
        .concat()
    }

    fn point(x: f64, y: f64) -> Vec<u8> {
        let mut bytes = header(1);

        numbers(&mut bytes, &[x, y]);
        bytes
    }

    #[test]
    fn an_empty_point_among_others_is_left_out_of_its_multi_or_collection() {
        let mixed = |bytes: &[u8]| {
            let mut geometries = MixedGeometries::default();

            write_mixed(bytes, &mut geometries);
            (geometries.shapes, geometries.positions)
        };
        let empty = point(f64::NAN, f64::NAN);
        let some = multi(4, &[point(2.0, 48.0), empty.clone(), point(3.0, 49.0)]);
        let none = multi(4, &[empty.clone(), empty.clone()]);

        assert_eq!(mixed(&some), (vec![4, 2], vec![2.0, 48.0, 3.0, 49.0]));
        assert_eq!(mixed(&none), (vec![0], vec![]));
        assert_eq!(
            mixed(&multi(7, &[empty, none.clone(), some])),
            (vec![7, 1, 4, 2], vec![2.0, 48.0, 3.0, 49.0])
        );
        assert_eq!(mixed(&multi(7, &[none])), (vec![0], vec![]));
        // A position that is half one is damage, not an empty point
        assert_eq!(
            mixed(&multi(4, &[point(2.0, 48.0), point(f64::NAN, 48.0)])),
            (vec![0], vec![])
        );
    }
}
