//! Domain · geodesy — the CRS a file says it is in; does not know the file's format (its reader hands the text).
//!
//! - `read`: from its WKT (WKT1 or WKT2: a LAS file's), a proj4 definition (a Potree's) or an EPSG name (an EPT's), its
//!   EPSG code (a compound CRS's projected one's) and the metres of a unit of z (its vertical CRS's unit, else the
//!   projected one's); `geoid_by_default`: whether its altitudes are above the geoid by default (Lambert-93 and the CC
//!   zones, or altitudes named as those a geoid grid lifts).
//! - `read_prj`: from a WKT (a shapefile's or a `GeoPackage`'s `.prj`, OGC or ESRI flavour), the CRS itself: its EPSG
//!   code when it names one, else a Lambert Conformal Conic or a Transverse Mercator made from its parameters, Web
//!   Mercator by its ESRI name, longitudes and latitudes for a geographic CRS, on WGS 84's datum and in metres only;
//!   and whether its axes put the latitude first. The parameters are WKT1's (`PROJECTION`, `PARAMETER`): a WKT2
//!   projected CRS is read by its code, or not at all.
//!
//! Both find the CRS in the WKT's tree (`wkt`) with `horizontal` and read it with `crs_of`. The CRS of a code, when
//! built in, is `crs::Crs::from_epsg`'s.

use crate::crs::Crs;
use crate::datum::{key, taken_as_wgs84};
use crate::geoid;
use crate::proj4::Proj4Error;
use crate::projection::{Conic, Ellipsoid, Projection, Transverse};
use crate::wkt::{self, Node, Value};

/// What a file says of its CRS (`read`)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FileCrs {
    /// Its EPSG code: the one its WKT gives, else that of the built-in CRS its parameters make; none when it names
    /// none known
    pub code: Option<u32>,
    /// Metres of a unit of z, when it says
    pub vertical_scale: Option<f64>,
}

/// Whether `text` has `word` in it, inside a longer one too. On bytes: the engines' modules carry no string searcher
/// of the standard library for it
fn contains(text: &str, word: &str) -> bool {
    text.as_bytes()
        .windows(word.len())
        .any(|window| window == word.as_bytes())
}

/// `contains`, in upper or lower case
fn contains_ignoring_case(text: &str, word: &str) -> bool {
    text.as_bytes()
        .windows(word.len())
        .any(|window| window.eq_ignore_ascii_case(word.as_bytes()))
}

/// The factor of the last `UNIT` (`LENGTHUNIT` in WKT2) of a WKT node, its own or a descendant's
fn last_unit(node: &Node) -> Option<f64> {
    node.all(&["UNIT", "LENGTHUNIT"])
        .into_iter()
        .filter_map(|unit| unit.values.get(1).and_then(Value::number))
        .rfind(|&factor| factor > 0.0)
}

/// The keywords of a projected, a geographic and a vertical CRS: WKT1's (GDAL's, ESRI's), then WKT2's
const PROJECTED: [&str; 2] = ["PROJCS", "PROJCRS"];
const GEOGRAPHIC: [&str; 3] = ["GEOGCS", "GEOGCRS", "GEODCRS"];
const VERTICAL: [&str; 3] = ["VERT_CS", "VERTCS", "VERTCRS"];

/// Whether a WKT2 bound CRS's shift to its target is known to be null: its parameters are given, and are translations
/// and rotations of 0 and a scale of 1, as WKT2 writes it (OGC 18-010r7, 20.2.3), or of 0. A shift read from a grid's
/// file (`PARAMETERFILE`, 20.2.4) is not, the file not being at hand, but for `@null`, PROJ's grid of null shifts
fn shift_is_null(bound: &Node) -> bool {
    let Some(shift) = bound.child("ABRIDGEDTRANSFORMATION") else {
        return false;
    };
    let is_null = |parameter: &Node| {
        let value = parameter.values.get(1).and_then(Value::number);
        let is_scale = parameter.name().is_some_and(|name| key(name).starts_with("scale"));

        value == Some(0.0) || is_scale && value == Some(1.0)
    };
    let is_null_grid = |file: &Node| file.values.get(1).and_then(Value::text) == Some("@null");
    let mut are_null = shift
        .children("PARAMETER")
        .map(is_null)
        .chain(shift.children("PARAMETERFILE").map(is_null_grid))
        .peekable();

    are_null.peek().is_some() && are_null.all(|null| null)
}

