//! Domain · geodesy — UTM and MGRS (#263): a position written and read as defence and civil security teams give it;
//! does not know the map that shows it.
//!
//! UTM: its zone (1 to 60, the 6° strips from 180° W; Norway's 32 V and Svalbard's 31 to 37 X their exceptions), its
//! hemisphere, its easting and northing in metres (the zone's transverse Mercator on WGS 84, EPSG:326zz or 327zz).
//! MGRS: the same with its latitude band (C to X, 8° each, X 12°), its 100 km square (two letters) and its digits
//! within it (1 to 5 each: 10 km to 1 m). Between 80° S and 84° N: the polar caps (UPS) are not written. The letters'
//! origins and the exceptions' zones match the `mgrs` library (`proj4js/mgrs`).

use crate::coordinate_text;
use crate::crs::wrap_degrees;
use crate::projection::{Ellipsoid, Transverse};
use glam::DVec2;
use std::fmt;

/// The latitude bands, from 80° S, 8° each (X 12°, to 84° N)
const BANDS: &[u8; 20] = b"CDEFGHJKLMNPQRSTUVWX";
/// The column letters of the 100 km squares, by zone (repeating every three zones)
const COLUMNS: [&[u8; 8]; 3] = [b"ABCDEFGH", b"JKLMNPQR", b"STUVWXYZ"];
/// The row letters, every 100 km of northing (shifted by five in the even zones)
const ROWS: &[u8; 20] = b"ABCDEFGHJKLMNPQRSTUV";
/// The side of an MGRS square, in metres
const SQUARE: f64 = 100_000.0;
/// The rows' letters repeat every 2000 km of northing
const ROW_CYCLE: f64 = 2_000_000.0;

/// North or south of the equator: which false northing a UTM zone takes
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hemisphere {
    /// North of the equator, northings from it
    North,
    /// South of it, northings from 10 000 km south of it
    South,
}

impl Hemisphere {
    /// The hemisphere of a latitude: south below the equator
    #[must_use]
    pub fn of(lat: f64) -> Self {
        if lat < 0.0 { Self::South } else { Self::North }
    }
}

/// A position in UTM
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Utm {
    /// 1 to 60
    pub zone: u32,
    /// Which false northing its zone takes
    pub hemisphere: Hemisphere,
    /// Metres
    pub easting: f64,
    /// Metres
    pub northing: f64,
}

/// What `from_mgrs` reads: the position at the middle of the square it names, and that square's size
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MgrsPosition {
    /// Longitude and latitude, degrees
    pub lon_lat: DVec2,
    /// Metres a side of the square the text names (1 for ten digits, 100 000 for none)
    pub precision: f64,
}

/// Why a position has no UTM or MGRS, or a text is not one
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MgrsError {
    /// A latitude out of 80° S to 84° N
    OutOfRange,
    /// A text that is not an MGRS position
    NotMgrs(String),
    /// An MGRS position with an odd number of digits, more than ten, or two groups of unequal lengths
    UnpairedDigits(String),
    /// A UTM zone out of 1 to 60, or one MGRS does not have (32X, 34X, 36X: Svalbard's)
    NoSuchZone(u32),
    /// An MGRS position whose square lies outside the latitude band it names
    OutOfBand(String),
    /// An MGRS position of the polar caps (UPS, bands A, B, Y, Z), which isard does not read
    Polar(String),
}

impl fmt::Display for MgrsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfRange => write!(f, "isard: UTM covers 80° S to 84° N"),
            Self::NotMgrs(text) => write!(f, "isard: not an MGRS position: {text}"),
            Self::UnpairedDigits(text) => write!(f, "isard: MGRS digits come in pairs: {text}"),
            Self::NoSuchZone(zone) => write!(f, "isard: no UTM zone {zone} in MGRS"),
            Self::OutOfBand(text) => write!(f, "isard: an MGRS square outside its latitude band: {text}"),
            Self::Polar(text) => write!(f, "isard: the polar caps' MGRS (UPS) is not read: {text}"),
        }
    }
}

impl std::error::Error for MgrsError {}

