//! Classic NetCDF (CDF-1, CDF-2 with 64-bit offsets, CDF-5 with 64-bit sizes): its dimensions, attributes and
//! variables, the variables over latitude and longitude read as grids with the CF conventions (`scale_factor`,
//! `add_offset`, `_FillValue` and `missing_value`, a time coordinate in units "since" a date), one grid for each of the
//! other dimensions' indexes (a time, a level)

use super::west_east;
use isard_data::grids::Grid;
use isard_map::time::dates;

/// An attribute's values: text, or numbers
#[derive(Clone, Debug)]
enum Value {
    Text(String),
    Numbers(Vec<f64>),
}

impl Value {
    fn text(&self) -> Option<&str> {
        match self {
            Self::Text(t) => Some(t.trim_end_matches('\0')),
            Self::Numbers(_) => None,
        }
    }

    fn number(&self) -> Option<f64> {
        match self {
            Self::Numbers(n) => n.first().copied(),
            Self::Text(_) => None,
        }
    }
}

/// A variable of the header: its dimensions (indexes), attributes, type, size of its record or of all of it, and
/// where its data begins
#[derive(Clone, Debug)]
struct Variable {
    name: String,
    dims: Vec<usize>,
    attributes: Vec<(String, Value)>,
    kind: u32,
    size: u64,
    begin: u64,
}

impl Variable {
    fn attribute(&self, name: &str) -> Option<&Value> {
        self.attributes.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    fn text(&self, name: &str) -> Option<&str> {
        self.attribute(name).and_then(Value::text)
    }
}

/// The header: records, dimensions (name, length; 0 the record dimension), variables
struct Header {
    records: usize,
    /// Bytes from a record to the next (`record_size`)
    record_size: u64,
    dims: Vec<(String, usize)>,
    variables: Vec<Variable>,
}

/// Bytes of a value of a NetCDF type, None for a type not read
fn type_size(kind: u32) -> Option<usize> {
    match kind {
        1 | 2 | 7 => Some(1),
        3 | 8 => Some(2),
        4 | 5 | 9 => Some(4),
        6 | 10 | 11 => Some(8),
        _ => None,
    }
}

/// A big-endian reader of the header
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    /// CDF-5: sizes and counts on 8 octets
    wide: bool,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let end = self.at.checked_add(n).ok_or("header past the end of the file")?;
        let s = self.bytes.get(self.at..end).ok_or("header past the end of the file")?;

        self.at += n;

        Ok(s)
    }

    fn u32(&mut self) -> Result<u32, String> {
        let s = self.take(4)?;

        Ok(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
    }

    fn u64(&mut self) -> Result<u64, String> {
        Ok((u64::from(self.u32()?) << 32) | u64::from(self.u32()?))
    }

    /// A count or a size: 4 octets, 8 in CDF-5
    fn count(&mut self) -> Result<usize, String> {
        let n = if self.wide { self.u64()? } else { u64::from(self.u32()?) };

        usize::try_from(n).map_err(|_| "count too large".into())
    }

    /// A name: its length, its bytes, padded to 4
    fn name(&mut self) -> Result<String, String> {
        let n = self.count()?;
        let s = String::from_utf8_lossy(self.take(n)?).into_owned();

        self.take((4 - n % 4) % 4)?;

        Ok(s)
    }

    /// A list's tag and count (0 0: absent)
    fn list(&mut self, tag: u32) -> Result<usize, String> {
        let found = self.u32()?;
        let n = self.count()?;

        if found == tag || (found == 0 && n == 0) {
            Ok(n)
        } else {
            Err(format!("list of tag {found}, {tag} expected"))
        }
    }

    fn attributes(&mut self) -> Result<Vec<(String, Value)>, String> {
        let n = self.list(0x0C)?;

        (0..n)
            .map(|_| {
                let name = self.name()?;
                let kind = self.u32()?;
                let count = self.count()?;
                let size = type_size(kind).ok_or(format!("attribute of type {kind}"))?;
                let bytes = self
                    .take(count.checked_mul(size).ok_or("attribute too large")?)?
                    .to_vec();

                self.take((4 - (count * size) % 4) % 4)?;

                let value = if kind == 2 {
                    Value::Text(String::from_utf8_lossy(&bytes).into_owned())
                } else {
                    Value::Numbers((0..count).map(|i| number(&bytes, i * size, kind)).collect())
                };

                Ok((name, value))
            })
            .collect()
    }
}