/// The projected or geographic CRS of a WKT's node: itself, or the one inside a compound or a bound CRS (a CRS given
/// with its shift to another one).
///
/// Inside a bound CRS, one without an EPSG code counts only if the shift is null. It cannot be left to the datum's
/// check (`datum::taken_as_wgs84`), which knows the datums far from WGS 84 by their names: PROJ names this one after
/// its ellipsoid (`Unknown based on GRS 1980 ellipsoid using towgs84=…`), a name on no list
fn horizontal(node: &Node) -> Option<&Node> {
    if node.keyword == "BOUNDCRS" {
        let source = node.child("SOURCECRS").and_then(horizontal)?;

        return (source.epsg_code().is_some() || shift_is_null(node)).then_some(source);
    }
    if PROJECTED.contains(&node.keyword.as_str()) || is_geographic(node) {
        return Some(node);
    }

    matches!(node.keyword.as_str(), "COMPD_CS" | "COMPOUNDCRS" | "SOURCECRS")
        .then(|| {
            node.values.iter().find_map(|value| match value {
                Value::Node(node) => horizontal(node),
                _ => None,
            })
        })
        .flatten()
}

/// The first vertical CRS of a WKT: inside its compound CRS, or beside its projected one as ESRI writes it
fn vertical(roots: &[Node]) -> Option<&Node> {
    roots.iter().find_map(|root| root.find(&VERTICAL))
}

/// What a WKT (or a proj4 definition, or an EPSG name) says of a CRS: its EPSG code (the projected CRS's of a compound
/// one), the metres of a unit of z
#[must_use]
pub fn read(text: &str) -> FileCrs {
    let roots = wkt::parse_all(text);
    let Some(crs) = roots.iter().find_map(horizontal) else {
        return FileCrs {
            code: code_of_text(text),
            vertical_scale: None,
        };
    };
    let projected = PROJECTED.contains(&crs.keyword.as_str()).then_some(crs);

    FileCrs {
        code: crs_of(crs).and_then(|crs| match crs {
            WktCrs::Epsg(code) => Some(code),
            WktCrs::Projection(parameters) => Crs::Projected(parameters.projection()).built_in_code(),
        }),
        vertical_scale: vertical(&roots).or(projected).and_then(last_unit),
    }
}

/// The EPSG code of a CRS given otherwise than by a WKT: Lambert-93's name, a proj4 definition, an EPSG name
fn code_of_text(text: &str) -> Option<u32> {
    if names_lambert_93(text) {
        return Some(2154);
    }

    match crate::proj4::parse(text) {
        // A proj4 definition (a Potree's): the code of the built-in CRS it is, or the one `+init=epsg:N` names
        Ok(crs) => crs.built_in_code(),
        Err(Proj4Error::UnknownCode(code)) => Some(code),
        Err(_) => crate::crs::epsg_code(text),
    }
}

/// Whether a file's altitudes are above the geoid unless the page says: in Lambert-93 (NGF-IGN69, NGF-IGN78 in
/// Corsica) and the CC zones, or in a WKT whose altitudes are those a geoid grid lifts, by their EPSG code or their
/// name (`data/geoid/grids.json`: Réunion 1989, Guadeloupe 1988…), or that names IGN69 or NGF. Never those of a
/// vertical CRS above the ellipsoid, in Lambert-93 too; another geoid's there (EGM2008) are lifted by France's, within a metre
#[must_use]
pub fn geoid_by_default(code: Option<u32>, wkt: Option<&str>) -> bool {
    if let Some(text) = wkt {
        if contains(text, "IGN69") || contains(text, "NGF") {
            return true;
        }
        if let Some(vertical) = vertical(&wkt::parse_all(text)) {
            if is_above_the_ellipsoid(vertical) {
                return false;
            }
            if is_lifted_by_a_geoid_grid(vertical) {
                return true;
            }
        }
    }

    // The conic grids built in are France's, but the polar ones
    code.and_then(Conic::from_epsg).is_some_and(|conic| !conic.is_polar())
}

