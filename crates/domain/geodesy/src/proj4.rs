//! Domain · geodesy — a proj4 definition read into a CRS (`parse`) or its parameters (`parameters`), as an application
//! registers one (`'+proj=lcc +lat_1=49 …'`, the form of proj4js's `defs`) or a Potree's metadata gives it, without
//! PROJ.
//!
//! Read: a Lambert conformal conic of one or two standard parallels (`lcc`), a transverse Mercator (`tmerc`) or a UTM
//! zone (`utm`), a polar stereographic (`stere` at a pole), longitudes and latitudes (`longlat`), Web Mercator (`merc`
//! on its sphere), and `+init=epsg:N` for a CRS built in. Only on WGS 84's datum, as the rest of isard: the ellipsoid
//! GRS 80 or WGS 84 (`+ellps`, `+datum=WGS84` or `NAD83`, or one within a metre by `+a` with `+rf` or `+b`), without a
//! shift (`datum`, the WKT reader's rule too); in
//! metres, on Greenwich. Any other key, method or datum is refused by name (`Proj4Error`), never approximated.
//! Checked against PROJ on `tests/fixtures/proj4.json`.

use crate::crs::{Crs, CrsParameters, PolarScale};
use crate::datum::taken_as_wgs84;
use crate::projection::{Conic, Ellipsoid, Transverse};
// The WKT reader's numbers: one parser of decimals, lighter than the standard library's in WebAssembly
use crate::wkt::decimal;
use std::fmt;

/// Why a proj4 definition is not read
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Proj4Error {
    /// The text is not a proj4 definition (no `+proj=` nor `+init=`)
    NotProj4,
    /// A method isard does not compute (`somerc`, `laea`, an oblique `stere`…)
    Method(String),
    /// A datum other than WGS 84's: another ellipsoid, a shift, grids
    Datum,
    /// A unit other than the metre
    Unit(String),
    /// A key isard does not read (`+pm=paris`, `+k_0` on a conic), or a value it cannot take
    Parameter(String),
    /// `+init=epsg:N` of a CRS not built in
    UnknownCode(u32),
}

impl fmt::Display for Proj4Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotProj4 => write!(f, "not a proj4 definition"),
            Self::Method(method) => write!(f, "the method {method} is not computed"),
            Self::Datum => write!(
                f,
                "only WGS 84's datum is read (the ellipsoid GRS 80 or WGS 84, without a shift)"
            ),
            Self::Unit(unit) => write!(f, "only metres are read, not {unit}"),
            Self::Parameter(key) => write!(f, "+{key} is not read"),
            Self::UnknownCode(code) => write!(f, "EPSG:{code} is not built in"),
        }
    }
}

impl std::error::Error for Proj4Error {}

/// The keys a definition may carry: those of the methods read, and those that change nothing (`no_defs`, `type`…)
const KEYS: [&str; 22] = [
    "proj", "init", "zone", "south", "lat_0", "lon_0", "lat_1", "lat_2", "lat_ts", "k", "k_0", "x_0", "y_0", "ellps",
    "datum", "a", "b", "rf", "towgs84", "units", "no_defs", "type",
];

/// Whether a number of a definition is a given value (a pole's latitude, a scale of 1), as written
fn is(value: f64, expected: f64) -> bool {
    (value - expected).abs() < 1e-12
}

/// A definition's `+key=value` (or `+flag`) pairs
struct Definition<'a> {
    pairs: Vec<(&'a str, &'a str)>,
}

impl<'a> Definition<'a> {
    fn of(text: &'a str) -> Result<Self, Proj4Error> {
        let pairs: Vec<(&str, &str)> = text
            .split_whitespace()
            .map(|part| {
                let part = part.strip_prefix('+').unwrap_or(part);

                part.split_once('=').unwrap_or((part, ""))
            })
            .collect();

        if !pairs.iter().any(|(key, _)| *key == "proj" || *key == "init") {
            return Err(Proj4Error::NotProj4);
        }
        // `wktext` comes with Web Mercator only, `nadgrids` is read as `@null` alone: both checked in `parse`
        if let Some((key, _)) = pairs
            .iter()
            .find(|(key, _)| !KEYS.contains(key) && *key != "wktext" && *key != "nadgrids")
        {
            return Err(Proj4Error::Parameter((*key).to_owned()));
        }

        Ok(Self { pairs })
    }

