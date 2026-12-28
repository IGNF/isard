//! Domain · lidar — the files of a Virtual Point Cloud (a STAC `ItemCollection` of COPC files, as PDAL wrench and QGIS
//! write it); does not know which of them a view opens.

use super::PointCloudFile;
use isard_system::url;

/// The files of a VPC (a STAC `ItemCollection` of COPC files: each item's box, of four numbers or six with the bottom
/// and the top, and its asset `data`, else its first), their URLs against `base` (the VPC's) when given
///
/// # Errors
///
/// When it is not JSON, has no `features`, or none of them has both a box and a file (some without are left out)
pub fn files(json: &[u8], base: Option<&str>) -> Result<Vec<PointCloudFile>, String> {
    let value: serde_json::Value = serde_json::from_slice(json).map_err(|e| format!("a VPC: {e}"))?;
    let items = value["features"].as_array().ok_or("a VPC without its features")?;
    let files: Vec<PointCloudFile> = items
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
        .collect();

    if files.is_empty() && !items.is_empty() {
        return Err("a VPC whose features have no box (bbox) or no file (assets)".into());
    }

    Ok(files)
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
    fn a_vpcs_files_against_its_url() {
        let json = br#"{"type":"FeatureCollection","features":[
            {"bbox":[2.3,48.8,0,2.31,48.81,40],"assets":{"data":{"href":"tiles/a.copc.laz"}}},
            {"bbox":[2.31,48.8,2.32,48.81],"assets":{"other":{"href":"https://o.org/b.copc.laz"}}},
            {"assets":{"data":{"href":"c.copc.laz"}}}
        ]}"#;
        let found = files(json, Some("https://h.org/survey/all.vpc")).expect("a VPC");

        assert_eq!(
            found,
            [
                file("https://h.org/survey/tiles/a.copc.laz", [2.3, 48.8, 2.31, 48.81]),
                file("https://o.org/b.copc.laz", [2.31, 48.8, 2.32, 48.81]),
            ]
        );
        assert!(files(b"not json", None).is_err());
        assert!(files(br#"{"type":"Point"}"#, None).is_err());
        assert!(files(br#"{"features":[{"assets":{"data":{"href":"c.copc.laz"}}}]}"#, None).is_err());
        assert_eq!(files(br#"{"features":[]}"#, None), Ok(Vec::new()));
    }
}
