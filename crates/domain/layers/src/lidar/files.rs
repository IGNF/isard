//! A point cloud cut in files (a survey's tiles): which files to open over a view, the nearest its center first, those
//! open kept rather than given up for others hardly nearer; the files of a Virtual Point Cloud (VPC, as PDAL wrench and
//! QGIS write it); those of the IGN's `LiDAR HD`, from the vector tiles of its tiles' polygons that cartes.gouv.fr shows.
//! The browser's engine and the native one choose them alike, as the camera stops

use isard_core::data::url;
use isard_layers::vector_tiles::mvt;

/// A file of a point cloud cut in tiles: its URL (COPC) and its box (west, south, east, north, degrees)
#[derive(Clone, Debug, PartialEq)]
pub struct PointCloudFile {
    /// Its URL
    pub url: String,
    /// West, south, east, north (degrees)
    pub bbox: [f64; 4],
}

/// Two boxes (west, south, east, north) overlap
#[must_use]
pub fn overlaps(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// The squared distance of a file open is divided by this: twice as far, it still goes before a file not open (closed,
/// then opened and its hierarchy fetched again, as the camera goes to and fro)
pub const OPEN_BOOST: f64 = 4.0;

/// The squared distance from `center` (longitude, latitude) to the middle of a box, in degrees of latitude
fn distance2([lon, lat]: [f64; 2], [west, south, east, north]: [f64; 4]) -> f64 {
    let dx = (f64::midpoint(west, east) - lon) * lat.to_radians().cos();
    let dy = f64::midpoint(south, north) - lat;

    dx * dx + dy * dy
}

/// The URLs of the files to open among `found` (those over the view): the `max` nearest `center`, those in `open`
/// nearer by `OPEN_BOOST`, the nearest first
#[must_use]
pub fn nearest(found: &[PointCloudFile], center: [f64; 2], open: &[String], max: usize) -> Vec<String> {
    let mut ranked: Vec<(f64, &str)> = found
        .iter()
        .map(|file| {
            let boost = if open.contains(&file.url) { OPEN_BOOST } else { 1.0 };

            (distance2(center, file.bbox) / boost, file.url.as_str())
        })
        .collect();

    ranked.sort_by(|a, b| a.0.total_cmp(&b.0));
    ranked.into_iter().take(max).map(|(_, url)| url.to_owned()).collect()
}

/// The files of a VPC (a STAC `ItemCollection` of COPC files: each item's box, of four numbers or six with the bottom
/// and the top, and its asset `data`, else its first), their URLs against `base` (the VPC's) when given
///
/// # Errors
///
/// When it is not JSON
pub fn vpc(json: &[u8], base: Option<&str>) -> Result<Vec<PointCloudFile>, String> {
    let value: serde_json::Value = serde_json::from_slice(json).map_err(|e| format!("a VPC: {e}"))?;
    let items = value["features"].as_array().map_or(&[][..], Vec::as_slice);

    Ok(items
        .iter()
        .filter_map(|item| {
            let assets = item["assets"].as_object()?;
            let href = assets
                .get("data")
                .or_else(|| assets.values().next())?
                .get("href")?
                .as_str()?;
            let bbox: Vec<f64> = item["bbox"]
                .as_array()?
                .iter()
                .filter_map(serde_json::Value::as_f64)
                .collect();
            // West, south, east, north: the bottom and the top of a box of six left out
            let [w, s, e, n] = match bbox.as_slice() {
                [w, s, _, e, n, _] | [w, s, e, n] => [*w, *s, *e, *n],
                _ => return None,
            };

            Some(PointCloudFile {
                url: base.map_or_else(|| href.to_owned(), |base| url::resolve(base, href)),
                bbox: [w, s, e, n],
            })
        })
        .collect())
}

/// The vector tiles of `LiDAR HD`'s tiles, those cartes.gouv.fr shows: a polygon each, its COPC file's URL (`url`)
pub const LIDAR_HD_TILES: &str = "https://data.geopf.fr/tms/1.0.0/IGNF_NUAGES-DE-POINTS-LIDAR-HD-produit";
/// Their layer
pub const LIDAR_HD_TILES_LAYER: &str = "nuage_dalle";
/// Read at this zoom: tiles of 4 to 5 km over France, some 50 KB, nine at most over the reach
pub const LIDAR_HD_TILES_ZOOM: u32 = 12;
/// Vector tiles kept decoded, the most recent
pub const LIDAR_HD_TILES_KEPT: usize = 32;
/// Kilometres about the center within which `LiDAR HD`'s files are opened
pub const LIDAR_HD_REACH_KM: f64 = 4.0;

/// A vector tile: its zoom, column and row
pub type Tile = (u32, u32, u32);

/// The URL of a vector tile of `LiDAR HD`'s tiles
#[must_use]
pub fn lidar_hd_tile_url((z, x, y): Tile) -> String {
    format!("{LIDAR_HD_TILES}/{z}/{x}/{y}.pbf")
}

/// The Web Mercator tile at zoom `z` holding a longitude and latitude
#[must_use]
pub fn tile_at(z: u32, lon: f64, lat: f64) -> (u32, u32) {
    let n = f64::from(1u32 << z);
    let sin = lat.clamp(-85.05, 85.05).to_radians().sin();
    let x = ((lon + 180.0) / 360.0 * n).floor();
    let y = ((0.5 - ((1.0 + sin) / (1.0 - sin)).ln() / (4.0 * std::f64::consts::PI)) * n).floor();
    let cell = |v: f64| v.clamp(0.0, n - 1.0) as u32;

    (cell(x), cell(y))
}

/// The box of the view (`view`: west, south, east, north) within `LIDAR_HD_REACH_KM` of its center, none when they do
/// not meet; and the vector tiles over it
#[must_use]
pub fn lidar_hd_near(view: [f64; 4], [lon, lat]: [f64; 2]) -> Option<([f64; 4], Vec<Tile>)> {
    let d_lat = LIDAR_HD_REACH_KM / 111.32;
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

    let z = LIDAR_HD_TILES_ZOOM;
    let (x0, y0) = tile_at(z, near[0], near[3]);
    let (x1, y1) = tile_at(z, near[2], near[1]);
    let tiles = (y0..=y1).flat_map(|y| (x0..=x1).map(move |x| (z, x, y))).collect();

    Some((near, tiles))
}

/// The files of a vector tile of `LiDAR HD`'s tiles (`LIDAR_HD_TILES`): their URL and their polygon's box (degrees)
///
/// # Errors
///
/// When the tile is malformed
pub fn lidar_hd_tile(bytes: &[u8], (z, x, y): Tile) -> Result<Vec<PointCloudFile>, String> {
    let layers = mvt::decode(bytes, |name| name == LIDAR_HD_TILES_LAYER).map_err(|error| error.to_string())?;
    let Some(layer) = layers.into_iter().next() else {
        return Ok(Vec::new());
    };
    let n = f64::from(1u32 << z);
    let extent = f64::from(layer.extent);
    let lon = |u: i32| (f64::from(x) + f64::from(u) / extent) / n * 360.0 - 180.0;
    let lat = |v: i32| {
        let t = std::f64::consts::PI * (1.0 - 2.0 * (f64::from(y) + f64::from(v) / extent) / n);

        t.sinh().atan().to_degrees()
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

            (u0 <= u1).then(|| PointCloudFile {
                url: file,
                bbox: [lon(u0), lat(v1), lon(u1), lat(v0)],
            })
        })
        .collect())
}

