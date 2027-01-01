//! GRIB2 (WMO FM 92 edition 2): the messages of a file, each with its fields (sections 4 to 7 may repeat over one
//! grid), on a regular latitude/longitude grid (template 3.0), their values packed simply (5.0), in groups (5.2), in
//! groups of spatial differences of order 1 or 2 (5.3) or with CCSDS (5.42, `ccsds`), with or without a bitmap
//! (section 6)
//!
//! Numbers are big-endian; signed ones have their sign in the top bit (not two's complement). A value is
//! `(R + X × 2^E) / 10^D`, `X` the packed integer, `R` the reference value, `E` and `D` the binary and decimal scale
//! factors.

use super::{ccsds, west_east};
use isard_data::bounds;
use isard_data::grids::Grid;
use isard_map::time::dates;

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
    member: Option<i32>,
    /// Milliseconds after the reference time: when it is valid, or where its interval starts
    forecast: f64,
    /// Where its interval ends (milliseconds since 1970), of a field over one (an accumulation, a mean, an extreme)
    interval_end: Option<f64>,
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
    /// Code table 5.5: 0 no missing value, 1 the primary ones, 2 the secondary ones too
    missing_management: u8,
    groups: usize,
    width_reference: u8,
    width_bits: u8,
    length_reference: u32,
    length_increment: u8,
    last_length: u32,
    length_bits: u8,
    /// 5.3: the order of the spatial differences and the octets of their first values
    order: u8,
    difference_octets: u8,
    /// 5.42: CCSDS's flags, samples a block and blocks between two reference samples
    ccsds: Option<(u8, usize, usize)>,
}

/// The fields of the messages of a GRIB2 file
///
/// # Errors
///
/// When a message is malformed or of a grid or a packing not read, said with its number in the file, from 1
pub fn read(bytes: &[u8]) -> Result<Vec<Grid>, String> {
    let mut grids = Vec::new();
    let (mut at, mut number) = (0, 0);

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

        number += 1;
        message_fields(message, &mut grids).map_err(|error| format!("GRIB message {number}: {error}"))?;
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
            1 => reference = date_at(section, 12)?,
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
                let points = bounds::decoded_size(&[grid.ni, grid.nj, size_of::<f32>()])
                    .map_err(|error| format!("a grid of {} × {} points: {error}", grid.ni, grid.nj))?
                    / size_of::<f32>();

                if packing.points > points {
                    return Err("a grid of fewer points than its values".into());
                }

                let values = unpack(&packing, &section[5..], bitmap, points)?;

                grids.push(field(discipline, reference, &grid, &product, values)?);
            }
            _ => {}
        }
        at += length;
    }

    Ok(())
}

