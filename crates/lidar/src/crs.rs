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

/// The section of `wkt` opening with one of `keywords` (`PROJCS[…]`), from its keyword to its closing bracket
fn section<'a>(wkt: &'a str, keywords: &[&str]) -> Option<&'a str> {
    keywords.iter().find_map(|keyword| {
        let start = wkt.find(&format!("{keyword}["))?;
        let mut depth = 0usize;

        for (i, c) in wkt[start + keyword.len()..].char_indices() {
            match c {
                '[' => depth += 1,
                ']' => {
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

/// The values after each `NAME[` of `names` in `part`, in order: the text up to the closing bracket of that bracket
fn bracketed<'a>(part: &'a str, names: &'a [&str]) -> impl Iterator<Item = &'a str> + 'a {
    let mut at = 0;

    std::iter::from_fn(move || {
        loop {
            let (found, name) = names
                .iter()
                .filter_map(|name| part[at..].find(&format!("{name}[")).map(|i| (at + i, *name)))
                .min_by_key(|(i, _)| *i)?;
            // A name inside another's (`UNIT` in `LENGTHUNIT`): the longer one counts
            let inner = found > 0 && part.as_bytes()[found - 1].is_ascii_alphabetic();
            let open = found + name.len() + 1;

            at = open;
            if inner {
                continue;
            }

            let close = part[open..].find(']').map_or(part.len(), |i| open + i);

            return Some(&part[open..close]);
        }
    })
}

/// The EPSG code a WKT section ends with (its own `AUTHORITY`, or `ID` in WKT2), the last of its nested ones
fn last_code(part: &str) -> Option<u32> {
    bracketed(part, &["AUTHORITY", "ID"])
        .filter_map(|inside| {
            let mut fields = inside.split(',').map(|f| f.trim().trim_matches('"'));

            (fields.next()? == "EPSG").then(|| fields.next()?.parse().ok())?
        })
        .last()
}

/// The factor of the last `UNIT` (`LENGTHUNIT` in WKT2) of a WKT section
fn last_unit(part: &str) -> Option<f64> {
    bracketed(part, &["UNIT", "LENGTHUNIT"])
        .filter_map(|inside| {
            let (_, factor) = inside.split_once(',')?;
            let factor: f64 = factor.split(',').next()?.trim().parse().ok()?;

            (factor.is_finite() && factor > 0.0).then_some(factor)
        })
        .last()
}

/// The EPSG code of a proj4 definition (a Potree's `projection`): `+init=epsg:N`, a UTM zone on WGS 84, Lambert 93
fn proj4_code(proj4: &str) -> Option<u32> {
    let lower = proj4.to_ascii_lowercase();
    let value = |key: &str| {
        lower.find(key).map(|i| {
            lower[i + key.len()..]
                .chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
        })
    };

    if let Some(code) = value("+init=epsg:").and_then(|d| d.parse().ok()) {
        return Some(code);
    }
    if lower.contains("+proj=utm")
        && let Some(zone) = value("+zone=").and_then(|d| d.parse::<u32>().ok())
    {
        return Some(if lower.contains("+south") { 32_700 } else { 32_600 } + zone);
    }

    let lambert93 = [
        "+proj=lcc",
        "+lat_1=49",
        "+lat_2=44",
        "+lat_0=46.5",
        "+lon_0=3",
        "+x_0=700000",
        "+y_0=6600000",
    ];

    lambert93.iter().all(|p| proj4.contains(p)).then_some(2154)
}

/// What a WKT (or a proj4 definition, or an EPSG name) says of a CRS: its EPSG code (projected first), the metres of a
/// unit of z
#[must_use]
pub fn wkt_crs(wkt: &str) -> FileCrs {
    let projected = section(wkt, &["PROJCS", "PROJCRS"]);
    let geographic = section(wkt, &["GEOGCS", "GEOGCRS"]);
    let lower = wkt.to_ascii_lowercase();
    let code = last_code(projected.or(geographic).unwrap_or(""))
        .or_else(|| (lower.contains("lambert-93") || lower.contains("lambert 93")).then_some(2154))
        .or_else(|| {
            wkt.trim_start()
                .starts_with("+proj=")
                .then(|| proj4_code(wkt))
                .flatten()
        })
        .or_else(|| {
            // `+init=epsg:N` alone, or a name: `EPSG:2154`
            proj4_code(wkt)
                .filter(|_| lower.contains("+init="))
                .or_else(|| isard_geodesy::crs::epsg_code(wkt))
        });
    let vertical = section(wkt, &["VERT_CS", "VERTCRS"]);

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
        || wkt.is_some_and(|w| w.contains("IGN69") || w.contains("NGF"))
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
