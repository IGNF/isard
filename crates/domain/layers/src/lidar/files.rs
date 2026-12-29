//! Domain · lidar — a point cloud cut in files (a survey's tiles): what a file is and where the files of a cloud are
//! listed; does not know which of them a view opens or how their points are drawn.
//!
//! - `vpc`: the files of a Virtual Point Cloud (VPC, as PDAL wrench and QGIS write it)
//! - `lidar_hd`: those of the IGN's `LiDAR HD`, from the vector tiles of its tiles' polygons that cartes.gouv.fr shows

pub mod lidar_hd;
pub mod vpc;

/// A file of a point cloud cut in tiles: its URL (COPC) and its box (west, south, east, north, degrees)
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(isard_api, api(interface))]
pub struct PointCloudFile {
    /// Its URL
    pub url: String,
    /// West, south, east, north (degrees)
    #[cfg_attr(isard_api, api(ts = "[west: number, south: number, east: number, north: number]"))]
    pub bbox: [f64; 4],
}

/// Whether a URL is an EPT's `ept.json`
#[must_use]
pub fn is_ept(url: &str) -> bool {
    name_of(url) == "ept.json"
}

/// Whether a URL is a Potree 2.0's `metadata.json`
#[must_use]
pub fn is_potree(url: &str) -> bool {
    name_of(url) == "metadata.json"
}

/// Whether a URL is a Potree 1.x's `cloud.js`
#[must_use]
pub fn is_potree1(url: &str) -> bool {
    name_of(url) == "cloud.js"
}

/// The folder of a URL, its trailing `/` included: where a cloud's other files are
#[must_use]
pub fn folder(url: &str) -> String {
    let path = path_of(url);

    path[..path.rfind('/').map_or(0, |i| i + 1)].to_owned()
}

/// The file's name of a URL
fn name_of(url: &str) -> &str {
    path_of(url).rsplit('/').next().unwrap_or_default()
}

/// A URL without its query and fragment
fn path_of(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cloud_is_told_by_its_url_and_its_files_are_beside_it() {
        assert!(is_ept("https://h.org/a/ept.json?key=1"));
        assert!(is_potree("https://h.org/a/metadata.json"));
        assert!(is_potree1("https://h.org/a/cloud.js#v"));
        assert!(!is_ept("https://h.org/a/b.copc.laz"));
        assert!(is_ept("ept.json") && !is_ept("https://h.org/concept.json"));
        assert!(!is_potree("https://h.org/my-metadata.json"));
        assert_eq!(folder("https://h.org/a/ept.json?key=1"), "https://h.org/a/");
        assert_eq!(folder("ept.json"), "");
    }
}
