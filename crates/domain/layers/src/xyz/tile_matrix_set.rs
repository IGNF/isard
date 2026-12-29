//! A tile matrix set (OGC 17-083r4, WMTS's `TileMatrixSet`): the levels of tiles a raster is served in, in its CRS,
//! each with its cell size, its top-left corner, its tile and matrix sizes and the tiles the source has. Read from a
//! WMTS's capabilities (`TileMatrix::from_wmts`, the capabilities themselves read by `isard-services`) or from OGC's
//! JSON encoding (`TileMatrixSet::from_ogc_json`, as OGC API - Tiles links it from a tileset). How a tile of another
//! grid is planned into the map's Web Mercator tiles is the reprojection's (`super::reprojection`, a matrix made of a
//! `TileMatrix` by `Matrix::from`).

use isard_geodesy::body::Body;
use isard_geodesy::crs::{epsg_code, is_geographic_epsg, is_north_first_epsg};
use serde::{Deserialize, Serialize};

/// The size of a pixel by which WMTS turns scale denominators into resolutions, metres (OGC 07-057r7, 6.1)
const WMTS_PIXEL: f64 = 0.000_28;

/// A tile's side where a matrix does not say it, pixels
const TILE_SIZE: f64 = 256.0;

/// Metres in a degree, as WMTS counts the scale of a grid in degrees (OGC 07-057r7, 6.1: on the sphere of Web Mercator)
const METRES_PER_DEGREE: f64 = Body::EARTH.metres_per_degree();

/// The tiles a source has in a matrix, inclusive: minimum column, minimum row, maximum column, maximum row
pub type TileLimits = [f64; 4];

/// One level of a tile matrix set
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(isard_api, api(record, entry = "projections", module = "services"))]
pub struct TileMatrix {
    /// What replaces {z} in a tile's URL (a WMTS's `TILEMATRIX`)
    pub id: String,
    /// The size of a pixel, CRS units
    pub resolution: f64,
    /// The height of a pixel, CRS units, where it is not square (a `GeoPackage`'s tiles; default `resolution`)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolution_y: Option<f64>,
    /// The top-left corner of tile (0, 0), CRS units (x east, y north)
    #[cfg_attr(isard_api, api(ts = "[x: number, y: number]"))]
    pub origin: [f64; 2],
    /// The size of a tile, pixels
    pub tile_width: f64,
    /// The size of a tile, pixels
    pub tile_height: f64,
    /// Tiles across, where it is bounded
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matrix_width: Option<f64>,
    /// Tiles down, where it is bounded
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matrix_height: Option<f64>,
    /// The tiles the source has (a WMTS's `TileMatrixLimits`, a tileset's `tileMatrixSetLimits`): none is asked for
    /// outside
    #[cfg_attr(
        isard_api,
        api(ts = "[minCol: number, minRow: number, maxCol: number, maxRow: number]")
    )]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limits: Option<TileLimits>,
}