/// The date a section writes from `at`: its year on two octets, then month, day, hour, minute and second (milliseconds
/// since 1970)
fn date_at(s: &[u8], at: usize) -> Result<f64, String> {
    let year = i64::from(u16_at(s, at)?);
    let [month, day, hour, minute, second] = *s.get(at + 2..at + 7).ok_or("section cut in a date")? else {
        unreachable!("five octets")
    };

    Ok(dates::millis(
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

    // Octets 39 to 46 of template 3.0 (WMO Manual on Codes, FM 92 GRIB): the unit of the angles, a basic angle (degrees)
    // over its subdivisions; a millionth of a degree when the angle is 0 or missing
    let unit = match (u32_at(s, 38)?, u32_at(s, 42)?) {
        (0 | u32::MAX, _) => 1e-6,
        (_, 0 | u32::MAX) => return Err("a grid whose basic angle has no subdivisions".into()),
        (angle, subdivisions) => f64::from(angle) / f64::from(subdivisions),
    };
    let degrees = |at: usize| signed32(s, at).map(|v| f64::from(v) * unit);
    let step = |at: usize| u32_at(s, at).map(|v| if v == u32::MAX { 0.0 } else { f64::from(v) * unit });

    Ok(LatLon {
        ni: u32_at(s, 30)? as usize,
        nj: u32_at(s, 34)? as usize,
        first: (degrees(50)?, degrees(46)?),
        last: (degrees(59)?, degrees(55)?),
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
        // All ones: the surface has no value (the ground, the sea level), 0
        if s[23] == u8::MAX || s[24..28] == [u8::MAX; 4] {
            return (surface, 0.0);
        }

        let scale = i32::from(signed8(s[23]));
        let value = f64::from(signed32(s, 24).unwrap_or(0));

        (surface, value / 10f64.powi(scale))
    });

    // An ensemble's member (templates 4.1 and 4.11): octet 35 its kind (code table 4.6; 2: negatively perturbed), octet
    // 36 its number
    let member = matches!(template, 1 | 11)
        .then(|| Some((s.get(34)?, i32::from(*s.get(35)?))))
        .flatten()
        .map(|(&kind, number)| if kind == 2 { -number } else { number });

    // Over an interval, its end follows the octets of the template at a point in time (4.0, 4.1, 4.2, 4.5 and 4.6)
    let interval_end_at = match template {
        8 => Some(34),
        9 => Some(47),
        10 => Some(35),
        11 => Some(37),
        12 => Some(36),
        _ => None,
    };

    Ok(Product {
        category: s[9],
        number: s[10],
        level,
        member,
        forecast: f64::from(signed32(s, 18)?) * unit_ms,
        interval_end: interval_end_at.map(|at| date_at(s, at)).transpose()?,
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
            p.missing_management = s[22];
            p.groups = u32_at(s, 31)? as usize;
            p.width_reference = s[35];
            p.width_bits = s[36];
            p.length_reference = u32_at(s, 37)?;
            p.length_increment = s[41];
            p.last_length = u32_at(s, 42)?;
            p.length_bits = s[46];
            if template == 3 {
                p.order = s[47];
                p.difference_octets = s[48];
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

    // A constant field (0 bits, simply or CCSDS packed; no group): its value at every point the bitmap has, nothing
    // decoded (a message of a few octets asked for gigabytes of integers)
    let is_constant = match p.template {
        2 | 3 => p.groups == 0,
        _ => p.bits == 0,
    };

    if is_constant {
        let constant = value(Some(0));

        return (0..points)
            .map(|i| match bitmap {
                None => Ok(constant),
                Some(bits) => Ok(if bitmap_has(bits, i)? { constant } else { f32::NAN }),
            })
            .collect();
    }

    let mut packed = match p.template {
        0 => simple(p, data, value)?,
        42 => compressed(p, data, value)?,
        _ => groups(p, data, value)?,
    };

    let Some(bits) = bitmap else {
        if packed.len() < points {
            return Err("fewer values than points".into());
        }
        packed.truncate(points);

        return Ok(packed);
    };

    let mut packed = packed.into_iter();

    (0..points)
        .map(|i| {
            Ok(if bitmap_has(bits, i)? {
                packed.next().ok_or("fewer values than the bitmap's")?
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

/// 5.0: `points` integers of `bits` bits, each made its `value`
fn simple(p: &Packing, data: &[u8], value: impl Fn(Option<i64>) -> f32) -> Result<Vec<f32>, String> {
    // All there before anything is allocated
    if p.points
        .checked_mul(usize::from(p.bits))
        .is_none_or(|n| n > data.len() * 8)
    {
        return Err("packed values past the end of the data".into());
    }

    let mut reader = Bits::new(data);

    (0..p.points)
        .map(|_| reader.read(p.bits).map(|x| value(Some(i64::from(x)))))
        .collect()
}

/// 5.42: `points` integers of `bits` bits, CCSDS-compressed, each made its `value`
fn compressed(p: &Packing, data: &[u8], value: impl Fn(Option<i64>) -> f32) -> Result<Vec<f32>, String> {
    let (flags, block, interval) = p.ccsds.ok_or("section 5 has no CCSDS parameters")?;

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
        .map(|x| value(Some(i64::from(x))))
        .collect())
}

/// 5.2 and 5.3: the groups' references, widths and lengths, then their integers (for 5.3 the spatial differences
/// undone), each made its `value` as it is read: groups of no bit take none of the file, whatever their points. None
/// where one is missing (5.2's missing value management)
fn groups(p: &Packing, data: &[u8], value: impl Fn(Option<i64>) -> f32) -> Result<Vec<f32>, String> {
    if p.template == 3 && p.missing_management != 0 {
        return Err("missing values in spatial differences (not read)".into());
    }
    if p.groups > p.points.max(1) || p.difference_octets > 4 || p.order > 2 {
        return Err("malformed groups".into());
    }

    // A reference, a width and a length each
    bounds::decoded_size(&[p.groups, size_of::<(u32, u32, usize)>()])
        .map_err(|error| format!("{} groups: {error}", p.groups))?;

    let mut reader = Bits::new(data);
    // 5.3: the first values and the smallest difference, `difference_octets` octets each, before the groups
    let mut firsts = [0i64; 2];
    let mut smallest = 0;

    if p.template == 3 {
        for first in firsts.iter_mut().take(usize::from(p.order)) {
            // Unsigned, as ecCodes and NCEP's g2c read them: the smallest difference alone has a sign bit
            *first = i64::from(reader.read(p.difference_octets * 8)?);
        }
        smallest = reader.signed(p.difference_octets * 8)?;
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
    let mut differences = (p.template == 3 && p.order > 0).then(|| Differences {
        firsts: firsts.into_iter().take(usize::from(p.order)),
        smallest,
        order: p.order,
        last: [0; 2],
    });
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
            let missing = (p.missing_management != 0 && packed == ones)
                || (p.missing_management == 2 && ones > 0 && packed == ones - 1);

            let read = i64::from(reference) + i64::from(x);
            let integer = differences.as_mut().map_or(read, |differences| differences.undo(read));

            values.push(value((!missing).then_some(integer)));
        }
    }

    Ok(values)
}

/// 5.3: spatial differences of order 1 or 2 being undone, one after the other
struct Differences {
    /// The first integers, given apart: as many as the order
    firsts: std::iter::Take<std::array::IntoIter<i64, 2>>,
    /// The smallest difference, left out of each
    smallest: i64,
    order: u8,
    /// The last integer and the one before
    last: [i64; 2],
}

impl Differences {
    /// The next integer, from its difference. The sums wrap: a malformed file's may go past 64 bits
    fn undo(&mut self, difference: i64) -> i64 {
        let [last, before] = self.last;
        let integer = self.firsts.next().unwrap_or_else(|| {
            let from = if self.order == 1 {
                last
            } else {
                last.wrapping_mul(2).wrapping_sub(before)
            };

            difference.wrapping_add(self.smallest).wrapping_add(from)
        });

        self.last = [integer, last];

        integer
    }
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
        member: product.member,
        // Over an interval, its end, as ecCodes' `validityTime`
        time: Some(product.interval_end.unwrap_or(reference + product.forecast)),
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
mod tests {
    use super::*;

    /// The value ecCodes reads at index `k` of the file's order (rows from the south), in our rows from the north
    fn at_file(g: &Grid, k: usize) -> f32 {
        let (i, j) = (k % g.width, k / g.width);

        g.values[(g.height - 1 - j) * g.width + i]
    }

    /// Where the section 3 of a file's first message starts
    fn grid_section(file: &[u8]) -> usize {
        // The sections from the 16th byte, each its length then its number
        let mut at = 16;

        while file[at + 4] != 3 {
            at += u32_at(file, at).expect("a length") as usize;
        }

        at
    }

    fn check(file: &[u8], u: ([f32; 3], [f32; 3], f32, f32), v: ([f32; 3], f32, f32)) {
        let grids = read(file).unwrap();

        assert_eq!(grids.len(), 2);

        let [a, b] = &grids[..] else { unreachable!() };

        assert_eq!((a.name.as_str(), b.name.as_str()), ("UGRD", "VGRD"));
        assert_eq!(a.standard_name.as_deref(), Some("eastward_wind"));
        assert_eq!(a.level, Some(("height above ground".into(), 10.0)));
        // 22 October 2026 at 00:00 UTC, 3 hours ahead
        assert_eq!(a.time, Some(1_792_627_200_000.0 + 3.0 * 3_600_000.0));
        assert_eq!((a.width, a.height), (81, 61));
        assert_eq!(a.bounds, [-10.0, 40.0, 10.0, 55.0]);

        let near = |x: f32, y: f32| (x - y).abs() < 2e-3;

        for k in 0..3 {
            assert!(near(at_file(a, k), u.0[k]), "u[{k}] {} {}", at_file(a, k), u.0[k]);
            assert!(
                near(at_file(a, 2000 + k), u.1[k]),
                "u[{}] {}",
                2000 + k,
                at_file(a, 2000 + k)
            );
            assert!(near(at_file(b, k), v.0[k]), "v[{k}] {}", at_file(b, k));
        }
        assert!(near(at_file(a, 81 * 61 - 1), u.2));
        assert!(near(at_file(b, 81 * 61 - 1), v.1));

        let mean = |g: &Grid| g.values.iter().map(|&x| f64::from(x)).sum::<f64>() / g.values.len() as f64;

        assert!((mean(a) - f64::from(u.3)).abs() < 1e-4, "{}", mean(a));
        assert!((mean(b) - f64::from(v.2)).abs() < 1e-4, "{}", mean(b));
    }

    #[test]
    fn a_field_over_an_interval_is_valid_at_its_end() {
        // Template 4.8: from the reference time (0 hours ahead) to 22 October 2026 at 06:00
        let mut section = vec![0; 58];

        section[8] = 8;
        section[17] = 1;
        section[34..41].copy_from_slice(&[0x07, 0xea, 10, 22, 6, 0, 0]);

        assert_eq!(product_of(&section).unwrap().interval_end, Some(1_792_648_800_000.0));

        section[8] = 0;
        assert_eq!(product_of(&section).unwrap().interval_end, None);
    }

    #[test]
    fn the_first_values_of_spatial_differences_are_unsigned() {
        let packing = Packing {
            template: 3,
            points: 4,
            groups: 1,
            last_length: 4,
            length_increment: 1,
            order: 1,
            difference_octets: 1,
            ..Packing::default()
        };
        // The first value, 200, then the smallest difference, 1: each value one more than the one before
        let values = unpack(&packing, &[200, 1], None, 4).unwrap();

        assert_eq!(values, [200.0, 201.0, 202.0, 203.0]);
    }

    #[test]
    fn a_grid_is_turned_north_first_west_first_from_each_way_of_scanning_it() {
        // Three points along the parallels, two along the meridians, numbered in the file's order
        let scanned = |scanning: u8, first: (f64, f64), last: (f64, f64)| {
            let grid = LatLon {
                ni: 3,
                nj: 2,
                first,
                last,
                steps: (1.0, 1.0),
                scanning,
            };

            field(0, 0.0, &grid, &Product::default(), vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0])
        };
        let (north_west, north_east) = ((5.0, 41.0), (7.0, 41.0));
        let (south_west, south_east) = ((5.0, 40.0), (7.0, 40.0));

        // Flag table 3.4: 0x80 the points of a row from the east, 0x40 the rows from the south, 0x20 the points of a
        // column one after the other
        for (scanning, first, last, expected) in [
            (0x00, north_west, south_east, [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]),
            (0x80, north_east, south_west, [3.0, 2.0, 1.0, 6.0, 5.0, 4.0]),
            (0x40, south_west, north_east, [4.0, 5.0, 6.0, 1.0, 2.0, 3.0]),
            (0x20, north_west, south_east, [1.0, 3.0, 5.0, 2.0, 4.0, 6.0]),
            (0x60, south_west, north_east, [2.0, 4.0, 6.0, 1.0, 3.0, 5.0]),
            (0xe0, south_east, north_west, [6.0, 4.0, 2.0, 5.0, 3.0, 1.0]),
        ] {
            let grid = scanned(scanning, first, last).expect("a grid");

            assert_eq!(grid.values, expected, "{scanning:#x}");
            assert_eq!(grid.bounds, [5.0, 40.0, 7.0, 41.0], "{scanning:#x}");
        }

        // 0x10: every other row the opposite way
        let error = scanned(0x10, north_west, south_east).expect_err("not read");

        assert!(error.contains("alternate"), "{error}");
    }

    /// Section 5 of template 5.2 or 5.3 (WMO Manual on Codes, FM 92 GRIB), of 8 points in three groups of 3, 3 and 2:
    /// their references on 4 bits, their widths on 2, their lengths not written (all 3 but the last)
    fn groups_section(template: u8, missing_management: u8) -> Vec<u8> {
        let mut section = vec![0; 49];

        section[4] = 5;
        // Octets 6 to 9 the points, 10 and 11 the template, 20 the bits of a reference
        (section[8], section[10], section[19]) = (8, template, 4);
        // Octet 23 the missing values' management, 32 to 35 the groups, 37 the bits of a width
        (section[22], section[34], section[36]) = (missing_management, 3, 2);
        // Octets 38 to 41 the reference of the lengths, 42 their increment, 43 to 46 the last one, 47 their bits
        (section[40], section[41], section[45], section[46]) = (3, 1, 2, 0);

        section
    }

    #[test]
    fn the_missing_values_of_groups_are_none() {
        // The second group's reference: 15, all ones on its 4 bits, or 14, all ones less one
        let read = |missing_management: u8, second_reference: u8| {
            let data = [
                // The references 5, `second_reference` and 4, on 4 bits each, then to the next octet
                0x50 | second_reference,
                0x40,
                // The widths 2, 0 and 0, on 2 bits each: the second and third groups are constant
                0b10_00_00_00,
                // The first group's values on 2 bits: 1, 3 (all ones) and 2 (all ones less one)
                0b01_11_10_00,
            ];
            let packing = packing_of(&groups_section(2, missing_management)).expect("a packing");
            let values = unpack(&packing, &data, None, 8).expect("its values");

            values
                .into_iter()
                .map(|value| (!value.is_nan()).then_some(value))
                .collect::<Vec<_>>()
        };
        let constant = |value: f32| [Some(value); 3];
        let last = [Some(4.0); 2];

        // Code table 5.5: 0 no missing value, 1 the primary ones (all ones), 2 the secondary ones too (less one)
        assert_eq!(
            read(0, 15),
            [&[Some(6.0), Some(8.0), Some(7.0)][..], &constant(15.0), &last].concat()
        );
        assert_eq!(
            read(1, 15),
            [&[Some(6.0), None, Some(7.0)][..], &[None; 3], &last].concat()
        );
        assert_eq!(
            read(1, 14),
            [&[Some(6.0), None, Some(7.0)][..], &constant(14.0), &last].concat()
        );
        assert_eq!(read(2, 14), [&[Some(6.0), None, None][..], &[None; 3], &last].concat());
        assert_eq!(read(2, 15), [&[Some(6.0), None, None][..], &[None; 3], &last].concat());
    }

    #[test]
    fn missing_values_in_spatial_differences_are_refused() {
        let packing = packing_of(&groups_section(3, 1)).expect("a packing");
        let error = unpack(&packing, &[0; 16], None, 8).expect_err("not read");

        assert!(error.contains("missing values in spatial differences"), "{error}");
    }

    #[test]
    fn a_constant_field_without_groups_is_its_reference() {
        let packing = Packing {
            template: 2,
            points: 3,
            reference: 7.5,
            ..Packing::default()
        };

        assert_eq!(unpack(&packing, &[], None, 3).unwrap(), [7.5; 3]);
    }

    #[test]
    fn simple_packing_is_read_as_ec_codes_reads_it() {
        check(
            include_bytes!("../../data/fields/gfs_europe_simple.grib2"),
            ([-0.4829, -1.0129, -1.3029], [0.3871, -0.1329, 1.7471], 3.7871, 5.44611),
            ([-4.8452, -4.7952, -5.0552], 6.4948, 1.56165),
        );
    }

    #[test]
    fn complex_packing_is_read_as_ec_codes_reads_it() {
        check(
            include_bytes!("../../data/fields/gfs_europe_complex.grib2"),
            ([-0.4804, -1.0117, -1.3007], [0.3868, -0.1367, 1.7462], 3.7852, 5.44613),
            ([-4.842, -4.7952, -5.053], 6.4939, 1.56167),
        );
    }

    #[test]
    fn spatial_differences_of_order_2_are_undone_as_ec_codes_does() {
        check(
            include_bytes!("../../data/fields/gfs_europe_spatial.grib2"),
            ([-0.4804, -1.0117, -1.3007], [0.3868, -0.1367, 1.7462], 3.7852, 5.44613),
            ([-4.842, -4.7952, -5.0608], 6.5017, 1.56161),
        );
    }

    #[test]
    fn ccsds_packing_is_read_as_ec_codes_reads_it() {
        // Météo-France's AROME, 10 m wind at 18:00 UTC on 24 October 2026 over Brittany (81 × 61 points 0.025°
        // apart), packed by ecCodes with CCSDS as the model packs it (12 bits, preprocessed, blocks of 32, 128 a
        // reference), six points missing in its bitmap
        let grids = read(include_bytes!("../../data/fields/arome_ccsds.grib2")).unwrap();
        let [u, v] = &grids[..] else {
            panic!("{} grids", grids.len())
        };
        let near = |x: f32, y: f32| (x - y).abs() < 1e-4;
        let mean = |g: &Grid| {
            let valid: Vec<f64> = g
                .values
                .iter()
                .filter(|x| x.is_finite())
                .map(|&x| f64::from(x))
                .collect();

            (
                valid.iter().sum::<f64>() / valid.len() as f64,
                g.values.len() - valid.len(),
            )
        };

        assert_eq!((u.name.as_str(), v.name.as_str()), ("UGRD", "VGRD"));
        assert_eq!((u.width, u.height), (81, 61));
        assert_eq!(u.time, Some(1_792_864_800_000.0));
        // Rows from the north as in the file (scanning mode 0)
        assert!(near(u.values[5], 15.84044) && near(u.values[100], 14.84044) && near(u.values[81 * 61 - 1], 9.54356));
        assert!(u.values[0].is_nan() && u.values[30 * 81 + 40].is_nan());
        assert!(near(v.values[5], 9.96261) && near(v.values[100], 10.65011) && near(v.values[81 * 61 - 1], 7.05636));

        let ((mu, missing), (mv, _)) = (mean(u), mean(v));

        assert_eq!(missing, 6);
        assert!(
            (mu - 9.219_525).abs() < 1e-5 && (mv - 6.961_392).abs() < 1e-5,
            "{mu} {mv}"
        );
    }

    #[test]
    fn malformed_messages_are_errors() {
        let file = include_bytes!("../../data/fields/gfs_europe_spatial.grib2");

        // Cut short anywhere: an error or fewer fields, never a panic
        for cut in (0..file.len()).step_by(97) {
            let _ = read(&file[..cut]);
        }
        // Another edition
        let mut edition = file.to_vec();

        edition[7] = 1;
        assert!(read(&edition).is_err());
        assert!(super::super::read(b"GRIB").unwrap().is_empty());
        // A message shorter than its own first section (found by fuzzing)
        assert!(read(b"GRIB\0\0\0\x02\0\0\0\0\0\0\0\x05").is_err());
        assert!(super::super::read(b"nope").is_err());
    }

    #[test]
    fn packings_asking_more_than_their_data_are_errors_not_allocations() {
        // 2^27 points of 16 bits in 4 octets
        let simple = Packing {
            points: 1 << 27,
            bits: 16,
            ..Packing::default()
        };

        assert!(unpack(&simple, &[0; 4], None, 1 << 27).is_err());

        // A constant field of 0 bits: its value everywhere, none where the bitmap has nothing
        let constant = Packing {
            points: 10,
            reference: 3.0,
            ..Packing::default()
        };
        let values = unpack(&constant, &[], Some(&[0b1010_0000, 0]), 10).unwrap();

        assert_eq!(values[0], 3.0);
        assert!(values[1].is_nan());
        assert_eq!(values[2], 3.0);

        // Groups whose lengths wrap round to the points: an error
        let groups = Packing {
            template: 2,
            points: 4,
            groups: 2,
            length_reference: u32::MAX,
            last_length: 5,
            ..Packing::default()
        };

        assert!(unpack(&groups, &[0; 16], None, 4).is_err());
    }

    #[test]
    fn a_grid_larger_than_a_piece_of_a_file_is_refused() {
        let mut file = include_bytes!("../../data/fields/arome_ccsds.grib2").to_vec();
        let at = grid_section(&file);

        // 16384 × 8192 points: 512 MB of values
        file[at + 30..at + 34].copy_from_slice(&16384u32.to_be_bytes());
        file[at + 34..at + 38].copy_from_slice(&8192u32.to_be_bytes());

        let error = read(&file).expect_err("too large");

        assert!(error.contains("16384 × 8192 points: more than 256 MB"), "{error}");
    }

    #[test]
    fn spatial_differences_that_go_past_64_bits_do_not_stop_the_reading() {
        let packing = Packing {
            template: 3,
            points: 100_000,
            bits: 32,
            groups: 1,
            last_length: 100_000,
            length_increment: 1,
            order: 2,
            difference_octets: 4,
            ..Packing::default()
        };
        // Two first values of 0, the largest smallest difference, then the group's reference, the largest too
        let data = [[0; 4], [0; 4], [0x7f, 0xff, 0xff, 0xff], [0xff; 4]].concat();

        assert_eq!(unpack(&packing, &data, None, 100_000).map(|v| v.len()), Ok(100_000));
    }

    #[test]
    fn a_surface_without_a_value_keeps_its_kind() {
        let mut section = vec![0; 34];

        // Hours; the ground (table 4.5: 1), its scale and its value missing, all ones
        section[17] = 1;
        section[22] = 1;
        section[23..28].fill(0xff);

        assert_eq!(product_of(&section).unwrap().level, Some((1, 0.0)));
    }

    #[test]
    fn the_member_of_an_ensemble_is_read_with_its_sign() {
        // Template 4.1 (WMO manual on codes 306): octets 8 and 9 the template, 18 the unit of time (1: hours), 23 and 29
        // no surface, 35 the kind of member, 36 its number
        let member = |template: u8, kind: u8, number: u8| {
            let mut section = [0; 61];

            (section[8], section[17], section[22], section[28]) = (template, 1, 255, 255);
            (section[34], section[35], section[36]) = (kind, number, 30);

            product_of(&section).expect("a product").member
        };

        assert_eq!(member(1, 3, 7), Some(7));
        assert_eq!(member(11, 2, 7), Some(-7));
        assert_eq!(member(1, 1, 0), Some(0));
        assert_eq!(member(0, 3, 7), None);
    }

    #[test]
    fn a_grid_s_angles_are_in_its_own_unit() {
        let mut file = include_bytes!("../../data/fields/arome_ccsds.grib2").to_vec();
        let at = grid_section(&file);
        let mut bounds_with = |angle: u32, subdivisions: u32| {
            file[at + 38..at + 42].copy_from_slice(&angle.to_be_bytes());
            file[at + 42..at + 46].copy_from_slice(&subdivisions.to_be_bytes());

            read(&file).map(|grids| grids[0].bounds)
        };
        let millionths = bounds_with(0, u32::MAX).expect("a grid in millionths of a degree");

        assert_eq!(bounds_with(1, 1_000_000), Ok(millionths));
        // Half as large a unit: the latitudes half as far
        let [_, south, _, north] = bounds_with(1, 2_000_000).expect("a grid in halves of them");

        assert_eq!([south, north], [millionths[1] / 2.0, millionths[3] / 2.0]);

        let error = bounds_with(1, 0).expect_err("no subdivisions");

        assert!(
            error.starts_with("GRIB message 1: ") && error.contains("basic angle"),
            "{error}"
        );
    }
}
