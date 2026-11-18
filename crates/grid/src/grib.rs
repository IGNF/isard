//! GRIB2 (WMO FM 92 edition 2): the messages of a file, each with its fields (sections 4 to 7 may repeat over one
//! grid), on a regular latitude/longitude grid (template 3.0), their values packed simply (5.0), in groups (5.2), in
//! groups of spatial differences of order 1 or 2 (5.3) or with CCSDS (5.42, `ccsds`), with or without a bitmap
//! (section 6)
//!
//! Numbers are big-endian; signed ones have their sign in the top bit (not two's complement). A value is
//! `(R + X × 2^E) / 10^D`, `X` the packed integer, `R` the reference value, `E` and `D` the binary and decimal scale
//! factors.

use crate::{Grid, ccsds, time, west_east};

/// Most points of a grid read (a global grid every 0.03°): a file asking for more is an error, not a huge allocation
const MAX_POINTS: usize = 1 << 27;

/// The grid of a message: its points' count, sides, corner points and how they are scanned
#[derive(Clone, Copy, Debug)]
struct LatLon {
    ni: usize,
    nj: usize,
    /// First and last points (degrees), steps (degrees; 0: from the corners)
    first: (f64, f64),
    last: (f64, f64),
    steps: (f64, f64),
    scanning: u8,
}

/// What section 4 says of a field: its parameter, level and time
#[derive(Clone, Debug, Default)]
struct Product {
    category: u8,
    number: u8,
    level: Option<(u8, f64)>,
    /// Milliseconds after the reference time
    forecast: f64,
}

/// How section 7 packs the values
#[derive(Clone, Debug, Default)]
struct Packing {
    template: u16,
    points: usize,
    reference: f32,
    binary: i32,
    decimal: i32,
    bits: u8,
    /// 5.2 and 5.3: the groups
    missing: u8,
    groups: usize,
    width_reference: u8,
    width_bits: u8,
    length_reference: u32,
    length_increment: u8,
    last_length: u32,
    length_bits: u8,
    /// 5.3: the order of the spatial differences and the octets of their first values
    order: u8,
    extra: u8,
    /// 5.42: CCSDS's flags, samples a block and blocks between two reference samples
    ccsds: Option<(u8, usize, usize)>,
}

/// The fields of the messages of a GRIB2 file
///
/// # Errors
///
/// When a message is malformed or of a grid or a packing not read
pub fn read(bytes: &[u8]) -> Result<Vec<Grid>, String> {
    let mut grids = Vec::new();
    let mut at = 0;

    while at + 16 <= bytes.len() {
        if &bytes[at..at + 4] != b"GRIB" {
            // Bytes between messages (a padding): the next one searched
            at += 1;
            continue;
        }
        if bytes[at + 7] != 2 {
            return Err(format!("GRIB edition {} (only 2 is read)", bytes[at + 7]));
        }

        let length = usize::try_from(u64_at(bytes, at + 8)?).map_err(|_| "message too long")?;
        let message = bytes
            .get(at..at.saturating_add(length))
            .filter(|m| m.len() >= 16)
            .ok_or("message past the end of the file")?;

        message_fields(message, &mut grids)?;
        at += length;
    }

    Ok(grids)
}

/// The fields of one message (`message` from its "GRIB" to its "7777")
fn message_fields(message: &[u8], grids: &mut Vec<Grid>) -> Result<(), String> {
    let discipline = message[6];
    let mut reference = 0.0;
    let mut grid: Option<LatLon> = None;
    let mut product = Product::default();
    let mut packing = Packing::default();
    let mut bitmap: Option<&[u8]> = None;
    let mut at = 16;

    while at + 4 <= message.len() {
        if &message[at..at + 4] == b"7777" {
            break;
        }

        let length = u32_at(message, at)? as usize;
        let section = message
            .get(at..at + length)
            .filter(|_| length >= 5)
            .ok_or("section past the end")?;

        match section[4] {
            1 => reference = reference_time(section)?,
            3 => grid = Some(lat_lon(section)?),
            4 => product = product_of(section)?,
            5 => packing = packing_of(section)?,
            6 => match section.get(5) {
                Some(0) => bitmap = Some(&section[6..]),
                Some(255) => bitmap = None,
                // 254: the bitmap of the field before, kept
                Some(254) => {}
                _ => return Err("a predefined bitmap (not read)".into()),
            },
            7 => {
                let grid = grid.ok_or("data before its grid")?;
                let points = grid
                    .ni
                    .checked_mul(grid.nj)
                    .filter(|&n| n <= MAX_POINTS && packing.points <= n)
                    .ok_or("a grid of more points than read, or fewer than its values")?;
                let values = unpack(&packing, &section[5..], bitmap, points)?;

                grids.push(field(discipline, reference, &grid, &product, values)?);
            }
            _ => {}
        }
        at += length;
    }

    Ok(())
}