    fn text(&self, key: &str) -> Option<&'a str> {
        self.pairs.iter().find(|(k, _)| *k == key).map(|(_, value)| *value)
    }

    fn has(&self, key: &str) -> bool {
        self.text(key).is_some()
    }

    /// A number, or `default` when the key is not there
    fn number(&self, key: &str, default: f64) -> Result<f64, Proj4Error> {
        self.text(key).map_or(Ok(default), |value| {
            decimal(value.as_bytes())
                .filter(|number| number.is_finite())
                .ok_or_else(|| Proj4Error::Parameter(key.to_owned()))
        })
    }

    /// The ellipsoid, if the datum is taken as WGS 84. Of PROJ's named datums, only these two are: GGRS87, on
    /// GRS 80 as well, is hundreds of metres away
    fn ellipsoid(&self) -> Result<Ellipsoid, Proj4Error> {
        let datum = self.text("datum");
        let named = match (datum, self.text("ellps")) {
            (Some("WGS84"), _) | (None, Some("WGS84")) => Some(Ellipsoid::WGS84),
            (Some("NAD83"), _) | (None, Some("GRS80")) => Some(Ellipsoid::GRS80),
            (Some(_), _) | (None, Some(_)) => None,
            (None, None) => self.axes()?,
        };
        let shift = self
            .text("towgs84")
            .map(|shift| shift.split(',').map(|n| decimal(n.as_bytes())));

        named
            .filter(|ellipsoid| taken_as_wgs84(datum.unwrap_or_default(), *ellipsoid, shift))
            .ok_or(Proj4Error::Datum)
    }

    /// The ellipsoid of `+a` with `+rf` or `+b`; none without `+a`
    fn axes(&self) -> Result<Option<Ellipsoid>, Proj4Error> {
        if !self.has("a") {
            return Ok(None);
        }

        let a = self.number("a", 0.0)?;
        let f = if self.has("rf") {
            1.0 / self.number("rf", 0.0)?
        } else if self.has("b") {
            (a - self.number("b", a)?) / a
        } else {
            return Err(Proj4Error::Parameter("a".to_owned()));
        };

        Ok(Some(Ellipsoid::new(a, f)))
    }

    /// The scale: `+k_0`, else `+k`, else 1
    fn scale(&self) -> Result<f64, Proj4Error> {
        self.number("k_0", self.number("k", 1.0)?)
    }

    fn false_origin(&self) -> Result<(f64, f64), Proj4Error> {
        Ok((self.number("x_0", 0.0)?, self.number("y_0", 0.0)?))
    }
}

/// The CRS of a proj4 definition (`+proj=lcc +lat_0=46.5 +lon_0=3 +lat_1=49 +lat_2=44 +x_0=700000 +y_0=6600000
/// +ellps=GRS80`), angles in degrees
///
/// # Errors
///
/// `Proj4Error` names why a definition is not read: not proj4, a method, a datum, a unit or a key isard does not take.
pub fn parse(text: &str) -> Result<Crs, Proj4Error> {
    let parameters = parameters(text)?;

    parameters.crs().ok_or(match parameters {
        CrsParameters::Epsg(code) => Proj4Error::UnknownCode(code),
        _ => Proj4Error::NotProj4,
    })
}

/// The parameters of a proj4 definition's CRS (`parse`'s), what the SDK's texts module hands the geodesy module;
/// `+init=epsg:N` read as its code, built in or not (`CrsParameters::crs` says)
///
/// # Errors
///
/// As `parse`, but for a code not built in.
pub fn parameters(text: &str) -> Result<CrsParameters, Proj4Error> {
    let definition = Definition::of(text)?;

    if let Some(init) = definition.text("init") {
        let code = init
            .strip_prefix("epsg:")
            .or_else(|| init.strip_prefix("EPSG:"))
            .and_then(|code| code.parse().ok())
            .ok_or_else(|| Proj4Error::Parameter("init".to_owned()))?;

        // Whether the code is built in is the geodesy module's to say (`CrsParameters::crs`): the texts module, which
        // reads this, then carries none of the projections
        return Ok(CrsParameters::Epsg(code));
    }
    if let Some(units) = definition.text("units").filter(|units| *units != "m") {
        return Err(Proj4Error::Unit(units.to_owned()));
    }

    let method = definition.text("proj").unwrap_or_default();

    // `@null` is PROJ's grid of null shifts; any other is a shift isard does not compute
    if definition.text("nadgrids").is_some_and(|grids| grids != "@null") {
        return Err(Proj4Error::Datum);
    }
    if method == "merc" {
        return web_mercator(&definition);
    }
    if definition.has("wktext") {
        return Err(Proj4Error::Datum);
    }

    let ellipsoid = definition.ellipsoid()?;

    match method {
        "longlat" | "latlong" | "lonlat" => Ok(CrsParameters::Geographic),
        "lcc" => conic(&definition, ellipsoid),
        "tmerc" => transverse(&definition, ellipsoid),
        "utm" => utm(&definition, ellipsoid),
        "stere" => polar(&definition, ellipsoid),
        _ => Err(Proj4Error::Method(method.to_owned())),
    }
}

