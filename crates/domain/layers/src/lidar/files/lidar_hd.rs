//! Domain · lidar — the files of the IGN's `LiDAR HD` read from the vector tiles of its tiles' polygons that
//! cartes.gouv.fr shows: each polygon a COPC file's URL; does not know which of them a view opens.

use super::{PointCloudFile, overlaps};
use crate::vector_tiles::mvt;
use glam::DVec2;
use isard_geodesy::crs::{lon_lat, mercator};

/// The vector tiles of `LiDAR HD`'s tiles, those cartes.gouv.fr shows: a polygon each, its COPC file's URL (`url`)
pub const INDEX_TILES: &str = "https://data.geopf.fr/tms/1.0.0/IGNF_NUAGES-DE-POINTS-LIDAR-HD-produit";
/// Their layer
pub const INDEX_LAYER: &str = "nuage_dalle";
/// Read at this zoom: tiles of 4 to 5 km over France, some 50 KB, nine at most over the reach
pub const INDEX_ZOOM: u32 = 12;
/// Kilometres about the center within which `LiDAR HD`'s files are opened
pub const REACH_KM: f64 = 4.0;

/// A vector tile: its zoom, column and row
pub type Tile = (u32, u32, u32);

/// The URL of a vector tile of `LiDAR HD`'s tiles
#[must_use]
pub fn index_tile_url((z, x, y): Tile) -> String {
    format!("{INDEX_TILES}/{z}/{x}/{y}.pbf")
}

/// The Web Mercator tile at zoom `z` holding a longitude and latitude
#[must_use]
pub fn tile_at(z: u32, lon: f64, lat: f64) -> (u32, u32) {
    let n = f64::from(1u32 << z);
    let at = mercator(lon, lat) * n;
    let cell = |v: f64| v.floor().clamp(0.0, n - 1.0) as u32;

    (cell(at.x), cell(at.y))
}

/// The box of the view (`view`: west, south, east, north) within `REACH_KM` of its center, none when they do
/// not meet; and the vector tiles over it
#[must_use]
pub fn near_center(view: [f64; 4], [lon, lat]: [f64; 2]) -> Option<([f64; 4], Vec<Tile>)> {
    let d_lat = REACH_KM / 111.32;
    let d_lon = d_lat / lat.to_radians().cos().max(0.1);
    let near = [
        view[0].max(lon - d_lon),
        view[1].max(lat - d_lat),
        view[2].min(lon + d_lon),
        view[3].min(lat + d_lat),
    ];

    if near[0] >= near[2] || near[1] >= near[3] {
        return None;
    }

    let z = INDEX_ZOOM;
    let (x0, y0) = tile_at(z, near[0], near[3]);
    let (x1, y1) = tile_at(z, near[2], near[1]);
    let tiles = (y0..=y1).flat_map(|y| (x0..=x1).map(move |x| (z, x, y))).collect();

    Some((near, tiles))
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

/// `LiDAR HD`'s files of its vector tiles near the center (`near_center`): a tile's polygon cut by the vector tiles'
/// edges, its parts' boxes put together, each file once; those over `near`
#[must_use]
pub fn files_near(tiles: impl IntoIterator<Item = PointCloudFile>, near: [f64; 4]) -> Vec<PointCloudFile> {
    let mut files: Vec<PointCloudFile> = Vec::new();

    for part in tiles {
        match files.iter_mut().find(|file| file.url == part.url) {
            Some(file) => {
                let [w, s, e, n] = part.bbox;

                file.bbox = [
                    file.bbox[0].min(w),
                    file.bbox[1].min(s),
                    file.bbox[2].max(e),
                    file.bbox[3].max(n),
                ];
            }
            None => files.push(part),
        }
    }
    files.retain(|file| overlaps(file.bbox, near));

    files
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

        // Near Notre-Dame: the view's box within the reach, the vector tiles over it, the files over that box
        let (near, tiles) = near_center([2.2, 48.8, 2.5, 48.9], [2.3497, 48.8531]).expect("near the center");

        assert!(tiles.contains(&tile) && tiles.len() <= 9, "{tiles:?}");

        let files = files_near(parts, near);

        assert_ne!(files.len(), 0, "files near Notre-Dame");
        assert!(files.iter().all(|f| overlaps(f.bbox, near)));
        // Each file once
        assert!(
            files
                .iter()
                .enumerate()
                .all(|(i, f)| files[..i].iter().all(|g| g.url != f.url))
        );
        // A tile of a square kilometre: some 0.0137° across in longitude at Paris
        assert!(files.iter().all(|f| (f.bbox[2] - f.bbox[0]) < 0.03));
    }

    #[test]
    fn a_tile_at_a_point() {
        assert_eq!(tile_at(12, 2.3497, 48.8531), (2074, 1409));
        assert_eq!(tile_at(0, 10.0, 10.0), (0, 0));
        assert!(near_center([2.0, 48.0, 2.1, 48.1], [2.35, 48.85]).is_none());
    }
}
