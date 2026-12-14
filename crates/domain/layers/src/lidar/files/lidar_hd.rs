//! Domain · lidar — the files of the IGN's `LiDAR HD` read from the vector tiles of its tiles' polygons that
//! cartes.gouv.fr shows: each polygon a COPC file's URL; does not know which of them a view opens.

use super::PointCloudFile;
use crate::vector_tiles::mvt;
use glam::DVec2;
use isard_geodesy::crs::lon_lat;

/// The vector tiles of `LiDAR HD`'s tiles, those cartes.gouv.fr shows: a polygon each, its COPC file's URL (`url`)
pub const INDEX_TILES: &str = "https://data.geopf.fr/tms/1.0.0/IGNF_NUAGES-DE-POINTS-LIDAR-HD-produit";
/// Their layer
pub const INDEX_LAYER: &str = "nuage_dalle";
/// Read at this zoom: tiles of 4 to 5 km over France, some 50 KB each
pub const INDEX_ZOOM: u32 = 12;

/// The side of `LiDAR HD`'s files (metres): a square kilometre each
pub const LIDAR_HD_FILE_SIDE: f64 = 1000.0;

/// A vector tile: its zoom, column and row
pub type Tile = (u32, u32, u32);

/// The URL of a vector tile of `LiDAR HD`'s tiles
#[must_use]
pub fn index_tile_url((z, x, y): Tile) -> String {
    format!("{INDEX_TILES}/{z}/{x}/{y}.pbf")
}

/// The files of a vector tile of `LiDAR HD`'s tiles (`INDEX_TILES`): their URL and their polygon's box (degrees)
///
/// # Errors
///
/// When the tile is malformed
pub fn read_index_tile(bytes: &[u8], (z, x, y): Tile) -> Result<Vec<PointCloudFile>, String> {
    let layers = mvt::decode(bytes, |name| name == INDEX_LAYER).map_err(|error| error.to_string())?;
    let Some(layer) = layers.into_iter().next() else {
        return Ok(Vec::new());
    };
    let n = f64::from(1u32 << z);
    let extent = f64::from(layer.extent);
    // A point of the tile (its units, `extent` across) to longitude and latitude
    let lon_lat_of = |u: i32, v: i32| {
        lon_lat(DVec2::new(
            (f64::from(x) + f64::from(u) / extent) / n,
            (f64::from(y) + f64::from(v) / extent) / n,
        ))
    };

    Ok(layer
        .features()
        .filter_map(|feature| {
            let file = feature.property("url")?.string()?.to_owned();
            let points = feature.geometry().flatten();
            let (mut u0, mut v0, mut u1, mut v1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);

            for [u, v] in points {
                (u0, v0, u1, v1) = (u0.min(*u), v0.min(*v), u1.max(*u), v1.max(*v));
            }

            if u0 > u1 {
                return None;
            }

            // v grows towards the south
            let (south_west, north_east) = (lon_lat_of(u0, v1), lon_lat_of(u1, v0));

            Some(PointCloudFile {
                url: file,
                bbox: [south_west.x, south_west.y, north_east.x, north_east.y],
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lidar_hds_tiles_over_paris() {
        let tile = (12, 2074, 1409);
        let parts =
            read_index_tile(include_bytes!("../../../data/lidar/lidar_hd_12_2074_1409.pbf"), tile).expect("a tile");

        assert!(parts.len() > 20, "{} files", parts.len());
        assert!(
            parts
                .iter()
                .all(|f| f.url.ends_with(".copc.laz") && f.bbox[0] < f.bbox[2] && f.bbox[1] < f.bbox[3])
        );

        // A tile of a square kilometre: some 0.0137° across in longitude at Paris
        assert!(parts.iter().all(|f| (f.bbox[2] - f.bbox[0]) < 0.03));
    }
}