/// A raster's tile matrix set: its CRS and its levels, for `addRaster({ url, grid })`, reprojected by the map where it
/// is not Web Mercator
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(isard_api, api(record, entry = "projections", module = "services"))]
pub struct TileMatrixSet {
    /// Its CRS, as the source names it (`EPSG:2154`, `http://www.opengis.net/def/crs/OGC/1.3/CRS84`)
    pub crs: String,
    /// Its levels, as the source lists them
    pub matrices: Vec<TileMatrix>,
    /// The longitudes and latitudes the source covers (west, south, east, north): nothing is asked for outside
    #[cfg_attr(isard_api, api(ts = "[west: number, south: number, east: number, north: number]"))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds: Option<[f64; 4]>,
    /// Its identifier (a WMTS's `TILEMATRIXSET`), for the helpers that write a tile's URL
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// Whether a CRS's corners are written latitude or northing first: as EPSG orders its axes when named by its code there
/// (`CRS:84` and the IGN's `IGNF:WGS84G`, the same CRS, are longitude first)
pub(super) fn north_first(crs: &str) -> bool {
    crs.to_ascii_uppercase().contains("EPSG") && epsg_code(crs).is_some_and(is_north_first_epsg)
}

impl TileMatrix {
    /// A matrix of a WMTS in `crs`, its tiles 256 pixels and unbounded until set: its resolution from its scale
    /// denominator (in degrees for a geographic CRS), its origin from its top-left corner as the capabilities write it,
    /// latitude first in EPSG's geographic CRSs, northing first in its UPS zones (`CRS:84` and the
    /// IGN's `IGNF:WGS84G` longitude first). A projected CRS's unit is taken as the metre: a grid in feet is not read
    /// right
    #[must_use]
    pub fn from_wmts(id: &str, crs: &str, scale_denominator: f64, top_left: [f64; 2]) -> Self {
        let code = epsg_code(crs);
        let geographic = code.is_some_and(is_geographic_epsg);
        let unit = if geographic { METRES_PER_DEGREE } else { 1.0 };
        let [a, b] = top_left;

        Self {
            id: id.to_owned(),
            resolution: scale_denominator * WMTS_PIXEL / unit,
            resolution_y: None,
            origin: if north_first(crs) { [b, a] } else { [a, b] },
            tile_width: TILE_SIZE,
            tile_height: TILE_SIZE,
            matrix_width: None,
            matrix_height: None,
            limits: None,
        }
    }
}

impl TileMatrixSet {
    /// A tile matrix set from OGC's JSON encoding (17-083r4, as OGC API - Tiles links it from a tileset)
    ///
    /// # Errors
    ///
    /// Not a tile matrix set, no CRS named, or what the map's grids cannot place: a matrix whose origin is not its
    /// top-left corner, or whose rows coalesce tiles (`variableMatrixWidths`)
    pub fn from_ogc_json(json: &[u8]) -> Result<Self, String> {
        let set: OgcTileMatrixSet =
            serde_json::from_slice(json).map_err(|_| "isard: not a tile matrix set".to_owned())?;
        let name = set.id.unwrap_or_default();
        let Some(OgcCrs::Uri(crs) | OgcCrs::Named { uri: crs }) = set.crs else {
            return Err(format!("isard: the tile matrix set {name} names no CRS"));
        };
        // EPSG:3035's `Y` is its northing: OGC's own EuropeanETRS89_LAEAQuad lists `Y, X`
        let latitude_first = match set.ordered_axes.first() {
            Some(axis) => {
                ["lat", "latitude", "n", "north", "northing", "y"].contains(&axis.to_ascii_lowercase().as_str())
            }
            None => north_first(&crs),
        };
        let mut matrices = Vec::with_capacity(set.tile_matrices.len());

        for m in set.tile_matrices {
            if m.corner_of_origin.as_deref().is_some_and(|corner| corner != "topLeft") {
                return Err(format!(
                    "isard: the tile matrix {} of {name}: its origin at its top left only",
                    m.id
                ));
            }
            if !m.variable_matrix_widths.is_empty() {
                return Err(format!(
                    "isard: the tile matrix {} of {name}: tiles coalesced along its rows",
                    m.id
                ));
            }

            let [a, b] = m.point_of_origin;

            matrices.push(TileMatrix {
                id: m.id,
                resolution: m.cell_size,
                resolution_y: None,
                origin: if latitude_first { [b, a] } else { [a, b] },
                tile_width: m.tile_width.unwrap_or(TILE_SIZE),
                tile_height: m.tile_height.unwrap_or(TILE_SIZE),
                matrix_width: m.matrix_width,
                matrix_height: m.matrix_height,
                limits: None,
            });
        }

        Ok(Self {
            crs,
            matrices,
            bounds: None,
            name: (!name.is_empty()).then_some(name),
        })
    }