/// `LiDAR HD`'s files of its vector tiles near the center (`lidar_hd_near`): a tile's polygon cut by the vector tiles'
/// edges, its parts' boxes put together, each file once; those over `near`
#[must_use]
pub fn lidar_hd_files(tiles: impl IntoIterator<Item = PointCloudFile>, near: [f64; 4]) -> Vec<PointCloudFile> {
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

/// Files as bytes, as the decoding workers give them to the engine (`readPointCloudFiles`): each its box (4 f64,
/// little-endian), its URL's length (u32) and its URL (UTF-8). The engine reads them without a float parser
#[must_use]
pub fn to_bytes(files: &[PointCloudFile]) -> Vec<u8> {
    let mut out = Vec::new();

    for file in files {
        file.bbox.iter().for_each(|v| out.extend_from_slice(&v.to_le_bytes()));
        out.extend_from_slice(&(file.url.len() as u32).to_le_bytes());
        out.extend_from_slice(file.url.as_bytes());
    }

    out
}

/// Files from their bytes (`to_bytes`); those after a malformed one left out
#[must_use]
pub fn from_bytes(bytes: &[u8]) -> Vec<PointCloudFile> {
    let mut files = Vec::new();
    let mut at = 0;

    while let Some(head) = bytes.get(at..at + 36) {
        let f = |i: usize| f64::from_le_bytes(head[i * 8..i * 8 + 8].try_into().unwrap_or_default());
        let length = u32::from_le_bytes(head[32..36].try_into().unwrap_or_default()) as usize;
        let Some(url) = bytes
            .get(at + 36..at + 36 + length)
            .and_then(|b| std::str::from_utf8(b).ok())
        else {
            break;
        };

        files.push(PointCloudFile {
            url: url.to_owned(),
            bbox: [f(0), f(1), f(2), f(3)],
        });
        at += 36 + length;
    }

    files
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file at `bbox`
    fn file(url: &str, bbox: [f64; 4]) -> PointCloudFile {
        PointCloudFile {
            url: url.to_owned(),
            bbox,
        }
    }

    #[test]
    fn the_nearest_first_those_open_kept() {
        let found = [
            file("far", [2.0, 48.0, 2.01, 48.01]),
            file("near", [2.3, 48.8, 2.31, 48.81]),
            file("nearer", [2.33, 48.84, 2.34, 48.85]),
        ];
        let center = [2.35, 48.85];

        assert_eq!(nearest(&found, center, &[], 2), ["nearer", "near"]);
        // "near" open, twice as far as "nearer" at most: it goes first
        assert_eq!(nearest(&found, [2.325, 48.83], &["near".to_owned()], 1), ["near"]);
    }

    #[test]
    fn a_vpcs_files_against_its_url() {
        let json = br#"{"type":"FeatureCollection","features":[
            {"bbox":[2.3,48.8,0,2.31,48.81,40],"assets":{"data":{"href":"tiles/a.copc.laz"}}},
            {"bbox":[2.31,48.8,2.32,48.81],"assets":{"other":{"href":"https://o.org/b.copc.laz"}}},
            {"assets":{"data":{"href":"c.copc.laz"}}}
        ]}"#;
        let files = vpc(json, Some("https://h.org/survey/all.vpc")).expect("a VPC");

        assert_eq!(
            files,
            [
                file("https://h.org/survey/tiles/a.copc.laz", [2.3, 48.8, 2.31, 48.81]),
                file("https://o.org/b.copc.laz", [2.31, 48.8, 2.32, 48.81]),
            ]
        );
        assert!(vpc(b"not json", None).is_err());
    }

    #[test]
    fn lidar_hds_tiles_over_paris() {
        let tile = (12, 2074, 1409);
        let parts = lidar_hd_tile(include_bytes!("../data/lidar_hd_12_2074_1409.pbf"), tile).expect("a tile");

        assert!(parts.len() > 20, "{} files", parts.len());
        assert!(
            parts
                .iter()
                .all(|f| f.url.ends_with(".copc.laz") && f.bbox[0] < f.bbox[2] && f.bbox[1] < f.bbox[3])
        );

        // Near Notre-Dame: the view's box within the reach, the vector tiles over it, the files over that box
        let (near, tiles) = lidar_hd_near([2.2, 48.8, 2.5, 48.9], [2.3497, 48.8531]).expect("near the center");

        assert!(tiles.contains(&tile) && tiles.len() <= 9, "{tiles:?}");

        let files = lidar_hd_files(parts, near);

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
    fn files_through_bytes() {
        let files = [
            file("https://h.org/a.copc.laz", [2.3, 48.8, 2.31, 48.81]),
            file("é.copc.laz", [-1.5, 0.0, 1e-9, 90.0]),
        ];

        assert_eq!(from_bytes(&to_bytes(&files)), files);
        assert_eq!(from_bytes(&to_bytes(&files)[..40]), []);
    }

    #[test]
    fn a_tile_at_a_point() {
        assert_eq!(tile_at(12, 2.3497, 48.8531), (2074, 1409));
        assert_eq!(tile_at(0, 10.0, 10.0), (0, 0));
        assert!(lidar_hd_near([2.0, 48.0, 2.1, 48.1], [2.35, 48.85]).is_none());
    }
}