/// Section 1's reference time (milliseconds since 1970)
fn reference_time(s: &[u8]) -> Result<f64, String> {
    let year = i64::from(u16_at(s, 12)?);
    let [month, day, hour, minute, second] = *s.get(14..19).ok_or("section 1 too short")? else {
        unreachable!("five octets")
    };

    Ok(time::millis(
        year,
        u32::from(month),
        u32::from(day),
        f64::from(hour) * 3600.0 + f64::from(minute) * 60.0 + f64::from(second),
    ))
}

/// Section 3's regular latitude/longitude grid (template 3.0)
fn lat_lon(s: &[u8]) -> Result<LatLon, String> {
    let template = u16_at(s, 12)?;

    if template != 0 {
        return Err(format!(
            "grid template 3.{template} (only 3.0, latitude/longitude, is read)"
        ));
    }

    let micro = |at: usize| signed32(s, at).map(|v| f64::from(v) * 1e-6);
    let step = |at: usize| u32_at(s, at).map(|v| if v == u32::MAX { 0.0 } else { f64::from(v) * 1e-6 });

    Ok(LatLon {
        ni: u32_at(s, 30)? as usize,
        nj: u32_at(s, 34)? as usize,
        first: (micro(50)?, micro(46)?),
        last: (micro(59)?, micro(55)?),
        steps: (step(63)?, step(67)?),
        scanning: *s.get(71).ok_or("section 3 too short")?,
    })
}

/// Section 4's parameter, level and forecast time (product templates 4.0 to 4.15 share these octets)
fn product_of(s: &[u8]) -> Result<Product, String> {
    let template = u16_at(s, 7)?;

    if template > 15 {
        return Err(format!("product template 4.{template} (not read)"));
    }

    // Its octets up to the level's value
    if s.len() < 28 {
        return Err("section 4 too short".into());
    }

    let unit_ms = match s[17] {
        0 => 60_000.0,
        1 => 3_600_000.0,
        2 => 86_400_000.0,
        10 => 3.0 * 3_600_000.0,
        11 => 6.0 * 3_600_000.0,
        12 => 12.0 * 3_600_000.0,
        13 => 1000.0,
        unit => return Err(format!("time unit {unit} (not read)")),
    };
    let surface = s[22];
    let level = (surface != 255).then(|| {
        let scale = i32::from(signed8(s[23]));
        let value = f64::from(signed32(s, 24).unwrap_or(0));

        (surface, value / 10f64.powi(scale))
    });

    Ok(Product {
        category: s[9],
        number: s[10],
        level,
        forecast: f64::from(signed32(s, 18)?) * unit_ms,
    })
}

/// Section 5's packing (templates 5.0, 5.2, 5.3, 5.42)
fn packing_of(s: &[u8]) -> Result<Packing, String> {
    let template = u16_at(s, 9)?;
    let mut p = Packing {
        template,
        points: u32_at(s, 5)? as usize,
        reference: f32::from_bits(u32_at(s, 11)?),
        binary: i32::from(signed16(s, 15)?),
        decimal: i32::from(signed16(s, 17)?),
        bits: *s.get(19).ok_or("section 5 too short")?,
        ..Packing::default()
    };

    match template {
        0 => {}
        2 | 3 => {
            // Its octets up to the last read, the spatial differences' two for 5.3
            if s.len() < if template == 3 { 49 } else { 47 } {
                return Err("section 5 too short".into());
            }
            p.missing = s[22];
            p.groups = u32_at(s, 31)? as usize;
            p.width_reference = s[35];
            p.width_bits = s[36];
            p.length_reference = u32_at(s, 37)?;
            p.length_increment = s[41];
            p.last_length = u32_at(s, 42)?;
            p.length_bits = s[46];
            if template == 3 {
                p.order = s[47];
                p.extra = s[48];
            }
        }
        42 => {
            if s.len() < 25 {
                return Err("section 5 too short".into());
            }
            p.ccsds = Some((s[21], usize::from(s[22]), usize::from(u16_at(s, 23)?)));
        }
        40 | 41 => {
            return Err(format!(
                "data template 5.{template} (JPEG 2000 or PNG packing, not read)"
            ));
        }
        _ => return Err(format!("data template 5.{template} (not read)")),
    }

    Ok(p)
}