/// Whether a vertical CRS's altitudes are above the ellipsoid: ESRI gives it a geodetic datum, WKT1 a vertical datum of
/// type 2002 (OGC 01-009, 7.3.12: `CS_VD_Ellipsoidal`), others only their name
fn is_above_the_ellipsoid(vertical: &Node) -> bool {
    let datum_type = |datum: &Node| datum.values.get(1).and_then(Value::number);

    vertical.child("DATUM").is_some()
        || vertical.child("VERT_DATUM").and_then(datum_type) == Some(2002.0)
        || vertical
            .name()
            .is_some_and(|name| contains_ignoring_case(name, "ellips"))
}

/// Whether a vertical CRS's altitudes are those a geoid grid lifts
fn is_lifted_by_a_geoid_grid(vertical: &Node) -> bool {
    if let Some(code) = vertical.epsg_code() {
        return geoid::grids().iter().any(|grid| grid.vertical_code == code);
    }

    // `Reunion 1989 height`, ESRI's `IGN_1989`, `IGN 1989`
    let name = vertical.name().map(key).unwrap_or_default();

    geoid::grids()
        .iter()
        .any(|grid| name.starts_with(&key(grid.datum)) || name.starts_with(&key(grid.vertical_name)))
}

/// The CRS a WKT describes (`Prj::crs`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WktCrs {
    /// A CRS named by its EPSG code (built in or not: `crs::Crs::from_epsg` says)
    Epsg(u32),
    /// A projection of the WKT's parameters, in metres on a datum taken as WGS 84
    Projection(ProjectionParameters),
}

/// The projection methods a `.prj` is made into
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// Lambert Conformal Conic, one or two standard parallels (EPSG 9801, 9802)
    Conic,
    /// Transverse Mercator (EPSG 9807)
    Transverse,
}

/// A projection as a `.prj` gives it: its method and parameters (angles in degrees, lengths in metres), so that the SDK
/// makes it with the geodesy module's `Converter.lcc` or `tm` (`projection` here)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjectionParameters {
    /// Conic or transverse Mercator
    pub method: Method,
    /// The ellipsoid's semi-major axis
    pub a: f64,
    /// Its flattening
    pub f: f64,
    /// The latitude of origin (a transverse Mercator's is 0, its origin brought to the equator)
    pub lat0: f64,
    /// The longitude of origin, the central meridian
    pub lon0: f64,
    /// A conic's first standard parallel
    pub lat1: f64,
    /// Its second
    pub lat2: f64,
    /// The scale on a transverse Mercator's central meridian
    pub k0: f64,
    /// The false easting
    pub x0: f64,
    /// The false northing
    pub y0: f64,
}

impl ProjectionParameters {
    /// The projection itself
    #[must_use]
    pub fn projection(&self) -> Projection {
        let ellipsoid = Ellipsoid::new(self.a, self.f);

        match self.method {
            Method::Conic => Projection::Conic(Conic::new(
                ellipsoid,
                (self.lat0, self.lon0),
                (self.lat1, self.lat2),
                (self.x0, self.y0),
            )),
            Method::Transverse => {
                Projection::Transverse(Transverse::new(ellipsoid, self.lon0, self.k0, (self.x0, self.y0)))
            }
        }
    }
}

/// Whether a node is a geographic CRS
fn is_geographic(node: &Node) -> bool {
    // WKT2's GEODCRS is also a body-centered CRS (EPSG:4978), by its axes: `CS[Cartesian,3]`
    GEOGRAPHIC.contains(&node.keyword.as_str())
        && node
            .child("CS")
            .and_then(Node::name)
            .is_none_or(|axes| axes.eq_ignore_ascii_case("ellipsoidal"))
}

/// Whether a geographic CRS writes its latitude first (`AXIS["Geodetic latitude", NORTH]` first)
fn latitude_first(crs: &Node) -> bool {
    is_geographic(crs)
        && crs.child("AXIS").is_some_and(|axis| {
            let mut words = axis.values.iter().take(2).filter_map(Value::text);

            words.any(|word| contains_ignoring_case(word, "lat") || contains_ignoring_case(word, "north"))
        })
}