/// Lambert's conformal conic: of two standard parallels, or one (`+lat_2` left out); no scale. What is left out is
/// PROJ's: 0, but the origin's latitude of a conic of one parallel, that parallel
fn conic(definition: &Definition, ellipsoid: Ellipsoid) -> Result<CrsParameters, Proj4Error> {
    if !is(definition.scale()?, 1.0) {
        return Err(Proj4Error::Parameter("k_0".to_owned()));
    }

    let lat1 = definition.number("lat_1", 0.0)?;
    let lat2 = definition.number("lat_2", lat1)?;
    let lat0 = definition.number("lat_0", if definition.has("lat_2") { 0.0 } else { lat1 })?;

    if !Conic::is_defined(lat1, lat2) {
        return Err(Proj4Error::Parameter("lat_1".to_owned()));
    }

    Ok(CrsParameters::Conic {
        ellipsoid,
        origin: (lat0, definition.number("lon_0", 0.0)?),
        parallels: (lat1, lat2),
        false_origin: definition.false_origin()?,
    })
}

/// The transverse Mercator, its origin brought to the equator
fn transverse(definition: &Definition, ellipsoid: Ellipsoid) -> Result<CrsParameters, Proj4Error> {
    let k0 = definition.scale()?;
    let (x0, y0) = definition.false_origin()?;
    let lat0 = definition.number("lat_0", 0.0)?;

    Ok(CrsParameters::Transverse {
        ellipsoid,
        lon0: definition.number("lon_0", 0.0)?,
        k0,
        false_origin: (x0, Transverse::northing_from_equator(ellipsoid, lat0, k0, y0)),
    })
}

/// A UTM zone: the transverse Mercator of its central meridian
fn utm(definition: &Definition, ellipsoid: Ellipsoid) -> Result<CrsParameters, Proj4Error> {
    let zone: u32 = definition
        .text("zone")
        .and_then(|zone| zone.parse().ok())
        .filter(|zone| (1..=60).contains(zone))
        .ok_or_else(|| Proj4Error::Parameter("zone".to_owned()))?;

    let (lon0, k0, false_origin) = Transverse::utm_parameters(zone, definition.has("south"));

    Ok(CrsParameters::Transverse {
        ellipsoid,
        lon0,
        k0,
        false_origin,
    })
}

/// The polar stereographic: of a standard parallel `+lat_ts`, else of a scale at the pole; an oblique one is refused
fn polar(definition: &Definition, ellipsoid: Ellipsoid) -> Result<CrsParameters, Proj4Error> {
    let lat0 = definition.number("lat_0", 0.0)?;

    if !is(lat0.abs(), 90.0) {
        return Err(Proj4Error::Method("stere (oblique)".to_owned()));
    }

    let scale = match definition.text("lat_ts") {
        Some(_) => {
            let lat_ts = definition.number("lat_ts", lat0)?;

            // At the pole, the scale there is `+k`'s (a UPS as PROJ 4 wrote it: `+lat_ts=90 +k=0.994`), 1 without one
            if is(lat_ts.abs(), 90.0) {
                PolarScale::AtPole(definition.scale()?)
            } else {
                PolarScale::TrueAt(lat_ts)
            }
        }
        None => PolarScale::AtPole(definition.scale()?),
    };

    Ok(CrsParameters::Polar {
        ellipsoid,
        north: lat0 > 0.0,
        scale,
        lon0: definition.number("lon_0", 0.0)?,
        false_origin: definition.false_origin()?,
    })
}

