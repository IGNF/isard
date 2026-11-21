//! The CRS of a point cloud's file from what it says of itself: a COPC file's WKT (WKT1 or WKT2), a Potree's proj4
//! definition, an EPT's EPSG name. Its EPSG code (the projected CRS's first), the metres of a unit of z (its vertical
//! CRS's unit, else the projected one's), and whether its altitudes are above the geoid by default (NGF-IGN69: Lambert
//! 93 and the CC zones, or named so). The CRS itself, when built in, is `isard_geodesy::crs::Crs::from_epsg`'s; the
//! page or the application gives one that is not (its `crs`). Every platform's: the browser's engine and the native one
//! read the file alike.

/// What a file says of its CRS
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FileCrs {
    /// Its EPSG code, the projected CRS's first; none when it names none known
    pub code: Option<u32>,
    /// Metres of a unit of z, when it says
    pub vertical_scale: Option<f64>,
}

/// Where `needle` is first in `hay` from `from`, its case ignored when `fold`. On bytes, the WKT's names ASCII: the
/// engines' modules carry no string searcher nor float parser of the standard library for it
fn find(hay: &[u8], needle: &[u8], (from, fold): (usize, bool)) -> Option<usize> {
    hay.get(from..)?
        .windows(needle.len())
        .position(|w| {
            if fold {
                w.eq_ignore_ascii_case(needle)
            } else {
                w == needle
            }
        })
        .map(|i| from + i)
}

/// Where `name` followed by its bracket (`NAME[`) is first in `hay` from `from`
fn find_named(hay: &[u8], name: &[u8], from: usize) -> Option<usize> {
    let mut at = from;

    loop {
        let i = find(hay, name, (at, false))?;

        if hay.get(i + name.len()) == Some(&b'[') {
            return Some(i);
        }
        at = i + 1;
    }
}

/// The section of `wkt` opening with one of `keywords` (`PROJCS[…]`), from its keyword to its closing bracket
fn section<'a>(wkt: &'a [u8], keywords: &[&[u8]]) -> Option<&'a [u8]> {
    keywords.iter().find_map(|keyword| {
        let start = find_named(wkt, keyword, 0)?;
        let mut depth = 0usize;

        for (i, &c) in wkt[start + keyword.len()..].iter().enumerate() {
            match c {
                b'[' => depth += 1,
                b']' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Some(&wkt[start..=start + keyword.len() + i]);
                    }
                }
                _ => {}
            }
        }

        None
    })
}

/// The values after each `NAME[` of `names` in `part`, in order: the bytes up to the closing bracket of that bracket
fn bracketed<'a>(part: &'a [u8], names: &'a [&[u8]]) -> impl Iterator<Item = &'a [u8]> + 'a {
    let mut at = 0;

    std::iter::from_fn(move || {
        loop {
            let (found, name) = names
                .iter()
                .filter_map(|name| find_named(part, name, at).map(|i| (i, *name)))
                .min_by_key(|(i, _)| *i)?;
            // A name inside another's (`UNIT` in `LENGTHUNIT`): the longer one counts
            let inner = found > 0 && part[found - 1].is_ascii_alphabetic();
            let open = found + name.len() + 1;

            at = open;
            if inner {
                continue;
            }

            let close = find(part, b"]", (open, false)).unwrap_or(part.len());

            return Some(&part[open..close]);
        }
    })
}

/// The fields of a bracket's values, trimmed of their spaces and quotes
fn fields(inside: &[u8]) -> impl Iterator<Item = &[u8]> {
    inside
        .split(|&b| b == b',')
        .map(|f| {
            f.trim_ascii()
                .trim_ascii_start()
                .strip_prefix(b"\"")
                .unwrap_or(f.trim_ascii())
        })
        .map(|f| f.strip_suffix(b"\"").unwrap_or(f))
}