/// A value of a NetCDF type at `at` of `bytes` (big-endian), as f64
fn number(bytes: &[u8], at: usize, kind: u32) -> f64 {
    let b = |n: usize| -> &[u8] { bytes.get(at..at + n).unwrap_or(&[0; 8][..n]) };

    match kind {
        1 => f64::from(b(1)[0] as i8),
        7 | 2 => f64::from(b(1)[0]),
        3 => f64::from(i16::from_be_bytes([b(2)[0], b(2)[1]])),
        8 => f64::from(u16::from_be_bytes([b(2)[0], b(2)[1]])),
        4 => f64::from(i32::from_be_bytes(b(4).try_into().unwrap_or([0; 4]))),
        9 => f64::from(u32::from_be_bytes(b(4).try_into().unwrap_or([0; 4]))),
        5 => f64::from(f32::from_be_bytes(b(4).try_into().unwrap_or([0; 4]))),
        6 => f64::from_be_bytes(b(8).try_into().unwrap_or([0; 8])),
        10 => i64::from_be_bytes(b(8).try_into().unwrap_or([0; 8])) as f64,
        11 => u64::from_be_bytes(b(8).try_into().unwrap_or([0; 8])) as f64,
        _ => f64::NAN,
    }
}

fn header(bytes: &[u8]) -> Result<Header, String> {
    let version = *bytes.get(3).ok_or("file too short")?;

    if !matches!(version, 1 | 2 | 5) {
        return Err(format!(
            "NetCDF version {version} (classic 1, 2 and 5 are read; NetCDF-4 is HDF5)"
        ));
    }

    let mut r = Reader {
        bytes,
        at: 4,
        wide: version == 5,
    };
    let numrecs = if r.wide { r.u64()? } else { u64::from(r.u32()?) };
    let dims = (0..r.list(0x0A)?)
        .map(|_| Ok((r.name()?, r.count()?)))
        .collect::<Result<Vec<_>, String>>()?;
    // The global attributes: not needed
    r.attributes()?;

    let variables = (0..r.list(0x0B)?)
        .map(|_| {
            let name = r.name()?;
            let ndims = r.count()?;
            let dim_ids = (0..ndims).map(|_| r.count()).collect::<Result<Vec<_>, _>>()?;

            if dim_ids.iter().any(|&d| d >= dims.len()) {
                return Err("a variable over a dimension that is not".to_string());
            }

            let attributes = r.attributes()?;
            let kind = r.u32()?;
            let size = r.count()? as u64;
            let begin = if version == 1 { u64::from(r.u32()?) } else { r.u64()? };

            Ok(Variable {
                name,
                dims: dim_ids,
                attributes,
                kind,
                size,
                begin,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let record_size = record_size(&dims, &variables)?;
    // The records the file holds after its first record variable: no more are read (a count past them read the same
    // bytes again and again with a record size of 0, a grid allocated each time), and a streaming file's count, all
    // ones, is them
    let streaming = if r.wide { u64::MAX } else { u64::from(u32::MAX) };
    let first = variables
        .iter()
        .filter(|v| over_records(&dims, v))
        .map(|v| v.begin)
        .min();
    let records = match first {
        Some(begin) if record_size > 0 => {
            let held = (bytes.len() as u64).saturating_sub(begin) / record_size;

            if numrecs == streaming { held } else { numrecs.min(held) }
        }
        Some(_) => 0,
        None => numrecs,
    };

    Ok(Header {
        records: usize::try_from(records).map_err(|_| "too many records")?,
        record_size,
        dims,
        variables,
    })
}

/// Whether a variable is a record variable: its first dimension the record dimension (of length 0)
fn over_records(dims: &[(String, usize)], v: &Variable) -> bool {
    v.dims.first().is_some_and(|&d| dims[d].1 == 0)
}

/// Bytes from a record to the next: the record variables' sizes, a single one's unpadded; each must hold its values of
/// a record, else records would overlap
fn record_size(dims: &[(String, usize)], variables: &[Variable]) -> Result<u64, String> {
    let of_records: Vec<&Variable> = variables.iter().filter(|v| over_records(dims, v)).collect();
    // A record variable's values in one record (a type not read: none)
    let slab = |v: &Variable| -> Result<u64, String> {
        let Some(size) = type_size(v.kind) else {
            return Ok(0);
        };

        v.dims[1..]
            .iter()
            .try_fold(size as u64, |a, &d| a.checked_mul(dims[d].1 as u64))
            .ok_or_else(|| "a record too large".to_string())
    };

    if let [v] = of_records[..] {
        return slab(v);
    }
    for v in &of_records {
        if slab(v)? > v.size {
            return Err(format!("variable {}: its values larger than its size", v.name));
        }
    }

    of_records
        .iter()
        .try_fold(0u64, |a, w| a.checked_add(w.size))
        .ok_or_else(|| "a record too large".into())
}

/// The values of a variable from its first value `from`, `count` of them, as f64 (raw: no scale nor fill)
fn values(
    bytes: &[u8],
    h: &Header,
    v: &Variable,
    record: usize,
    from: usize,
    count: usize,
) -> Result<Vec<f64>, String> {
    let size = type_size(v.kind).ok_or(format!("variable {} of type {}", v.name, v.kind))?;
    let record_size = if over_records(&h.dims, v) { h.record_size } else { 0 };
    let start = (record as u64)
        .checked_mul(record_size)
        .and_then(|r| v.begin.checked_add(r))
        .and_then(|s| s.checked_add((from as u64).checked_mul(size as u64)?))
        .and_then(|s| usize::try_from(s).ok())
        .ok_or("offset too large")?;
    let end = count
        .checked_mul(size)
        .and_then(|n| start.checked_add(n))
        .ok_or("too many values")?;
    let data = bytes
        .get(start..end)
        .ok_or(format!("variable {} past the end of the file", v.name))?;

    Ok((0..count).map(|i| number(data, i * size, v.kind)).collect())
}

/// Whether a variable is a latitude or a longitude: by its standard name or units (CF 4.1 and 4.2), or by its name,
/// isard's own tolerance; `x` and `y` only without units or in degrees, a projected grid's being in metres
fn is_axis(v: &Variable, latitude: bool) -> bool {
    let (standard, units, names): (&str, &[&str], &[&str]) = if latitude {
        (
            "latitude",
            &[
                "degrees_north",
                "degree_north",
                "degree_N",
                "degrees_N",
                "degreeN",
                "degreesN",
            ],
            &["lat", "latitude"],
        )
    } else {
        (
            "longitude",
            &[
                "degrees_east",
                "degree_east",
                "degree_E",
                "degrees_E",
                "degreeE",
                "degreesE",
            ],
            &["lon", "longitude"],
        )
    };

    let name = v.name.to_ascii_lowercase();

    v.text("standard_name") == Some(standard)
        || v.text("units").is_some_and(|u| units.contains(&u))
        || names.contains(&name.as_str())
        || (name == if latitude { "y" } else { "x" }
            && v.text("units")
                .is_none_or(|units| units.is_empty() || units.to_ascii_lowercase().starts_with("deg")))
}

/// A dimension's length (the record dimension's: the records)
fn length(h: &Header, d: usize) -> usize {
    if h.dims[d].1 == 0 { h.records } else { h.dims[d].1 }
}

/// The coordinate variable of a dimension: of its name, over it alone
fn coordinate(h: &Header, d: usize) -> Option<&Variable> {
    h.variables.iter().find(|v| v.dims == [d] && v.name == h.dims[d].0)
}

/// The grid of a file: its sides, whether its latitudes go up and its longitudes down, its corners
struct Axes {
    width: usize,
    height: usize,
    ascending: bool,
    westward: bool,
    bounds: [f64; 4],
}

/// Longitudes going on the same way: those of a grid across the antimeridian (179, -180) go on past 180°. A step the
/// axis's way is kept, however long: half the world or more between two columns is a coarse grid's
fn unwrapped(mut longitudes: Vec<f64>) -> Vec<f64> {
    // The way most steps go, those over half a turn left out: they may be the way back across the antimeridian. Without
    // any other, east
    let ways: f64 = longitudes
        .windows(2)
        .map(|pair| pair[1] - pair[0])
        .filter(|step| step.abs() <= 180.0)
        .map(f64::signum)
        .sum();
    let way = if ways < 0.0 { -1.0 } else { 1.0 };

    for i in 1..longitudes.len() {
        let back = (longitudes[i - 1] - longitudes[i]) * way;

        if back > 0.0 {
            longitudes[i] += (back / 360.0).ceil() * 360.0 * way;
        }
    }

    longitudes
}

/// Whether coordinates are evenly spaced, each within a tenth of a step of its place: coordinates rounded to a few
/// decimals are, and a Gaussian grid's latitudes; a Mercator grid's are not
fn is_even(coordinates: &[f64]) -> bool {
    let (first, last) = (coordinates[0], coordinates[coordinates.len() - 1]);
    let step = (last - first) / (coordinates.len() - 1) as f64;

    step != 0.0
        && coordinates
            .iter()
            .enumerate()
            .all(|(i, x)| (x - (first + i as f64 * step)).abs() <= step.abs() / 10.0)
}

/// The value the library writes where none was given, for a type (`netcdf.h`, `NC_FILL_…`); none for bytes and text,
/// all of whose values may be data
fn default_fill(kind: u32) -> Option<f64> {
    match kind {
        3 => Some(-32_767.0),
        4 => Some(-2_147_483_647.0),
        5 | 6 => Some(f64::from(9.969_21e36_f32)),
        8 => Some(65_535.0),
        9 => Some(4_294_967_295.0),
        10 => Some(-9_223_372_036_854_775_806_i64 as f64),
        11 => Some(18_446_744_073_709_551_614_u64 as f64),
        _ => None,
    }
}

/// The grids of the variables over latitude and longitude of a classic `NetCDF` file
///
/// # Errors
///
/// When the file is malformed, of a version not read, has no latitude and longitude, or all its variables
/// over them are laid out by longitude first
pub fn read(bytes: &[u8]) -> Result<Vec<Grid>, String> {
    let h = header(bytes)?;
    let axis = |latitude: bool| (0..h.dims.len()).find(|&d| coordinate(&h, d).is_some_and(|v| is_axis(v, latitude)));
    let (Some(lat), Some(lon)) = (axis(true), axis(false)) else {
        return Err("no latitude and longitude coordinates".into());
    };
    let read_axis = |d: usize| -> Result<Vec<f64>, String> {
        let v = coordinate(&h, d).ok_or("no coordinate")?;

        values(bytes, &h, v, 0, 0, length(&h, d))
    };
    let (lats, lons) = (read_axis(lat)?, unwrapped(read_axis(lon)?));
    let (height, width) = (lats.len(), lons.len());

    if width < 2 || height < 2 {
        return Err("a grid of fewer than 2 × 2 points".into());
    }
    for (d, coordinates) in [(lat, &lats), (lon, &lons)] {
        if !is_even(coordinates) {
            return Err(format!(
                "coordinates {} not evenly spaced (such a grid is not read)",
                h.dims[d].0
            ));
        }
    }

    // Longitudes going west: the columns turned round, from the westmost
    let westward = lons[width - 1] < lons[0];
    let (westmost, eastmost) = if westward {
        (lons[width - 1], lons[0])
    } else {
        (lons[0], lons[width - 1])
    };
    let (west, east) = west_east(westmost, (eastmost - westmost) / (width - 1) as f64, width);
    let grid = Axes {
        width,
        height,
        ascending: lats[height - 1] > lats[0],
        westward,
        bounds: [west, lats[0].min(lats[height - 1]), east, lats[0].max(lats[height - 1])],
    };
    let mut grids = Vec::new();

    for v in &h.variables {
        let n = v.dims.len();

        if n >= 2 && v.dims[n - 2] == lat && v.dims[n - 1] == lon {
            grids.extend(variable_grids(bytes, &h, v, &grid)?);
        }
    }
    if grids.is_empty()
        && let Some(turned) = h.variables.iter().find(|v| v.dims.ends_with(&[lon, lat]))
    {
        return Err(format!(
            "{}: laid out by longitude then latitude (only latitude then longitude is read)",
            turned.name
        ));
    }

    Ok(grids)
}

/// The grids of a variable over latitude and longitude: one for each index of its leading dimensions (a time, a
/// level), its values scaled, its fill values none
fn variable_grids(bytes: &[u8], h: &Header, v: &Variable, axes: &Axes) -> Result<Vec<Grid>, String> {
    let &Axes {
        width,
        height,
        ascending,
        westward,
        bounds,
    } = axes;
    let leading = &v.dims[..v.dims.len() - 2];
    let shape: Vec<usize> = leading.iter().map(|&d| length(h, d)).collect();
    let fill = v.attribute("_FillValue").and_then(Value::number);
    let missing = v.attribute("missing_value").and_then(Value::number);
    // The values that say there is none: both attributes', else the type's default for the first
    let missing: Vec<f64> = fill
        .or_else(|| default_fill(v.kind))
        .into_iter()
        .chain(missing)
        .collect();
    let scale = v.attribute("scale_factor").and_then(Value::number).unwrap_or(1.0);
    let offset = v.attribute("add_offset").and_then(Value::number).unwrap_or(0.0);
    let is_record = leading.first().is_some_and(|&d| h.dims[d].1 == 0);

    (0..shape.iter().product::<usize>())
        .map(|k| {
            // This grid's index along each leading dimension, the last one varying fastest
            let mut rest = k;
            let mut index = vec![0; shape.len()];

            for (i, &s) in index.iter_mut().zip(&shape).rev() {
                *i = rest % s.max(1);
                rest /= s.max(1);
            }

            // The record (a record variable's first index), then the value it begins at within it
            let (record, within, within_shape) = if is_record {
                (index[0], &index[1..], &shape[1..])
            } else {
                (0, &index[..], &shape[..])
            };
            let points = width.checked_mul(height).ok_or("a grid too large")?;
            let first = within
                .iter()
                .zip(within_shape)
                .try_fold(0usize, |a, (&i, &s)| a.checked_mul(s)?.checked_add(i))
                .and_then(|flat| flat.checked_mul(points))
                .ok_or("a grid too large")?;
            // Read before anything is allocated for it: past the end of the file, an error
            let raw = values(bytes, h, v, record, first, points)?;
            let mut out = vec![f32::NAN; points];

            for (p, x) in raw.into_iter().enumerate() {
                let (row, column) = (p / width, p % width);
                let row = if ascending { height - 1 - row } else { row };
                let column = if westward { width - 1 - column } else { column };

                out[row * width + column] = if missing.iter().any(|m| x.total_cmp(m).is_eq()) || x.is_nan() {
                    f32::NAN
                } else {
                    (x * scale + offset) as f32
                };
            }

            let leading = when_and_where(bytes, h, leading, &index)?;

            Ok(Grid {
                name: v.name.clone(),
                standard_name: v.text("standard_name").map(String::from),
                units: v.text("units").map(String::from),
                level: leading.level,
                member: leading.member,
                time: leading.time,
                width,
                height,
                bounds,
                values: out,
            })
        })
        .collect()
}

/// What a grid's leading dimensions say of it
#[derive(Debug, Default, PartialEq)]
struct Leading {
    /// A coordinate in units "since" a date
    time: Option<f64>,
    /// An ensemble's member: a coordinate of standard name `realization`
    member: Option<i32>,
    /// Another coordinate: its dimension's name and its value
    level: Option<(String, f64)>,
}

/// A grid's time, member and level from its leading dimensions
fn when_and_where(bytes: &[u8], h: &Header, leading: &[usize], index: &[usize]) -> Result<Leading, String> {
    let mut found = Leading::default();

    for (&d, &i) in leading.iter().zip(index) {
        let Some(c) = coordinate(h, d) else { continue };
        let (record, from) = if h.dims[d].1 == 0 { (i, 0) } else { (0, i) };
        let value = values(bytes, h, c, record, from, 1)?
            .first()
            .copied()
            .unwrap_or(f64::NAN);

        match c.text("units").and_then(dates::units) {
            Some((unit, epoch)) => {
                // CF 4.4: another calendar (of 360 days, without leap years) counts other days
                let calendar = c.text("calendar").unwrap_or("standard").to_ascii_lowercase();

                if !["standard", "gregorian", "proleptic_gregorian"].contains(&calendar.as_str()) {
                    return Err(format!("time in the calendar {calendar} (not read)"));
                }
                found.time = Some(epoch + value * unit);
            }
            None if c.text("standard_name") == Some("realization") => found.member = Some(value as i32),
            None => found.level = Some((h.dims[d].0.clone(), value)),
        }
    }

    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cf_file_is_read_with_its_scale_fill_values_and_times() {
        let grids = read(include_bytes!("../../data/fields/wind_cf.nc")).unwrap();

        // u10 and v10, at two times each
        assert_eq!(grids.len(), 4);

        let u: Vec<&Grid> = grids.iter().filter(|g| g.name == "u10").collect();
        let v: Vec<&Grid> = grids.iter().filter(|g| g.name == "v10").collect();

        assert_eq!((u.len(), v.len()), (2, 2));
        assert_eq!(u[0].standard_name.as_deref(), Some("eastward_wind"));
        assert_eq!((u[0].width, u[0].height), (5, 4));
        // Latitudes 49 to 47.5 from the north: rows as they are
        assert_eq!(u[0].bounds, [1.0, 47.5, 3.0, 49.0]);
        // The first time at 22 October 2026 00:00 UTC, the next 3 hours later
        assert_eq!(u[0].time, Some(1_792_627_200_000.0));
        assert_eq!(u[1].time, Some(1_792_627_200_000.0 + 3.0 * 3_600_000.0));
        // Shorts scaled by 0.01: the point's index times 0.5, plus the time's index; the fill value none
        assert!((u[0].values[3] - 1.5).abs() < 1e-4);
        assert!(u[0].values[7].is_nan());
        assert!((u[1].values[7] - 4.5).abs() < 1e-4);
        assert!((v[1].values[19] - -20.0).abs() < 1e-6);
    }

    #[test]
    fn a_file_cut_short_never_panics_and_one_of_another_version_or_without_axes_is_an_error() {
        let file = include_bytes!("../../data/fields/wind_cf.nc");

        // Cut short anywhere: an error or fewer grids
        for cut in 0..file.len() {
            let _ = read(&file[..cut]);
        }

        let mut version = file.to_vec();

        version[3] = 3;
        assert!(read(&version).is_err());
        assert!(read(b"CDF\x01\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0").is_err());
    }

    #[test]
    fn records_are_those_the_file_holds() {
        let file = include_bytes!("../../data/fields/wind_cf.nc");
        // Its count of records (2) after the magic number
        let with = |records: [u8; 4]| {
            let mut bytes = file.to_vec();

            bytes[4..8].copy_from_slice(&records);
            read(&bytes).map(|grids| grids.len())
        };

        assert_eq!(with([0, 0, 0, 2]), Ok(4));
        // Streaming (all ones): the records that follow, the same two; a count past them, those two too
        assert_eq!(with([0xff; 4]), Ok(4));
        assert_eq!(with([0x7f, 0xff, 0xff, 0xff]), Ok(4));
    }

    /// A classic file (CDF-1) of a variable `u` of floats over `lat` and `lon`, with `attributes` (a name, a float)
    fn file(lat: &[f32], lon: &[f32], attributes: &[(&str, f32)], values: &[f32]) -> Vec<u8> {
        file_of_version(1, lat, lon, attributes, values)
    }

    /// `file` in a version of the format ("The NetCDF Classic Format Specification"): in CDF-5, the counts, the sizes and
    /// the dimensions' numbers take 8 octets instead of 4, and the offsets in CDF-2 too; tags and types always take 4
    fn file_of_version(version: u8, lat: &[f32], lon: &[f32], attributes: &[(&str, f32)], values: &[f32]) -> Vec<u8> {
        let word = |x: usize| (x as u32).to_be_bytes().to_vec();
        let long = |x: usize| (x as u64).to_be_bytes().to_vec();
        let count = |x: usize| if version == 5 { long(x) } else { word(x) };
        let offset = |x: usize| if version == 1 { word(x) } else { long(x) };
        let name = |text: &str| {
            [
                count(text.len()),
                text.as_bytes().to_vec(),
                vec![0; (4 - text.len() % 4) % 4],
            ]
            .concat()
        };
        // A list's tag, 0 for one without elements, then their count
        let list = |tag: usize, length: usize| [word(if length == 0 { 0 } else { tag }), count(length)].concat();
        let floats = |v: &[f32]| v.iter().flat_map(|x| x.to_be_bytes()).collect::<Vec<u8>>();
        let header = |begin: usize| {
            let attributes_written: Vec<u8> = attributes
                .iter()
                .flat_map(|&(text, value)| [name(text), word(5), count(1), value.to_be_bytes().to_vec()].concat())
                .collect();
            let axis = |text: &str, dimension: usize, length: usize, begin: usize| {
                [
                    name(text),
                    count(1),
                    count(dimension),
                    list(0x0C, 0),
                    word(5),
                    count(4 * length),
                    offset(begin),
                ]
                .concat()
            };

            [
                vec![b'C', b'D', b'F', version],
                count(0),
                list(0x0A, 2),
                name("lat"),
                count(lat.len()),
                name("lon"),
                count(lon.len()),
                list(0x0C, 0),
                list(0x0B, 3),
                axis("lat", 0, lat.len(), begin),
                axis("lon", 1, lon.len(), begin + 4 * lat.len()),
                name("u"),
                count(2),
                count(0),
                count(1),
                list(0x0C, attributes.len()),
                attributes_written,
                word(5),
                count(4 * values.len()),
                offset(begin + 4 * (lat.len() + lon.len())),
            ]
            .concat()
        };

        [header(header(0).len()), floats(lat), floats(lon), floats(values)].concat()
    }

    #[test]
    fn rows_from_the_south_and_columns_from_the_east_are_turned_north_first_west_first() {
        let values = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        let grid = |lat: &[f32], lon: &[f32]| read(&file(lat, lon, &[], &values)).unwrap().remove(0);
        let (north_first, south_first) = ([2.0, 1.0, 0.0], [0.0, 1.0, 2.0]);
        let (west_first, east_first) = ([11.0, 12.0], [12.0, 11.0]);

        // The file's values a row of latitude at a time: 1 and 2 on the first latitude written
        for (lat, lon, expected) in [
            (north_first, west_first, [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]),
            (south_first, west_first, [5.0, 6.0, 3.0, 4.0, 1.0, 2.0]),
            (north_first, east_first, [2.0, 1.0, 4.0, 3.0, 6.0, 5.0]),
            (south_first, east_first, [6.0, 5.0, 4.0, 3.0, 2.0, 1.0]),
        ] {
            let grid = grid(&lat, &lon);

            assert_eq!(grid.values, expected, "{lat:?} {lon:?}");
            assert_eq!(grid.bounds, [11.0, 0.0, 12.0, 2.0], "{lat:?} {lon:?}");
        }
    }

    #[test]
    fn the_three_versions_of_the_format_hold_the_same_grid() {
        for version in [1, 2, 5] {
            let attributes = [("scale_factor", 2.0), ("add_offset", 1.0)];
            let bytes = file_of_version(version, &[1.0, 0.0], &[10.0, 11.0], &attributes, &[1.0, 2.0, 3.0, 4.0]);
            let grids = read(&bytes).unwrap_or_else(|error| panic!("CDF-{version}: {error}"));

            assert_eq!(grids.len(), 1, "CDF-{version}");
            assert_eq!(grids[0].name, "u", "CDF-{version}");
            assert_eq!(grids[0].bounds, [10.0, 0.0, 11.0, 1.0], "CDF-{version}");
            assert_eq!(grids[0].values, [3.0, 5.0, 7.0, 9.0], "CDF-{version}");
        }
    }

    #[test]
    fn the_types_cdf_5_adds_are_read() {
        // Their numbers in the specification: 7 NC_UBYTE, 8 NC_USHORT, 9 NC_UINT, 10 NC_INT64, 11 NC_UINT64
        assert_eq!(number(&[0xfe], 0, 7), 254.0);
        assert_eq!(number(&[0xff, 0xfe], 0, 8), 65_534.0);
        assert_eq!(number(&[0xff, 0xff, 0xff, 0xfe], 0, 9), 4_294_967_294.0);
        assert_eq!(number(&(-2_i64).to_be_bytes(), 0, 10), -2.0);
        assert_eq!(number(&(1_u64 << 63).to_be_bytes(), 0, 11), 9_223_372_036_854_775_808.0);
        assert_eq!([7, 8, 9, 10, 11].map(type_size), [1, 2, 4, 8, 8].map(Some));
    }

    #[test]
    fn longitudes_across_the_antimeridian_go_on_east() {
        let grids = read(&file(&[1.0, 0.0], &[178.0, 179.0, -180.0, -179.0], &[], &[1.0; 8])).unwrap();

        assert_eq!(grids[0].bounds, [178.0, 0.0, 181.0, 1.0]);

        let world: Vec<f32> = (0..=180).chain(-179..0).map(|x| x as f32).collect();
        let columns: Vec<f32> = [&world[..], &world[..]].concat();
        let grid = read(&file(&[1.0, 0.0], &world, &[], &columns)).unwrap().remove(0);

        assert_eq!(grid.bounds, [0.0, 0.0, 359.0, 1.0]);
        assert_eq!(grid.values[..3], [0.0, 1.0, 2.0]);
    }

    #[test]
    fn a_step_of_half_the_world_or_more_goes_the_axis_s_way() {
        assert_eq!(unwrapped(vec![-180.0, 180.0]), [-180.0, 180.0]);
        assert_eq!(unwrapped(vec![0.0, 200.0]), [0.0, 200.0]);
        assert_eq!(unwrapped(vec![-180.0, 0.0, 180.0]), [-180.0, 0.0, 180.0]);
        assert_eq!(unwrapped(vec![0.0, 120.0, -120.0]), [0.0, 120.0, 240.0]);
        // Two columns either side of the antimeridian; going west, across it and not
        assert_eq!(unwrapped(vec![179.0, -180.0]), [179.0, 180.0]);
        assert_eq!(unwrapped(vec![-179.0, -180.0, 179.0]), [-179.0, -180.0, -181.0]);
        assert_eq!(unwrapped(vec![180.0, 0.0, -180.0]), [180.0, 0.0, -180.0]);
    }

    #[test]
    fn an_axis_named_latitude_is_one_whatever_its_units_and_a_y_in_metres_is_not() {
        let named = |name: &str, units: &str| Variable {
            name: name.into(),
            dims: vec![0],
            attributes: vec![("units".into(), Value::Text(units.into()))],
            kind: 6,
            size: 0,
            begin: 0,
        };

        assert!(is_axis(&named("lat", "Degrees_north"), true));
        assert!(is_axis(&named("lat", ""), true));
        assert!(is_axis(&named("y", "degrees"), true));
        assert!(!is_axis(&named("y", "m"), true));
        assert!(!is_axis(&named("lon", ""), true));
    }

    #[test]
    fn an_uneven_axis_is_refused_by_name() {
        // Rows of a Mercator grid: closer and closer towards the pole
        let error = read(&file(&[60.0, 45.0, 25.0, 0.0], &[0.0, 1.0], &[], &[1.0; 8])).unwrap_err();

        assert!(error.contains("lat"), "{error}");
        // Coordinates rounded to two decimals are even
        assert!(read(&file(&[1.0, 0.67, 0.33, 0.0], &[0.0, 1.0], &[], &[1.0; 8])).is_ok());
    }

    #[test]
    fn a_value_missing_in_any_of_the_ways_of_the_format_is_none() {
        let values = [-1.0, -2.0, 9.969_21e36, 4.0];
        let missing = |attributes: &[(&str, f32)]| -> Vec<bool> {
            let grids = read(&file(&[1.0, 0.0], &[0.0, 1.0], attributes, &values)).unwrap();

            grids[0].values.iter().map(|x| x.is_nan()).collect()
        };

        // The default fill value of floats (netcdf.h, NC_FILL_FLOAT) where the file names none
        assert_eq!(missing(&[]), [false, false, true, false]);
        assert_eq!(missing(&[("missing_value", -2.0)]), [false, true, true, false]);
        assert_eq!(
            missing(&[("_FillValue", -1.0), ("missing_value", -2.0)]),
            [true, true, false, false]
        );
    }

    #[test]
    fn a_realization_is_a_member_not_a_level() {
        let coordinate = |standard_name: &str| Header {
            records: 0,
            record_size: 0,
            dims: vec![("number".into(), 2)],
            variables: vec![Variable {
                name: "number".into(),
                dims: vec![0],
                attributes: vec![("standard_name".into(), Value::Text(standard_name.into()))],
                kind: 4,
                size: 8,
                begin: 0,
            }],
        };
        let bytes = [0, 0, 0, 1, 0, 0, 0, 5];
        let second = |h: &Header| when_and_where(&bytes, h, &[0], &[1]).expect("its coordinate");

        assert_eq!(second(&coordinate("realization")).member, Some(5));
        assert_eq!(second(&coordinate("height")).level, Some(("number".into(), 5.0)));
    }
}