/// Web Mercator: the Mercator of WGS 84's semi-major axis on a sphere, from the origin, as PROJ writes EPSG:3857
fn web_mercator(definition: &Definition) -> Result<CrsParameters, Proj4Error> {
    let sphere = definition.number("a", 0.0)? == crate::crs::WEB_MERCATOR_RADIUS
        && definition.number("b", 0.0)? == crate::crs::WEB_MERCATOR_RADIUS;
    let centred = ["lat_ts", "lon_0", "x_0", "y_0"]
        .iter()
        .all(|key| definition.number(key, 0.0).is_ok_and(|n| n == 0.0));

    if !sphere || !centred || !is(definition.scale()?, 1.0) {
        return Err(Proj4Error::Method("merc (but Web Mercator)".to_owned()));
    }

    Ok(CrsParameters::WebMercator)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_transverse_mercator_whose_origin_is_not_on_the_equator_is_read_as_proj_reads_it() {
        // Ireland (EPSG:2157) at Dublin, Portugal (EPSG:3763) at Lisbon: `cs2cs` of PROJ
        for (definition, (lon, lat), (x, y)) in [
            (
                "+proj=tmerc +lat_0=53.5 +lon_0=-8 +k=0.99982 +x_0=600000 +y_0=750000 +ellps=GRS80 +units=m",
                (-6.26, 53.35),
                (715_845.936_041, 734_720.330_969),
            ),
            (
                "+proj=tmerc +lat_0=39.6682583333333 +lon_0=-8.13310833333333 +k=1 +x_0=0 +y_0=0 +ellps=GRS80",
                (-9.14, 38.72),
                (-87_567.122_906, -104_793.555_376),
            ),
        ] {
            let Some(Crs::Projected(projection)) = parameters(definition).unwrap().crs() else {
                panic!("{definition}: a projection");
            };
            let at = projection.forward(lon, lat);

            assert!((at.x - x).abs() < 2e-6 && (at.y - y).abs() < 2e-6, "{definition}: {at}");
        }
    }

    #[test]
    fn lambert_93_as_its_code_gives() {
        let read = parse("+proj=lcc +lat_0=46.5 +lon_0=3 +lat_1=49 +lat_2=44 +x_0=700000 +y_0=6600000 +ellps=GRS80");

        assert_eq!(read, Ok(Crs::from_epsg(2154).unwrap()));
    }

    #[test]
    fn what_is_not_read_says_why() {
        for (text, error) in [
            ("EPSG:2154", Proj4Error::NotProj4),
            ("+proj=somerc +ellps=GRS80", Proj4Error::Method("somerc".to_owned())),
            ("+proj=tmerc +ellps=airy", Proj4Error::Datum),
            (
                "+proj=utm +zone=31 +ellps=intl +towgs84=-87,-98,-121",
                Proj4Error::Datum,
            ),
            ("+proj=tmerc +lon_0=24 +datum=GGRS87", Proj4Error::Datum),
            ("+proj=utm +zone=18 +datum=NAD27", Proj4Error::Datum),
            (
                "+proj=tmerc +ellps=GRS80 +units=us-ft",
                Proj4Error::Unit("us-ft".to_owned()),
            ),
            (
                "+proj=lcc +lat_1=45 +ellps=GRS80 +pm=paris",
                Proj4Error::Parameter("pm".to_owned()),
            ),
            (
                "+proj=utm +zone=61 +datum=WGS84",
                Proj4Error::Parameter("zone".to_owned()),
            ),
            ("+init=epsg:27572", Proj4Error::UnknownCode(27572)),
            ("+proj=longlat +ellps=GRS80 +nadgrids=foo.gsb", Proj4Error::Datum),
            (
                "+proj=merc +a=6378137 +b=6378137 +nadgrids=foo.gsb +wktext",
                Proj4Error::Datum,
            ),
        ] {
            assert_eq!(parse(text), Err(error), "{text}");
        }
    }

    #[test]
    fn a_grid_of_null_shifts_is_no_shift() {
        assert_eq!(
            parse("+proj=longlat +ellps=GRS80 +nadgrids=@null"),
            parse("+proj=longlat +ellps=GRS80")
        );
    }

    #[test]
    fn an_ellipsoid_by_its_axes_is_read_when_it_is_wgs_84s_within_a_metre() {
        for axes in [
            "+a=6378137 +b=6356752.314245",
            "+a=6378137 +rf=298.2572221",
            "+a=6378137 +rf=298.257",
            "+a=6378136.5 +rf=298.2564151",
        ] {
            let read = parameters(&format!("+proj=tmerc +lon_0=3 {axes} +towgs84=0,0,0")).unwrap();

            assert!(matches!(read, CrsParameters::Transverse { .. }), "{axes}");
        }
        // International 1924 and a sphere: their latitudes are not WGS 84's, whatever the shift
        for axes in ["+a=6378388 +rf=297", "+a=6378137 +b=6378137"] {
            assert_eq!(
                parameters(&format!("+proj=longlat {axes} +towgs84=0,0,0")),
                Err(Proj4Error::Datum),
                "{axes}"
            );
        }
    }
}