/// The unsigned integer of its leading digits; none without one
fn digits(bytes: &[u8]) -> Option<u32> {
    let end = bytes.iter().position(|b| !b.is_ascii_digit()).unwrap_or(bytes.len());

    (end > 0).then(|| {
        bytes[..end]
            .iter()
            .try_fold(0u32, |n, &b| n.checked_mul(10)?.checked_add(u32::from(b - b'0')))
    })?
}

/// A unit's factor, a plain decimal number (`1`, `0.3048`, `0.304800609601219`): its digits an integer divided by a
/// power of ten, rounded as a float parser rounds it while the integer is under 2^53 and the power 22 or less (a WKT's units
/// are); none for another form. The engines' modules carry no float parser for it
fn decimal(bytes: &[u8]) -> Option<f64> {
    let (whole, fraction) = match bytes.iter().position(|&b| b == b'.') {
        Some(dot) => (&bytes[..dot], &bytes[dot + 1..]),
        None => (bytes, &[][..]),
    };

    if whole.is_empty() && fraction.is_empty() {
        return None;
    }
    if !whole.iter().chain(fraction).all(u8::is_ascii_digit) || fraction.len() > 22 {
        return None;
    }

    // Exact as a float below 2^53: divided by an exact power of ten, the quotient rounded once
    let mantissa = whole
        .iter()
        .chain(fraction)
        .try_fold(0u64, |n, &b| n.checked_mul(10)?.checked_add(u64::from(b - b'0')))
        .filter(|&n| n < 1 << 53)?;

    Some(mantissa as f64 / 10f64.powi(fraction.len() as i32))
}

/// The EPSG code a WKT section ends with (its own `AUTHORITY`, or `ID` in WKT2), the last of its nested ones
fn last_code(part: &[u8]) -> Option<u32> {
    bracketed(part, &[b"AUTHORITY", b"ID"])
        .filter_map(|inside| {
            let mut fields = fields(inside);

            (fields.next()? == b"EPSG").then(|| digits(fields.next()?))?
        })
        .last()
}

/// The factor of the last `UNIT` (`LENGTHUNIT` in WKT2) of a WKT section
fn last_unit(part: &[u8]) -> Option<f64> {
    bracketed(part, &[b"UNIT", b"LENGTHUNIT"])
        .filter_map(|inside| {
            let factor = decimal(fields(inside).nth(1)?)?;

            (factor.is_finite() && factor > 0.0).then_some(factor)
        })
        .last()
}

/// The EPSG code of a proj4 definition (a Potree's `projection`): `+init=epsg:N`, a UTM zone on WGS 84, Lambert 93
fn proj4_code(proj4: &[u8]) -> Option<u32> {
    let value = |key: &[u8]| find(proj4, key, (0, true)).and_then(|i| digits(&proj4[i + key.len()..]));

    if let Some(code) = value(b"+init=epsg:") {
        return Some(code);
    }
    if find(proj4, b"+proj=utm", (0, true)).is_some()
        && let Some(zone) = value(b"+zone=")
    {
        let south = find(proj4, b"+south", (0, true)).is_some();

        return Some(if south { 32_700 } else { 32_600 } + zone);
    }

    let lambert93: [&[u8]; 7] = [
        b"+proj=lcc",
        b"+lat_1=49",
        b"+lat_2=44",
        b"+lat_0=46.5",
        b"+lon_0=3",
        b"+x_0=700000",
        b"+y_0=6600000",
    ];

    lambert93
        .iter()
        .all(|p| find(proj4, p, (0, false)).is_some())
        .then_some(2154)
}

