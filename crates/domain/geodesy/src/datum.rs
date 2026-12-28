//! Domain · geodesy — the datums taken as WGS 84, the one rule of the readers of a CRS's text (`file_crs`'s WKT,
//! `proj4`): isard computes no datum shift, so a CRS on any other datum is refused rather than drawn off its place.

use crate::projection::Ellipsoid;

/// The datums on WGS 84's ellipsoid or GRS 80 that are far from WGS 84, by their names (`key`) as EPSG, ESRI
/// and proj4 write them. ESRI's WKT never gives a shift in its parameters, so only the name tells them from the others.
///
/// They are those EPSG's registry gives a shift of more than 5 m, and no null one (PROJ 9.8's `proj.db`). All its
/// others on these ellipsoids have a null shift (RGF93, ETRS89, NAD83, GDA94, GDA2020: up to 4 m of accuracy), a
/// shift of 3 m at most, or none at all (the ITRF and their national realizations).
const FAR_FROM_WGS84: [&str; 11] = [
    // Greece, 326 m
    "ggrs87",
    "ggrs1987",
    "greekgeodeticreferencesystem1987",
    // Vietnam 2000, 225 m
    "vietnam2000",
    // Israel 1993, up to 90 m
    "israel",
    "israel1993",
    // New Caledonia's ST87 Ouvéa, 63 m
    "st87ouvea",
    // Kuwait Utility, 24 to 300 m
    "kuwaitutility",
    // Cyprus, 10 m
    "cyprusgeodeticreferencesystem1993",
    // Kuwait's National Geodetic Network, 7 m
    "ngn",
    "nationalgeodeticnetwork",
];

/// A name lowered, its separators gone: `Lambert_Conformal_Conic_2SP`, `lambert conformal conic` alike
pub(crate) fn key(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Whether a datum is taken as WGS 84: on its ellipsoid or GRS 80, with a null shift to it (`shift`, its parameters;
/// None for one that is not a number) or, when the text gives none, a name that is not one of the far ones
pub(crate) fn taken_as_wgs84(
    name: &str,
    ellipsoid: Ellipsoid,
    shift: Option<impl Iterator<Item = Option<f64>>>,
) -> bool {
    if !ellipsoid.is_wgs84() {
        return false;
    }
    if let Some(mut parameters) = shift {
        return parameters.all(|parameter| parameter == Some(0.0));
    }

    // ESRI's datums start with `D_`
    let name = key(name.strip_prefix("D_").unwrap_or(name));

    // PROJ writes in ESRI's WKT the shift of a datum without a name at the end of the one it makes:
    // `D_Unknown_based_on_GRS_1980_ellipsoid_using_towgs84_-199_74_246`
    if let Some((_, shift)) = name.split_once("usingtowgs84") {
        return shift.chars().all(|digit| digit == '0');
    }

    !FAR_FROM_WGS84.contains(&name.as_str())
}