    /// The set restricted to a source's limits by matrix id (a WMTS layer's, a tileset's), each matrix given its own:
    /// the matrices it does not list are left out. Every matrix where there are none
    #[must_use]
    pub fn limited_to(mut self, limits: &[(String, TileLimits)]) -> Self {
        if limits.is_empty() {
            return self;
        }
        self.matrices
            .retain_mut(|m| match limits.iter().find(|(id, _)| *id == m.id) {
                Some((_, limit)) => {
                    m.limits = Some(*limit);

                    true
                }
                None => false,
            });

        self
    }
}

/// A tile matrix set's JSON, what isard reads of it
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OgcTileMatrixSet {
    id: Option<String>,
    crs: Option<OgcCrs>,
    #[serde(default)]
    ordered_axes: Vec<String>,
    tile_matrices: Vec<OgcTileMatrix>,
}

/// A CRS: a URI, or an object naming one
#[derive(Deserialize)]
#[serde(untagged)]
enum OgcCrs {
    Uri(String),
    Named { uri: String },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OgcTileMatrix {
    #[serde(deserialize_with = "text_or_number")]
    id: String,
    cell_size: f64,
    corner_of_origin: Option<String>,
    #[serde(default)]
    point_of_origin: [f64; 2],
    tile_width: Option<f64>,
    tile_height: Option<f64>,
    matrix_width: Option<f64>,
    matrix_height: Option<f64>,
    #[serde(default)]
    variable_matrix_widths: Vec<serde::de::IgnoredAny>,
}

/// An id written as a text or as a number (`"3"`, `3`)
fn text_or_number<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    Ok(match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::String(text) => text,
        other => other.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wmts_matrix_in_degrees_and_latitude_first() {
        let crs84 = TileMatrix::from_wmts("0", "IGNF:WGS84G", 279_541_132.014_358_8, [-180.0, 90.0]);
        let epsg = TileMatrix::from_wmts("0", "urn:ogc:def:crs:EPSG::4326", 279_541_132.014_358_8, [90.0, -180.0]);

        assert!((crs84.resolution - 180.0 / 256.0).abs() < 1e-9);
        assert_eq!(crs84.origin, [-180.0, 90.0]);
        assert_eq!(epsg.origin, [-180.0, 90.0]);
        // ETRS89 and RGF93 too, as the Spanish IGN's `EPSG:4258` set writes its corner
        for crs in ["EPSG:4258", "urn:ogc:def:crs:EPSG::4171"] {
            assert_eq!(
                TileMatrix::from_wmts("0", crs, 1.0e8, [90.0, -180.0]).origin,
                [-180.0, 90.0]
            );
        }
        assert!((TileMatrix::from_wmts("6", "EPSG:2154", 1.0e7, [0.0, 1.0]).resolution - 2800.0).abs() < 1e-9);
    }

    #[test]
    fn a_corner_northing_first_in_the_ups_zones_and_in_a_set_naming_its_crs_by_urn() {
        assert_eq!(
            TileMatrix::from_wmts("0", "EPSG:32661", 1.0e8, [7.0, -3.0]).origin,
            [-3.0, 7.0]
        );
        assert_eq!(
            TileMatrix::from_wmts("0", "EPSG:3413", 1.0e8, [-3.0, 7.0]).origin,
            [-3.0, 7.0]
        );

        let set = TileMatrixSet::from_ogc_json(
            br#"{"crs":"urn:ogc:def:crs:EPSG::4326","tileMatrices":[{"id":"0","cellSize":1,"pointOfOrigin":[90,-180]}]}"#,
        )
        .unwrap();

        assert_eq!(set.matrices[0].origin, [-180.0, 90.0]);
    }

    #[test]
    fn limits_leave_out_the_matrices_they_do_not_list() {
        let set = TileMatrixSet::from_ogc_json(
            br#"{"crs":"x","tileMatrices":[{"id":0,"cellSize":2},{"id":"1","cellSize":1}]}"#,
        )
        .unwrap()
        .limited_to(&[("1".to_owned(), [0.0, 0.0, 1.0, 1.0])]);

        assert_eq!(set.matrices.len(), 1);
        assert_eq!(set.matrices[0].limits, Some([0.0, 0.0, 1.0, 1.0]));
    }
}