/// The values of section 7 (`data`, after its first 5 octets): one per point of the grid (`points`), not a number
/// where the bitmap has none
fn unpack(p: &Packing, data: &[u8], bitmap: Option<&[u8]>, points: usize) -> Result<Vec<f32>, String> {
    let scale = 2f64.powi(p.binary);
    let decimal = 10f64.powi(-p.decimal);
    let reference = f64::from(p.reference);
    let value = |x: Option<i64>| x.map_or(f32::NAN, |x| ((reference + x as f64 * scale) * decimal) as f32);

    // A constant field (0 bits, simply or CCSDS packed): its value at every point the bitmap has, nothing decoded (a
    // message of a few octets asked for gigabytes of integers)
    if p.bits == 0 && matches!(p.template, 0 | 42) {
        let constant = value(Some(0));

        return (0..points)
            .map(|i| match bitmap {
                None => Ok(constant),
                Some(bits) => Ok(if bitmap_has(bits, i)? { constant } else { f32::NAN }),
            })
            .collect();
    }

    let integers = match p.template {
        0 => simple(p, data)?,
        42 => compressed(p, data)?,
        _ => groups(p, data)?,
    };

    let Some(bits) = bitmap else {
        if integers.len() < points {
            return Err("fewer values than points".into());
        }

        return Ok(integers[..points].iter().map(|&x| value(x)).collect());
    };

    let mut packed = integers.iter();

    (0..points)
        .map(|i| {
            Ok(if bitmap_has(bits, i)? {
                value(*packed.next().ok_or("fewer values than the bitmap's")?)
            } else {
                f32::NAN
            })
        })
        .collect()
}

/// Whether the bitmap (section 6) has a value at point `i`: its bit, from the top of each octet down
fn bitmap_has(bits: &[u8], i: usize) -> Result<bool, String> {
    Ok(bits.get(i / 8).ok_or("bitmap too short")? & (0x80 >> (i % 8)) != 0)
}

/// 5.0: `points` integers of `bits` bits
fn simple(p: &Packing, data: &[u8]) -> Result<Vec<Option<i64>>, String> {
    // All there before anything is allocated
    if p.points
        .checked_mul(usize::from(p.bits))
        .is_none_or(|n| n > data.len() * 8)
    {
        return Err("packed values past the end of the data".into());
    }

    let mut reader = Bits::new(data);

    (0..p.points)
        .map(|_| reader.read(p.bits).map(|x| Some(i64::from(x))))
        .collect()
}

/// 5.42: `points` integers of `bits` bits, CCSDS-compressed (none to decode for a constant field, 0 bits)
fn compressed(p: &Packing, data: &[u8]) -> Result<Vec<Option<i64>>, String> {
    let (flags, block, interval) = p.ccsds.ok_or("section 5 has no CCSDS parameters")?;

    if p.bits == 0 {
        return Ok(vec![Some(0); p.points]);
    }

    let options = ccsds::Options {
        bits: p.bits,
        block,
        interval,
        preprocess: flags & ccsds::PREPROCESS != 0,
        restricted: flags & ccsds::RESTRICTED != 0,
        pad: flags & ccsds::PAD_RSI != 0,
    };

    Ok(ccsds::decode(data, options, p.points)?
        .into_iter()
        .map(|x| Some(i64::from(x)))
        .collect())
}

