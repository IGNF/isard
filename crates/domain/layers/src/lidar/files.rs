//! Domain · lidar — a point cloud cut in files (a survey's tiles): what a file is and where the files of a cloud are
//! listed; does not know which of them a view opens or how their points are drawn.
//!
//! - `vpc`: the files of a Virtual Point Cloud (VPC, as PDAL wrench and QGIS write it)
//! - `lidar_hd`: those of the IGN's `LiDAR HD`, from the vector tiles of its tiles' polygons that cartes.gouv.fr shows

pub mod lidar_hd;
pub mod vpc;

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

/// Files as bytes, as the decoding workers give them to the engine (`readLidarHdTile`): each its box (4 f64,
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
    fn files_through_bytes() {
        let files = [
            file("https://h.org/a.copc.laz", [2.3, 48.8, 2.31, 48.81]),
            file("é.copc.laz", [-1.5, 0.0, 1e-9, 90.0]),
        ];

        assert_eq!(from_bytes(&to_bytes(&files)), files);
        assert_eq!(from_bytes(&to_bytes(&files)[..40]), []);
    }
}