/// The UTM zone of a position, Norway's and Svalbard's exceptions included
#[must_use]
pub fn utm_zone(lon: f64, lat: f64) -> u32 {
    // A longitude past 180° brought back, for the exceptions as for the strips
    let lon = wrap_degrees(lon);

    if (56.0..64.0).contains(&lat) && (3.0..12.0).contains(&lon) {
        return 32;
    }
    if (72.0..=84.0).contains(&lat) && (0.0..42.0).contains(&lon) {
        return match lon {
            l if l < 9.0 => 31,
            l if l < 21.0 => 33,
            l if l < 33.0 => 35,
            _ => 37,
        };
    }

    // The 6° strips from 180° W
    let strip = ((lon + 180.0).rem_euclid(360.0) / 6.0).floor() as u32 + 1;

    strip.min(60)
}

/// The western and eastern edges (degrees) of a zone at a latitude: 6° apart, but in Norway (56° to 64° N) and Svalbard
/// (from 72° N), where some zones are widened over their neighbours (`utm_zone`). None for 32, 34 and 36 at Svalbard's
/// latitudes, which do not exist there. As the NGA cuts them
/// (<https://github.com/ngageoint/mgrs-js/blob/a35ce05f839af6ec3d7996648c0b5aeff37bf252/lib/gzd/GridZones.ts>)
#[must_use]
pub fn zone_edges(zone: u32, lat: f64) -> Option<(f64, f64)> {
    let west = f64::from(zone) * 6.0 - 186.0;
    let (norway, svalbard) = ((56.0..64.0).contains(&lat), lat >= 72.0);

    match zone {
        31 if norway => Some((0.0, 3.0)),
        32 if norway => Some((3.0, 12.0)),
        31 if svalbard => Some((0.0, 9.0)),
        33 if svalbard => Some((9.0, 21.0)),
        35 if svalbard => Some((21.0, 33.0)),
        37 if svalbard => Some((33.0, 42.0)),
        32 | 34 | 36 if svalbard => None,
        _ => Some((west, west + 6.0)),
    }
}

/// The transverse Mercator of a UTM zone and hemisphere, on WGS 84 (EPSG:326zz or 327zz)
///
/// # Errors
/// `NoSuchZone` for a zone out of 1 to 60.
fn zone_projection(zone: u32, hemisphere: Hemisphere) -> Result<Transverse, MgrsError> {
    if !(1..=60).contains(&zone) {
        return Err(MgrsError::NoSuchZone(zone));
    }

    Ok(Transverse::utm(Ellipsoid::WGS84, zone, hemisphere == Hemisphere::South))
}

/// A position in UTM, in its zone's (`zone` None) or another zone's (a line drawn across a zone's edge)
///
/// # Errors
/// `OutOfRange` for a latitude out of 80° S to 84° N, `NoSuchZone` for a zone out of 1 to 60.
pub fn to_utm(lon: f64, lat: f64, zone: Option<u32>) -> Result<Utm, MgrsError> {
    if !(-80.0..=84.0).contains(&lat) {
        return Err(MgrsError::OutOfRange);
    }

    let zone = zone.unwrap_or_else(|| utm_zone(lon, lat));
    let hemisphere = Hemisphere::of(lat);
    let xy = zone_projection(zone, hemisphere)?.forward(lon, lat);

    Ok(Utm {
        zone,
        hemisphere,
        easting: xy.x,
        northing: xy.y,
    })
}

/// A UTM position's longitude and latitude (degrees)
///
/// # Errors
/// `NoSuchZone` for a zone out of 1 to 60.
pub fn from_utm(utm: &Utm) -> Result<DVec2, MgrsError> {
    Ok(zone_projection(utm.zone, utm.hemisphere)?.inverse(DVec2::new(utm.easting, utm.northing)))
}

/// The latitude band of a latitude, its letter
#[must_use]
pub fn latitude_band(lat: f64) -> char {
    let index = ((lat + 80.0) / 8.0).floor().clamp(0.0, 19.0) as usize;

    char::from(BANDS[index])
}