/// 5.2 and 5.3: the groups' references, widths and lengths, then their values (and for 5.3 the spatial differences
/// undone); None where a value is missing (5.2's missing value management)
fn groups(p: &Packing, data: &[u8]) -> Result<Vec<Option<i64>>, String> {
    if p.template == 3 && p.missing != 0 {
        return Err("missing values in spatial differences (not read)".into());
    }
    if p.groups > p.points.max(1) || p.extra > 4 || p.order > 2 {
        return Err("malformed groups".into());
    }

    let mut reader = Bits::new(data);
    // 5.3: the first values and the smallest difference, `extra` octets each, before the groups
    let mut firsts = [0i64; 2];
    let mut smallest = 0;

    if p.template == 3 {
        for first in firsts.iter_mut().take(usize::from(p.order)) {
            *first = reader.signed(p.extra * 8)?;
        }
        smallest = reader.signed(p.extra * 8)?;
    }

    let references = (0..p.groups)
        .map(|_| reader.read(p.bits))
        .collect::<Result<Vec<_>, _>>()?;

    reader.align();

    let widths = (0..p.groups)
        .map(|_| reader.read(p.width_bits).map(|w| w + u32::from(p.width_reference)))
        .collect::<Result<Vec<_>, _>>()?;

    reader.align();

    // Each length at most the points, and their sum checked: wrapped round (32 bits in wasm), a sum equal to the points
    // let a group of billions of values through
    let mut lengths = (0..p.groups)
        .map(|_| {
            reader.read(p.length_bits).and_then(|l| {
                (l as usize)
                    .checked_mul(usize::from(p.length_increment))
                    .and_then(|l| l.checked_add(p.length_reference as usize))
                    .filter(|&l| l <= p.points)
                    .ok_or_else(|| "malformed groups".to_string())
            })
        })
        .collect::<Result<Vec<_>, _>>()?;

    if let Some(last) = lengths.last_mut() {
        *last = p.last_length as usize;
    }
    if lengths.iter().try_fold(0usize, |a, &l| a.checked_add(l)) != Some(p.points) || widths.iter().any(|&w| w > 32) {
        return Err("malformed groups".into());
    }
    reader.align();

    let mut values = Vec::with_capacity(p.points);
    let all = |bits: u32| if bits >= 64 { u64::MAX } else { (1u64 << bits) - 1 };

    for ((&reference, &width), &length) in references.iter().zip(&widths).zip(&lengths) {
        for _ in 0..length {
            let x = reader.read(width as u8)?;
            // Missing: the group's reference all ones (a constant group), or its value all ones; with the secondary
            // missing values (management 2), all ones less one too
            let (packed, ones) = if width == 0 {
                (u64::from(reference), all(u32::from(p.bits)))
            } else {
                (u64::from(x), all(width))
            };
            let missing = (p.missing != 0 && packed == ones) || (p.missing == 2 && ones > 0 && packed == ones - 1);

            values.push((!missing).then(|| i64::from(reference) + i64::from(x)));
        }
    }

    if p.template == 3 && p.order > 0 {
        undo_differences(&mut values, p.order, firsts, smallest);
    }

    Ok(values)
}

/// 5.3: the values from their spatial differences of order 1 or 2, the first ones given apart
fn undo_differences(values: &mut [Option<i64>], order: u8, firsts: [i64; 2], smallest: i64) {
    let order = usize::from(order);
    let mut x: Vec<i64> = values.iter().map(|v| v.unwrap_or(0)).collect();

    for (i, first) in firsts.iter().enumerate().take(order.min(x.len())) {
        x[i] = *first;
    }
    for j in order..x.len() {
        x[j] += smallest + if order == 1 { x[j - 1] } else { 2 * x[j - 1] - x[j - 2] };
    }
    values.iter_mut().zip(x).for_each(|(v, x)| *v = Some(x));
}

/// A field from a message's sections: its values turned to rows from north to south, west to east
fn field(discipline: u8, reference: f64, grid: &LatLon, product: &Product, values: Vec<f32>) -> Result<Grid, String> {
    let LatLon {
        ni,
        nj,
        first,
        last,
        steps,
        scanning,
    } = *grid;

    if scanning & 0x10 != 0 {
        return Err("rows scanned in alternate directions (not read)".into());
    }

    let east_west = scanning & 0x80 != 0;
    let south_north = scanning & 0x40 != 0;
    let by_columns = scanning & 0x20 != 0;
    let mut out = vec![f32::NAN; ni * nj];

    for (k, v) in values.into_iter().enumerate().take(ni * nj) {
        let (i, j) = if by_columns { (k / nj, k % nj) } else { (k % ni, k / ni) };
        let column = if east_west { ni - 1 - i } else { i };
        let row = if south_north { nj - 1 - j } else { j };

        out[row * ni + column] = v;
    }

    // The westernmost longitude and the step east (from the corners when the step is not given)
    let (west, east) = if east_west {
        (last.0, first.0)
    } else {
        (first.0, last.0)
    };
    let span = (east - west).rem_euclid(360.0);
    let step = if steps.0 > 0.0 {
        steps.0
    } else {
        span / (ni.max(2) - 1) as f64
    };
    let (west, east) = west_east(west, step, ni);
    let (code, standard, units) = parameter(discipline, product.category, product.number);

    Ok(Grid {
        name: code,
        standard_name: standard.map(String::from),
        units: units.map(String::from),
        level: product.level.map(|(kind, value)| (surface(kind), value)),
        time: Some(reference + product.forecast),
        width: ni,
        height: nj,
        bounds: [west, first.1.min(last.1), east, first.1.max(last.1)],
        values: out,
    })
}