/// Whether a name says Lambert-93 as the IGN and ESRI write it (`RGF93_Lambert_93`, `Lambert-93`, `Lambert93`)
fn names_lambert_93(name: &str) -> bool {
    // ASCII lowering: the Unicode case tables are kilobytes the geodesy module need not carry
    let lower = name.to_ascii_lowercase();

    // As /lambert.?93/i: "lambert", one character or none, "93"
    lower.match_indices("lambert").any(|(at, word)| {
        let after = &lower[at + word.len()..];
        let skipped = after.chars().next().map_or("", |c| &after[c.len_utf8()..]);

        after.starts_with("93") || skipped.starts_with("93")
    })
}

/// A datum's ellipsoid, when its WKT gives one
fn ellipsoid_of(datum: &Node) -> Option<Ellipsoid> {
    let spheroid = datum.find(&["SPHEROID", "ELLIPSOID"])?;
    let a = spheroid.values.get(1)?.number()?;
    let inverse = spheroid.values.get(2)?.number()?;

    // A sphere's inverse flattening is written 0
    Some(Ellipsoid::new(a, if inverse > 0.0 { 1.0 / inverse } else { 0.0 }))
}

/// Whether a geographic CRS's datum is taken as WGS 84 (`datum::taken_as_wgs84`). Without its ellipsoid, only a datum
/// named WGS 84, RGF93 or ETRS89
fn on_wgs84(geographic: &Node) -> bool {
    // WKT2 writes WGS 84 as an ensemble of datums
    let Some(datum) = geographic.find(&["DATUM", "ENSEMBLE"]) else {
        return false;
    };
    let name = datum.name().unwrap_or_default();
    // GDAL and PROJ write in WKT1 the grid file of a shift to WGS 84 (proj4's `+nadgrids`) as this extension: refused,
    // as `proj4` does, but for `@null`, PROJ's grid of null shifts
    let shifted_by_a_grid = datum.children("EXTENSION").any(|extension| {
        extension.name() == Some("PROJ4_GRIDS") && extension.values.get(1).and_then(Value::text) != Some("@null")
    });

    if shifted_by_a_grid {
        return false;
    }

    if let Some(ellipsoid) = ellipsoid_of(datum) {
        let shift = datum
            .child("TOWGS84")
            .map(|shift| shift.values.iter().map(Value::number));

        return taken_as_wgs84(name, ellipsoid, shift);
    }

    let name = key(name);

    ["wgs84", "wgs1984", "rgf93", "rgf1993", "etrs89", "etrs1989"]
        .iter()
        .any(|known| name.trim_start_matches('d').starts_with(known))
}

/// Whether a geographic CRS counts its angles in degrees from Greenwich: not the NTF's grads from Paris
fn in_degrees_from_greenwich(geographic: &Node) -> bool {
    let greenwich = geographic
        .child("PRIMEM")
        .and_then(|meridian| meridian.values.get(1))
        .is_none_or(|longitude| longitude.number() == Some(0.0));
    // The CRS's own unit (WKT1), or its axes' (WKT2)
    let units = geographic
        .children("UNIT")
        .chain(geographic.children("ANGLEUNIT"))
        .chain(geographic.children("AXIS").flat_map(|axis| axis.children("ANGLEUNIT")));
    // A degree in radians as files round it (0.0174532925), a grad's being 0.0157
    let mut factors = units.filter_map(|unit| unit.values.get(1)?.number());

    greenwich && factors.all(|factor| (factor - 1f64.to_radians()).abs() < 1e-6)
}

/// What a `.prj` (any WKT CRS) says (`read_prj`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Prj {
    /// Its CRS, longitude first whatever its axes say; None for one isard cannot place (an application names it then):
    /// a datum other than WGS 84's (ED50, OSGB36, Tokyo, the NTF, GGRS87), a prime meridian other than Greenwich's,
    /// angles in grads, a unit other than the metre (US feet), a conic with a scale factor, a projection of another
    /// method, a WKT2 projected CRS without its code
    pub crs: Option<WktCrs>,
    /// Whether its geographic CRS's axes put the latitude first: a WFS's output in EPSG:4326 does, and so do the IGN's
    /// shapefiles in EPSG:4326; a `GeoPackage` stores x then y whatever they say
    pub latitude_first: bool,
}

