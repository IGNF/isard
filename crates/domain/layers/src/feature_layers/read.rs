//! A feature layer's data placed on the map: read into columns by `isard-data::features::formats`, in the data's CRS,
//! then converted here to Mercator (0 to 1, y towards the south), the reference frame every layer draws in. The
//! conversion is the domain's (`isard-geodesy`): the readers only say which CRS their positions are in.

use glam::DVec2;
use isard_data::features::formats::geojson;
use isard_data::features::{Features, Kind};
use isard_geodesy::crs::{Crs, mercator};
use std::fmt;

/// Why a layer's data cannot be placed
#[derive(Debug)]
pub enum Error {
    /// GeoJSON that cannot be read
    GeoJson(geojson::Error),
    /// A CRS the geodesy does not have built in (its name)
    UnknownCrs(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::GeoJson(error) => write!(f, "GeoJSON not read: {error}"),
            Self::UnknownCrs(name) => write!(f, "a CRS not known: {name}"),
        }
    }
}

impl std::error::Error for Error {}

/// GeoJSON's bytes as a layer of a kind draws them: in columns, in Mercator (from the CRS its `crs` member names)
///
/// # Errors
/// When the bytes are not GeoJSON, or name a CRS the geodesy does not have
pub fn geojson(bytes: &[u8], kind: Kind) -> Result<Features, Error> {
    let mut features = geojson::read(bytes, kind).map_err(Error::GeoJson)?;
    let crs = features.crs.as_deref().map(crs_of).transpose()?;

    to_mercator(&mut features.geometry.positions, crs.as_ref());

    Ok(features)
}

/// The CRS of a name (`EPSG:2154`, `urn:ogc:def:crs:EPSG::2154`, `OGC:CRS84`)
///
/// # Errors
/// When the geodesy does not have it built in
pub fn crs_of(name: &str) -> Result<Crs, Error> {
    Crs::from_name(name).ok_or_else(|| Error::UnknownCrs(name.to_owned()))
}

/// Positions (x, y interleaved) in a CRS, or in longitudes and latitudes for none, to Mercator in place: the CRS's
/// inverse and Mercator in the same pass
pub fn to_mercator(positions: &mut [f64], crs: Option<&Crs>) {
    let crs = crs.filter(|crs| !crs.is_geographic());

    for p in positions.as_chunks_mut::<2>().0 {
        let lon_lat = match crs {
            Some(crs) => crs.inverse(DVec2::from_array(*p)),
            None => DVec2::from_array(*p),
        };
        let m = mercator(lon_lat.x, lon_lat.y);

        *p = m.to_array();
    }
}