/// A parameter's short name (NCEP's), its CF standard name and units: the usual ones of weather maps, else its numbers
fn parameter(discipline: u8, category: u8, number: u8) -> (String, Option<&'static str>, Option<&'static str>) {
    let known = match (discipline, category, number) {
        (0, 0, 0) => Some(("TMP", Some("air_temperature"), "K")),
        (0, 1, 1) => Some(("RH", Some("relative_humidity"), "%")),
        (0, 1, 8) => Some(("APCP", Some("precipitation_amount"), "kg m-2")),
        (0, 2, 1) => Some(("WIND", Some("wind_speed"), "m s-1")),
        (0, 2, 2) => Some(("UGRD", Some("eastward_wind"), "m s-1")),
        (0, 2, 3) => Some(("VGRD", Some("northward_wind"), "m s-1")),
        (0, 2, 22) => Some(("GUST", Some("wind_speed_of_gust"), "m s-1")),
        (0, 3, 0) => Some(("PRES", Some("air_pressure"), "Pa")),
        (0, 3, 1) => Some(("PRMSL", Some("air_pressure_at_mean_sea_level"), "Pa")),
        (10, 1, 2) => Some(("UOGRD", Some("eastward_sea_water_velocity"), "m s-1")),
        (10, 1, 3) => Some(("VOGRD", Some("northward_sea_water_velocity"), "m s-1")),
        _ => None,
    };

    match known {
        Some((code, standard, units)) => (code.into(), standard, Some(units)),
        None => (format!("{discipline}.{category}.{number}"), None, None),
    }
}

/// A fixed surface's kind (code table 4.5)
fn surface(kind: u8) -> String {
    match kind {
        1 => "surface".into(),
        100 => "isobaric".into(),
        101 => "mean sea level".into(),
        102 => "altitude".into(),
        103 => "height above ground".into(),
        160 => "depth below sea level".into(),
        _ => format!("surface {kind}"),
    }
}

/// Bits read from the top of each octet down
struct Bits<'a> {
    data: &'a [u8],
    bit: usize,
}

impl<'a> Bits<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, bit: 0 }
    }

    /// The next `n` bits (32 at most) as an unsigned integer
    fn read(&mut self, n: u8) -> Result<u32, String> {
        let n = usize::from(n);

        if n == 0 {
            return Ok(0);
        }
        if n > 32 || self.bit + n > self.data.len() * 8 {
            return Err("packed values past the end of the data".into());
        }

        let mut value = 0u64;

        for _ in 0..n {
            let byte = self.data[self.bit / 8];

            value = (value << 1) | u64::from((byte >> (7 - self.bit % 8)) & 1);
            self.bit += 1;
        }

        Ok(value as u32)
    }

    /// The next `n` bits as a signed integer, its sign in the top bit
    fn signed(&mut self, n: u8) -> Result<i64, String> {
        let raw = self.read(n)?;

        if n == 0 {
            return Ok(0);
        }

        let sign = 1u32 << (n - 1);
        let magnitude = i64::from(raw & (sign - 1));

        Ok(if raw & sign != 0 { -magnitude } else { magnitude })
    }

    /// To the next octet
    fn align(&mut self) {
        self.bit = self.bit.div_ceil(8) * 8;
    }
}

fn u16_at(b: &[u8], at: usize) -> Result<u16, String> {
    b.get(at..at + 2)
        .map(|s| u16::from_be_bytes([s[0], s[1]]))
        .ok_or_else(|| "file too short".into())
}

fn u32_at(b: &[u8], at: usize) -> Result<u32, String> {
    b.get(at..at + 4)
        .map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or_else(|| "file too short".into())
}

fn u64_at(b: &[u8], at: usize) -> Result<u64, String> {
    Ok((u64::from(u32_at(b, at)?) << 32) | u64::from(u32_at(b, at + 4)?))
}

/// GRIB2's signed numbers: the sign in the top bit
fn signed8(v: u8) -> i8 {
    let magnitude = (v & 0x7f) as i8;

    if v & 0x80 != 0 { -magnitude } else { magnitude }
}

fn signed16(b: &[u8], at: usize) -> Result<i16, String> {
    let v = u16_at(b, at)?;
    let magnitude = (v & 0x7fff) as i16;

    Ok(if v & 0x8000 != 0 { -magnitude } else { magnitude })
}

fn signed32(b: &[u8], at: usize) -> Result<i32, String> {
    let v = u32_at(b, at)?;
    let magnitude = (v & 0x7fff_ffff) as i32;

    Ok(if v & 0x8000_0000 != 0 { -magnitude } else { magnitude })
}

#[cfg(test)]
mod tests;