/// What a `.prj` (any WKT CRS) says: its CRS and the order of its axes, the text read once
#[must_use]
pub fn read_prj(text: &str) -> Prj {
    let root = wkt::parse(text);
    let crs = root.as_ref().and_then(horizontal);

    Prj {
        crs: crs.and_then(crs_of),
        latitude_first: crs.is_some_and(latitude_first),
    }
}

/// The CRS of a projected or geographic CRS's node (`horizontal`)
fn crs_of(root: &Node) -> Option<WktCrs> {
    if let Some(code) = root.epsg_code() {
        return Some(WktCrs::Epsg(code));
    }

    // A name as an EPSG one, or the IGN's and ESRI's names of Lambert-93
    if let Some(name) = root.name() {
        if let Some(code) = crate::crs::epsg_code(name) {
            return Some(WktCrs::Epsg(code));
        }
        if names_lambert_93(name) {
            return Some(WktCrs::Epsg(2154));
        }
    }
    if is_geographic(root) {
        return (on_wgs84(root) && in_degrees_from_greenwich(root)).then_some(WktCrs::Epsg(4326));
    }

    projection_of(root)
}

/// The projection of a WKT1 `PROJCS` from its `PROJECTION` and `PARAMETER`s, in metres on WGS 84's datum
fn projection_of(root: &Node) -> Option<WktCrs> {
    let parameters: Vec<(String, f64)> = root
        .children("PARAMETER")
        .filter_map(|p| Some((key(p.name()?), p.values.get(1)?.number()?)))
        .collect();
    let parameter = |names: &[&str]| {
        names.iter().find_map(|name| {
            parameters
                .iter()
                .rev()
                .find(|(key, _)| key == name)
                .map(|(_, value)| *value)
        })
    };
    let geographic = root.child("GEOGCS")?;
    // Metres a unit of the coordinates: the projected CRS's own UNIT, the metre without one
    let unit = root
        .child("UNIT")
        .and_then(|u| u.values.get(1))
        .map_or(Some(1.0), Value::number);

    // A datum other than WGS 84's, angles from another meridian or in grads (the NTF's), a unit other than the metre
    // (a State Plane's US feet): left to the application
    if !on_wgs84(geographic) || !in_degrees_from_greenwich(geographic) || unit != Some(1.0) {
        return None;
    }

    let method = root
        .child("PROJECTION")
        .and_then(Node::name)
        .map(key)
        .unwrap_or_default();
    let ellipsoid = geographic
        .child("DATUM")
        .and_then(ellipsoid_of)
        .unwrap_or(Ellipsoid::GRS80);

    projection_of_method(&method, ellipsoid, parameter)
}