/// What a WKT (or a proj4 definition, or an EPSG name) says of a CRS: its EPSG code (projected first), the metres of a
/// unit of z
#[must_use]
pub fn wkt_crs(wkt: &str) -> FileCrs {
    let text = wkt.as_bytes();
    let projected = section(text, &[b"PROJCS", b"PROJCRS"]);
    let geographic = section(text, &[b"GEOGCS", b"GEOGCRS"]);
    let code = last_code(projected.or(geographic).unwrap_or_default())
        .or_else(|| {
            (find(text, b"lambert-93", (0, true)).is_some() || find(text, b"lambert 93", (0, true)).is_some())
                .then_some(2154)
        })
        .or_else(|| {
            wkt.trim_start()
                .as_bytes()
                .starts_with(b"+proj=")
                .then(|| proj4_code(text))
                .flatten()
        })
        .or_else(|| {
            // `+init=epsg:N` alone, or a name: `EPSG:2154`
            proj4_code(text)
                .filter(|_| find(text, b"+init=", (0, true)).is_some())
                .or_else(|| isard_geodesy::crs::epsg_code(wkt))
        });
    let vertical = section(text, &[b"VERT_CS", b"VERTCRS"]);

    FileCrs {
        code,
        vertical_scale: vertical.or(projected).and_then(last_unit),
    }
}

/// Whether a file's altitudes are above the geoid (NGF-IGN69) unless the page says: Lambert 93 and the CC zones, or a
/// WKT naming IGN69 or NGF
#[must_use]
pub fn geoid_by_default(code: Option<u32>, wkt: Option<&str>) -> bool {
    code.is_some_and(|c| c == 2154 || (3942..=3950).contains(&c))
        || wkt.is_some_and(|w| {
            find(w.as_bytes(), b"IGN69", (0, false))
                .or_else(|| find(w.as_bytes(), b"NGF", (0, false)))
                .is_some()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The WKT of a fixture's LAS header (from `start` to its NUL)
    fn wkt(header: &[u8], start: &str) -> String {
        let text: String = header.iter().map(|&b| char::from(b)).collect();
        let from = text.find(start).expect("a WKT");
        let end = text[from..].find('\0').map_or(text.len(), |i| from + i);

        text[from..end].to_owned()
    }

    #[test]
    fn lidar_hd_is_lambert_93_in_metres_on_the_geoid() {
        let paris = wkt(include_bytes!("../data/paris_header.bin"), "PROJCS");
        let crs = wkt_crs(&paris);

        assert_eq!(
            crs,
            FileCrs {
                code: Some(2154),
                vertical_scale: Some(1.0)
            }
        );
        assert!(geoid_by_default(crs.code, Some(&paris)));
    }

    #[test]
    fn a_compound_crs_in_feet_its_code_projected() {
        let autzen = wkt(include_bytes!("../data/autzen_header.bin"), "COMPD_CS");
        let crs = wkt_crs(&autzen);

        assert_eq!(crs.code, Some(2992));
        assert!((crs.vertical_scale.expect("a vertical unit") - 0.304_800_609_601_219).abs() < 1e-15);
        assert!(!geoid_by_default(crs.code, Some(&autzen)));
    }

    #[test]
    fn a_units_factor_as_a_float_parser_reads_it() {
        for text in ["1", "0.3048", "0.304800609601219", "1200.0", "0.01", ".5"] {
            assert_eq!(decimal(text.as_bytes()), text.parse::<f64>().ok(), "{text}");
        }
        assert_eq!(decimal(b"1e3"), None);
        assert_eq!(decimal(b""), None);
    }

    #[test]
    fn proj4_definitions_and_names() {
        assert_eq!(
            wkt_crs("+proj=utm +zone=31 +datum=WGS84 +units=m +no_defs").code,
            Some(32_631)
        );
        assert_eq!(wkt_crs("+proj=utm +zone=21 +south +ellps=WGS84").code, Some(32_721));
        assert_eq!(
            wkt_crs(
                "+proj=lcc +lat_1=49 +lat_2=44 +lat_0=46.5 +lon_0=3 +x_0=700000 +y_0=6600000 +ellps=GRS80 +units=m"
            )
            .code,
            Some(2154)
        );
        assert_eq!(wkt_crs("+init=epsg:3857").code, Some(3857));
        assert_eq!(wkt_crs("EPSG:3857").code, Some(3857));
        assert_eq!(wkt_crs("+proj=tmerc +lat_0=0").code, None);
    }
}