/// The grid zone designation of a zone and a latitude: the zone's number and the band's letter, `31U`. Written without
/// the formatting machinery: the MGRS grid names a thousand zones a view
#[must_use]
pub fn grid_zone(zone: u32, lat: f64) -> String {
    let mut text = String::with_capacity(3);

    if zone >= 10 {
        text.push(char::from(b'0' + (zone / 10 % 10) as u8));
    }
    text.push(char::from(b'0' + (zone % 10) as u8));
    text.push(latitude_band(lat));

    text
}

/// The two letters of the 100 km square of a UTM position (`?` for one out of the zone's columns)
#[must_use]
pub fn square_id(zone: u32, easting: f64, northing: f64) -> String {
    let columns = COLUMNS[(zone.max(1) as usize - 1) % 3];
    let column = (easting / SQUARE).floor() as i64 - 1;
    let column = usize::try_from(column)
        .ok()
        .and_then(|c| columns.get(c))
        .map_or('?', |&c| char::from(c));
    let shift = if zone.is_multiple_of(2) { 5 } else { 0 };
    let row = ((northing / SQUARE).floor() as i64 + shift).rem_euclid(20) as usize;

    [column, char::from(ROWS[row])].iter().collect()
}

/// A position in MGRS, `precision` digits each (5: a metre; 1: 10 km; 0: the square alone), as `31U DQ 52123 12345`
///
/// # Errors
/// `OutOfRange` for a latitude out of 80° S to 84° N.
pub fn to_mgrs(lon: f64, lat: f64, precision: u32) -> Result<String, MgrsError> {
    let utm = to_utm(lon, lat, None)?;
    let digits = precision.min(5);
    let square = square_id(utm.zone, utm.easting, utm.northing);
    let square = format!("{} {square}", grid_zone(utm.zone, lat));

    if digits == 0 {
        return Ok(square);
    }

    let unit = 10f64.powi(5 - digits as i32);
    let within = |value: f64| ((value % SQUARE) / unit).floor() as u64;
    let (easting, northing) = (within(utm.easting), within(utm.northing));
    let width = digits as usize;

    Ok(format!("{square} {easting:0width$} {northing:0width$}"))
}

/// A UTM position as one line, its eastings and northings to the metre (`31N 448252 5411954`)
#[must_use]
pub fn utm_text(utm: &Utm) -> String {
    let hemisphere = match utm.hemisphere {
        Hemisphere::North => 'N',
        Hemisphere::South => 'S',
    };

    format!(
        "{}{hemisphere} {} {}",
        utm.zone,
        coordinate_text::plain(utm.easting, 0),
        coordinate_text::plain(utm.northing, 0)
    )
}

/// The parts of an MGRS text: zone, band, column and row letters, then its two groups of digits
struct MgrsText {
    zone: u32,
    band: u8,
    column: u8,
    row: u8,
    easting: String,
    northing: String,
}

/// The polar caps' bands (UPS): their texts have no zone
const POLAR_BANDS: &[u8; 4] = b"ABYZ";

/// Reads the parts of an MGRS text (`31UDQ5212312345`, `31U DQ 52123 12345`, lower case too); None for a text that
/// is none. Spaces may stand between the zone, the band, the letters and the two groups of digits; digits written
/// together are cut in two halves
fn parse(text: &str) -> Option<MgrsText> {
    let upper: Vec<char> = text.trim().chars().map(|c| c.to_ascii_uppercase()).collect();
    let mut at = 0;
    let skip_spaces = |at: &mut usize| {
        while upper.get(*at).is_some_and(|c| c.is_whitespace()) {
            *at += 1;
        }
    };
    let take = |at: &mut usize, allowed: &[u8]| -> Option<u8> {
        let c = *upper.get(*at)?;
        let byte = u8::try_from(c).ok().filter(|b| allowed.contains(b))?;

        *at += 1;

        Some(byte)
    };
    let number = |digits: &[char]| digits.iter().try_fold(0u32, |n, c| Some(n * 10 + c.to_digit(10)?));

    // The zone: one or two digits
    let zone_digits = upper.iter().take_while(|c| c.is_ascii_digit()).count();

    if zone_digits == 0 || zone_digits > 2 {
        return None;
    }
    at += zone_digits;
    skip_spaces(&mut at);

    let band = take(&mut at, BANDS)?;

    skip_spaces(&mut at);

    let column = take(&mut at, b"ABCDEFGHJKLMNPQRSTUVWXYZ")?;
    let row = take(&mut at, ROWS)?;
    let mut groups: Vec<String> = Vec::new();

    // Two groups of digits at most, spaces around them
    for _ in 0..2 {
        skip_spaces(&mut at);

        let group: String = upper[at..].iter().take_while(|c| c.is_ascii_digit()).collect();

        at += group.len();
        if !group.is_empty() {
            groups.push(group);
        }
    }
    skip_spaces(&mut at);
    if at != upper.len() {
        return None;
    }

    let (easting, northing) = match groups.as_slice() {
        [] => (String::new(), String::new()),
        [together] => {
            let (easting, northing) = together.split_at(together.len() / 2);

            (easting.to_owned(), northing.to_owned())
        }
        [easting, northing] => (easting.clone(), northing.clone()),
        _ => return None,
    };

    Some(MgrsText {
        zone: number(&upper[..zone_digits])?,
        band,
        column,
        row,
        easting,
        northing,
    })
}