/// The projection of a WKT1 `method` (its `key`) on `ellipsoid`, its parameters read by `parameter` (the first given of
/// some names); None for a method or parameters isard has no projection for
fn projection_of_method(
    method: &str,
    ellipsoid: Ellipsoid,
    parameter: impl Fn(&[&str]) -> Option<f64>,
) -> Option<WktCrs> {
    let x0 = parameter(&["falseeasting"]).unwrap_or(0.0);
    let y0 = parameter(&["falsenorthing"]).unwrap_or(0.0);
    let lon0 = parameter(&["centralmeridian", "longitudeofcenter", "longitudeoforigin"]).unwrap_or(0.0);
    let lat0 = parameter(&["latitudeoforigin", "latitudeofcenter"]).unwrap_or(0.0);
    let Ellipsoid { a, f, .. } = ellipsoid;
    let parameters = |method, lat1, lat2, k0| ProjectionParameters {
        method,
        a,
        f,
        lat0,
        lon0,
        lat1,
        lat2,
        k0,
        x0,
        y0,
    };

    // By their whole names: "2SP Belgium" and "2SP Michigan" are other formulas (EPSG methods 9803 and 1051)
    if matches!(
        method,
        "lambertconformalconic" | "lambertconformalconic1sp" | "lambertconformalconic2sp"
    ) && (parameter(&["scalefactor"]).unwrap_or(1.0) - 1.0).abs() < f64::EPSILON
    {
        let lat1 = parameter(&["standardparallel1"]).unwrap_or(lat0);
        let lat2 = parameter(&["standardparallel2"]).unwrap_or(lat1);

        return Conic::is_defined(lat1, lat2).then(|| WktCrs::Projection(parameters(Method::Conic, lat1, lat2, 1.0)));
    }
    if method == "transversemercator" {
        let k0 = parameter(&["scalefactor"]).unwrap_or(1.0);

        return Some(WktCrs::Projection(ProjectionParameters {
            lat0: 0.0,
            y0: Transverse::northing_from_equator(ellipsoid, lat0, k0, y0),
            ..parameters(Method::Transverse, 0.0, 0.0, k0)
        }));
    }
    // Web Mercator from the origin alone, as `proj4` reads it: around another meridian, its coordinates are others
    let from_the_origin = [lon0, lat0, x0, y0, parameter(&["standardparallel1"]).unwrap_or(0.0)]
        .iter()
        .all(|value| *value == 0.0);

    if from_the_origin && (method.starts_with("mercatorauxiliarysphere") || method.starts_with("popularvisualisation"))
    {
        return Some(WktCrs::Epsg(3857));
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ESRI's WKT of a projected CRS on WGS 84
    fn esri(method: &str, parameters: &str) -> String {
        format!(
            r#"PROJCS["x",GEOGCS["GCS_WGS_1984",DATUM["D_WGS_1984",SPHEROID["WGS_1984",6378137.0,298.257223563]],PRIMEM["Greenwich",0.0],UNIT["Degree",0.0174532925199433]],PROJECTION["{method}"],{parameters}UNIT["Meter",1.0]]"#
        )
    }

    #[test]
    fn web_mercator_moved_is_not_read_as_web_mercator() {
        let crs = |name: &str, value: &str| {
            let parameter = format!(r#"PARAMETER["{name}",{value}],"#);

            read_prj(&esri("Mercator_Auxiliary_Sphere", &parameter)).crs
        };

        assert_eq!(crs("Central_Meridian", "0.0"), Some(WktCrs::Epsg(3857)));
        assert_eq!(crs("Central_Meridian", "150.0"), None);
        assert_eq!(crs("False_Easting", "1000.0"), None);
    }

    #[test]
    fn a_conic_of_another_formula_is_not_read_as_lambert_s() {
        let parallels = r#"PARAMETER["Standard_Parallel_1",49.8],PARAMETER["Standard_Parallel_2",51.2],"#;
        let is_read = |method: &str| read_prj(&esri(method, parallels)).crs.is_some();

        assert!(is_read("Lambert_Conformal_Conic_2SP"));
        assert!(!is_read("Lambert_Conformal_Conic_2SP_Belgium"));
    }

    #[test]
    fn proj4_definitions_and_names() {
        assert_eq!(
            read("+proj=utm +zone=31 +datum=WGS84 +units=m +no_defs").code,
            Some(32_631)
        );
        assert_eq!(read("+proj=utm +zone=21 +south +ellps=WGS84").code, Some(32_721));
        assert_eq!(
            read("+proj=lcc +lat_1=49 +lat_2=44 +lat_0=46.5 +lon_0=3 +x_0=700000 +y_0=6600000 +ellps=GRS80 +units=m")
                .code,
            Some(2154)
        );
        assert_eq!(read("+init=epsg:3857").code, Some(3857));
        assert_eq!(read("EPSG:3857").code, Some(3857));
        assert_eq!(read("+proj=tmerc +lat_0=0").code, None);
    }

    #[test]
    fn a_projected_crs_without_its_code_is_never_its_base_crs() {
        let projected = |name: &str| {
            format!(
                r#"PROJCS["{name}",GEOGCS["RGF93",DATUM["D",SPHEROID["GRS 1980",6378137,298.257222101]],AUTHORITY["EPSG","4171"]],PROJECTION["Lambert_Conformal_Conic_2SP"],UNIT["metre",1]]"#
            )
        };

        assert_eq!(read(&projected("RGF93 / Lambert-93")).code, Some(2154));
        assert_eq!(read(&projected("A city's grid")).code, None);
        assert_eq!(read(r#"GEOGCS["RGF93",AUTHORITY["EPSG","4171"]]"#).code, Some(4171));
    }

    #[test]
    fn a_null_shift_does_not_make_another_ellipsoid_wgs_84() {
        let geographic = |ellipsoid: &str| {
            format!(
                r#"GEOGCS["G",DATUM["D",SPHEROID["S",{ellipsoid}],TOWGS84[0,0,0,0,0,0,0]],UNIT["degree",0.0174532925199433]]"#
            )
        };
        let placed = |ellipsoid: &str| read_prj(&geographic(ellipsoid)).crs.is_some();

        assert!(placed("6378137,298.257222101"));
        assert!(placed("6378137,298.257"));
        assert!(!placed("6378388,297"));
    }

    #[test]
    fn overseas_altitudes_are_above_their_geoid_by_default() {
        // As `projinfo` writes them: WKT1 with its codes, without, ESRI's beside the projected CRS
        for vertical in [
            r#"VERT_CS["Reunion 1989 height",VERT_DATUM["Reunion 1989",2005],UNIT["metre",1],AUTHORITY["EPSG","5758"]]"#,
            r#"VERT_CS["Guadeloupe 1988 height",VERT_DATUM["Guadeloupe 1988",2005],UNIT["metre",1]]"#,
            r#"VERTCS["IGN_1987",VDATUM["IGN_1987"],UNIT["Meter",1.0]]"#,
            r#"VERTCS["NGG_1977",VDATUM["Nivellement_General_Guyanais_1977"],UNIT["Meter",1.0]]"#,
            r#"VERTCRS["Mayotte 1950 height",VDATUM["Mayotte 1950"]]"#,
        ] {
            let compound = format!(r#"COMPD_CS["C",PROJCS["P",UNIT["metre",1]],{vertical}]"#);
            let beside = format!(r#"PROJCS["P",UNIT["metre",1]],{vertical}"#);

            assert!(geoid_by_default(None, Some(&compound)), "{compound}");
            assert!(geoid_by_default(None, Some(&beside)), "{beside}");
        }

        let egm2008 = r#"VERT_CS["EGM2008 height",VERT_DATUM["EGM2008 geoid",2005],AUTHORITY["EPSG","3855"]]"#;

        assert!(!geoid_by_default(None, Some(egm2008)));
        assert!(
            geoid_by_default(Some(2154), Some(egm2008)),
            "France's geoid, close to it"
        );
        for vertical in [
            r#"VERTCS["WGS_1984",DATUM["D_WGS_1984",SPHEROID["WGS_1984",6378137.0,298.257223563]],UNIT["Meter",1.0]]"#,
            r#"VERT_CS["RGF93",VERT_DATUM["RGF93",2002],UNIT["metre",1]]"#,
            r#"VERTCRS["Ellipsoidal height",VDATUM["unknown"]]"#,
        ] {
            assert!(!geoid_by_default(None, Some(vertical)), "{vertical}");
            assert!(!geoid_by_default(Some(2154), Some(vertical)), "Lambert-93, {vertical}");
        }
    }

    #[test]
    fn french_grids_are_above_the_geoid_unless_the_file_names_other_heights() {
        // Lambert-93 and a CC zone of each realization; a polar grid, UTM and longitudes are not France's
        for code in [2154, 9793, 9794, 3942, 3950, 9822, 9830, 9842, 9850] {
            assert!(geoid_by_default(Some(code), None), "{code}");
        }
        for code in [3413, 32631, 4326] {
            assert!(!geoid_by_default(Some(code), None), "{code}");
        }

        let unnamed = r#"VERT_CS["unknown",VERT_DATUM["unknown",2005],UNIT["metre",1]]"#;

        assert!(geoid_by_default(Some(2154), Some(unnamed)));
    }

    #[test]
    fn esris_wkt_names_its_crs_by_its_parameters_and_its_altitudes_unit_beside() {
        let esri = |name: &str, spheroid: &str, meridian: &str| {
            format!(
                r#"PROJCS["{name}",GEOGCS["G",DATUM["{spheroid}]],PRIMEM["Greenwich",0.0],UNIT["Degree",0.0174532925199433]],PROJECTION["Transverse_Mercator"],PARAMETER["False_Easting",500000.0],PARAMETER["False_Northing",0.0],PARAMETER["Central_Meridian",{meridian}],PARAMETER["Scale_Factor",0.9996],PARAMETER["Latitude_Of_Origin",0.0],UNIT["Meter",1.0]],VERTCS["NAVD_1988",VDATUM["North_American_Vertical_Datum_1988"],UNIT["Foot_US",0.3048006096012192]]"#
            )
        };
        let utm = read(&esri(
            "WGS_1984_UTM_Zone_31N",
            r#"D_WGS_1984",SPHEROID["WGS_1984",6378137.0,298.257223563"#,
            "3.0",
        ));

        assert_eq!(utm.code, Some(32_631));
        assert_eq!(utm.vertical_scale, Some(0.304_800_609_601_219_2));
        // A central meridian of no zone: a projection isard places, without a code
        assert_eq!(
            read(&esri(
                "Own",
                r#"D_WGS_1984",SPHEROID["WGS_1984",6378137.0,298.257223563"#,
                "4.5"
            ))
            .code,
            None
        );
    }

    #[test]
    fn a_transverse_mercator_whose_origin_is_not_on_the_equator_is_placed() {
        // Ireland's grid (EPSG:2157) without its code, at Dublin: `cs2cs` of PROJ
        let read = read_prj(
            r#"PROJCS["Own",GEOGCS["G",DATUM["D_IRENET95",SPHEROID["GRS_1980",6378137.0,298.257222101]],PRIMEM["Greenwich",0.0],UNIT["Degree",0.0174532925199433]],PROJECTION["Transverse_Mercator"],PARAMETER["False_Easting",600000.0],PARAMETER["False_Northing",750000.0],PARAMETER["Central_Meridian",-8.0],PARAMETER["Scale_Factor",0.99982],PARAMETER["Latitude_Of_Origin",53.5],UNIT["Meter",1.0]]"#,
        );
        let Some(WktCrs::Projection(parameters)) = read.crs else {
            panic!("a projection: {:?}", read.crs);
        };
        let at = parameters.projection().forward(-6.26, 53.35);

        assert!(
            (at.x - 715_845.936_041).abs() < 2e-6 && (at.y - 734_720.330_969).abs() < 2e-6,
            "{at}"
        );
    }

    #[test]
    fn a_conic_of_opposite_parallels_is_not_placed() {
        let conic = |lat2: &str| {
            read_prj(&format!(
                r#"PROJCS["P",GEOGCS["G",DATUM["D_RGF_1993",SPHEROID["GRS_1980",6378137.0,298.257222101]]],PROJECTION["Lambert_Conformal_Conic"],PARAMETER["Standard_Parallel_1",30.0],PARAMETER["Standard_Parallel_2",{lat2}],UNIT["Meter",1.0]]"#
            ))
            .crs
        };

        assert!(conic("40.0").is_some());
        assert_eq!(conic("-30.0"), None);
    }

    #[test]
    fn lambert_93_by_its_names() {
        // As ESRI and the IGN name it, its code not given: its base CRS's code is not taken either
        let esri = r#"PROJCS["RGF93_Lambert_93",GEOGCS["RGF93",AUTHORITY["EPSG","4171"]],UNIT["metre",1]]"#;

        assert_eq!(read(esri).code, Some(2154));

        for name in ["RGF93_Lambert_93", "RGF93 / Lambert-93", "Lambert93", "LAMBERT 93"] {
            assert!(names_lambert_93(name), "{name}");
        }
        assert!(names_lambert_93("Lambert\u{a0}93"));
        assert!(!names_lambert_93("Lambert zone II"));
    }
}