/// Whether a text is written as a polar caps' position: its band, its square's two letters, then digits (`ZAH 12345
/// 12345`)
fn is_polar(text: &str) -> bool {
    let compact: Vec<u8> = text
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .map(|b| b.to_ascii_uppercase())
        .collect();

    matches!(compact.as_slice(), [band, column, row, digits @ ..]
        if POLAR_BANDS.contains(band)
            && column.is_ascii_uppercase()
            && row.is_ascii_uppercase()
            // Without them, any word of three letters would do ("Bar")
            && !digits.is_empty()
            && digits.iter().all(u8::is_ascii_digit))
}

/// Reads an MGRS position (`31UDQ5212312345`, `31U DQ 52123 12345`, lower case too): the middle of the square it
/// names, though the text itself designates its south-west corner. The middle is the least error for a position whose
/// digits were cut
///
/// # Errors
/// `NotMgrs` for a text that is none; `UnpairedDigits` for digits that are not two halves of 0 to 5 each;
/// `NoSuchZone` for a zone MGRS does not have; `OutOfBand` for a square outside the band it names; `Polar` for the
/// polar caps' positions (UPS).
pub fn from_mgrs(text: &str) -> Result<MgrsPosition, MgrsError> {
    let not_mgrs = || MgrsError::NotMgrs(text.to_owned());

    if is_polar(text) {
        return Err(MgrsError::Polar(text.to_owned()));
    }

    let parts = parse(text).ok_or_else(not_mgrs)?;

    if parts.easting.len() != parts.northing.len() || parts.easting.len() > 5 {
        return Err(MgrsError::UnpairedDigits(text.to_owned()));
    }

    let zone = parts.zone;

    // Svalbard's zones 31 X and 37 X are widened over 32 X, 34 X and 36 X, which do not exist
    if !(1..=60).contains(&zone) || (parts.band == b'X' && matches!(zone, 32 | 34 | 36)) {
        return Err(MgrsError::NoSuchZone(zone));
    }

    let precision = 10f64.powi(5 - parts.easting.len() as i32);
    // Five digits at most: read as an integer, without a float parser
    let offset = |part: &str| f64::from(part.bytes().fold(0u32, |n, b| n * 10 + u32::from(b - b'0'))) * precision;
    let column = COLUMNS[(zone as usize - 1) % 3]
        .iter()
        .position(|&c| c == parts.column)
        .ok_or_else(not_mgrs)?;
    let row = ROWS.iter().position(|&r| r == parts.row).ok_or_else(not_mgrs)?;
    let band = BANDS.iter().position(|&b| b == parts.band).ok_or_else(not_mgrs)?;
    let shift = if zone.is_multiple_of(2) { 5 } else { 0 };
    let easting = (column + 1) as f64 * SQUARE + offset(&parts.easting) + precision / 2.0;
    let row_northing = ((row + 20 - shift) % 20) as f64 * SQUARE + offset(&parts.northing) + precision / 2.0;
    // The band's southern edge: the northing it starts at, the rows repeating every 2000 km
    let south = -80.0 + band as f64 * 8.0;
    let north = if parts.band == b'X' { 84.0 } else { south + 8.0 };
    let band_northing = to_utm(f64::from(zone) * 6.0 - 183.0, south, Some(zone))?.northing;
    // The first repetition of the row that is not wholly south of the band. A square of slack: a parallel's northing is
    // not the same across the zone
    let northing = row_northing + ROW_CYCLE * ((band_northing - row_northing - SQUARE) / ROW_CYCLE).ceil();
    let utm = Utm {
        zone,
        hemisphere: Hemisphere::of(south),
        easting,
        northing,
    };
    let lon_lat = from_utm(&utm)?;
    // The middle of a square cut by the band's edge can lie up to half a square outside the band (111 km a degree)
    let slack = precision / 2.0 / 111_000.0 + 1e-9;

    if lon_lat.y < south - slack || lon_lat.y > north + slack {
        return Err(MgrsError::OutOfBand(text.to_owned()));
    }

    Ok(MgrsPosition { lon_lat, precision })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zones_and_their_exceptions() {
        assert_eq!(utm_zone(2.29, 48.86), 31);
        assert_eq!(utm_zone(5.33, 60.39), 32);
        assert_eq!(utm_zone(15.0, 78.0), 33);
        // The same places, their longitudes a turn further
        assert_eq!(utm_zone(365.33, 60.39), 32);
        assert_eq!(utm_zone(375.0, 78.0), 33);
        assert_eq!(utm_zone(180.0, 0.0), 1);
        assert_eq!(utm_zone(-180.0, 0.0), 1);
        assert_eq!(utm_zone(179.99, 0.0), 60);
        assert_eq!([-80.0, 0.0, 48.9, 83.0].map(latitude_band), ['C', 'N', 'U', 'X']);
    }

    #[test]
    fn utm_written_to_the_metre() {
        let utm = Utm {
            zone: 31,
            hemisphere: Hemisphere::North,
            easting: 448_251.6,
            northing: 5_411_954.2,
        };

        assert_eq!(utm_text(&utm), "31N 448252 5411954");
    }

    #[test]
    fn texts_that_are_not_mgrs() {
        for text in [
            "Paris",
            "31U DQ 482 11",
            "31U DQ 1 234",
            "32X NA",
            "ZAH 12345 12345",
            "61U DQ 1 1",
            "61U DQ",
            "31I DQ",
            "031U DQ",
            "31U DQ 1 2 3",
            "",
        ] {
            assert!(from_mgrs(text).is_err(), "{text}");
        }
        assert_eq!(to_utm(0.0, 85.0, None), Err(MgrsError::OutOfRange));
        assert!(matches!(from_mgrs("ZAH 12345 12345"), Err(MgrsError::Polar(_))));
        assert!(matches!(from_mgrs("Bar"), Err(MgrsError::NotMgrs(_))));
        for name in ["Berlin", "Bordeaux", "Annecy"] {
            assert!(matches!(from_mgrs(name), Err(MgrsError::NotMgrs(_))), "{name}");
        }
    }

    #[test]
    fn a_position_lies_between_the_edges_of_its_zone() {
        for lat in [-80.0, 0.0, 55.9, 56.0, 63.9, 64.0, 71.9, 72.0, 84.0] {
            for lon in (-1800..1800).map(|tenths| f64::from(tenths) / 10.0) {
                let (west, east) = zone_edges(utm_zone(lon, lat), lat).expect("a zone there");

                assert!((west..east).contains(&lon), "{lon} {lat}: {west} to {east}");
            }
        }
        assert_eq!(zone_edges(34, 75.0), None);
    }

    #[test]
    fn svalbard_s_zones_hold_to_84_degrees_north() {
        // 32 X does not exist
        assert_eq!(utm_zone(10.0, 84.0), 33);

        let text = to_mgrs(10.0, 84.0, 5).unwrap();
        let back = from_mgrs(&text).unwrap().lon_lat;

        assert!((back - DVec2::new(10.0, 84.0)).length() < 1e-4, "{text} {back}");
    }
}
