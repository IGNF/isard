//! A WFS 2.0's features in GeoJSON (`GetFeature`): the request of the features of a box, and the pages that follow the
//! first. The Géoplateforme's WFS unless another is given. What `geoplateformeWfs` asks in one go, and what `follow`
//! asks tile by tile.

use isard_system::url::form_value;
use serde::Deserialize;

/// The Géoplateforme's WFS (IGN, France; open, no key)
pub const GEOPLATEFORME: &str = "https://data.geopf.fr/wfs/ows";
/// Features asked for in one request: the most the Géoplateforme's WFS returns
pub const PAGE: u32 = 5000;

/// A `GetFeature` request: the features of a feature type that meet a box
#[derive(Clone, Debug, PartialEq)]
pub struct GetFeature {
    /// The service (WFS 2.0 with a GeoJSON output); its own query is replaced
    pub url: String,
    /// The feature type (`BDTOPO_V3:batiment`)
    pub type_name: String,
    /// The box: west, south, east, north (degrees)
    pub bounds: [f64; 4],
    /// The CRS the features are asked in; None for EPSG:4326
    pub srs_name: Option<String>,
    /// Features at most
    pub count: u32,
    /// The index of the first feature: 0 for the first page
    pub start: u32,
    /// Other parameters of the request (`CQL_FILTER`, `PROPERTYNAME`…), after the others
    pub params: Vec<(String, String)>,
}

impl GetFeature {
    /// The request's URL, its query written as the browser's `URLSearchParams` writes it, byte
    /// for byte (the visual tests answer them from their recordings)
    #[must_use]
    pub fn url(&self) -> String {
        let [west, south, east, north] = self.bounds;
        let base = self
            .url
            .split_once(['?', '#'])
            .map_or(self.url.as_str(), |(base, _)| base);
        // WFS 2.0 in EPSG:4326: the latitude first
        let bbox = format!("{south},{west},{north},{east},urn:ogc:def:crs:EPSG::4326");
        let count = self.count.to_string();
        let start = self.start.to_string();
        let mut query = vec![
            ("SERVICE", "WFS"),
            ("VERSION", "2.0.0"),
            ("REQUEST", "GetFeature"),
            ("TYPENAMES", self.type_name.as_str()),
            ("OUTPUTFORMAT", "application/json"),
            ("SRSNAME", self.srs_name.as_deref().unwrap_or("EPSG:4326")),
            ("BBOX", bbox.as_str()),
            ("COUNT", count.as_str()),
        ];

        // The first page has no STARTINDEX
        if self.start > 0 {
            query.push(("STARTINDEX", start.as_str()));
        }
        for (name, value) in &self.params {
            // A parameter given again takes the place of the one written, whatever its case (OGC 09-025r2, 6.2.5.2)
            match query.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
                Some(written) => written.1 = value.as_str(),
                None => query.push((name.as_str(), value.as_str())),
            }
        }

        let query: Vec<String> = query
            .iter()
            .map(|(name, value)| format!("{}={}", form_value(name), form_value(value)))
            .collect();

        format!("{base}?{}", query.join("&"))
    }
}

/// What a page tells of the features it is one page of
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageHead {
    #[serde(default)]
    features: Vec<serde::de::IgnoredAny>,
    /// A number, or a text from some servers
    number_matched: Option<serde_json::Value>,
}

/// The first page's features and the features the box holds in all (its `numberMatched`; None when it does not say)
///
/// # Errors
///
/// The page is not a GeoJSON feature collection
pub fn read_first_page(page: &[u8]) -> Result<(u32, Option<u32>), String> {
    let head: PageHead = serde_json::from_slice(page).map_err(|e| format!("not a GeoJSON feature collection: {e}"))?;
    let matched = match head.number_matched {
        Some(serde_json::Value::Number(n)) => n.as_f64(),
        Some(serde_json::Value::String(s)) => s.trim().parse().ok(),
        _ => None,
    };

    Ok((
        u32::try_from(head.features.len()).unwrap_or(u32::MAX),
        matched
            .filter(|m| m.is_finite() && *m >= 0.0)
            .map(|m| m.min(f64::from(u32::MAX)) as u32),
    ))
}

/// The pages after the first, asked together: their first index and their size, up to `limit` features of the
/// `matched` the box holds. Each is as large as the first came: a server may give fewer features than asked (its
/// `CountDefault`, OGC 09-025r2, 7.6.3.5), and `numberMatched` alone says that some are left. None when the first page
/// holds them all, holds none, or the server does not say how many there are
#[must_use]
pub fn next_pages(first: u32, matched: Option<u32>, limit: u32) -> Vec<(u32, u32)> {
    let total = matched.unwrap_or(0).min(limit);

    if first == 0 {
        return Vec::new();
    }

    (first..total)
        .step_by(first as usize)
        .map(|start| (start, first.min(total - start)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paris() -> GetFeature {
        GetFeature {
            url: GEOPLATEFORME.to_owned(),
            type_name: "BDTOPO_V3:batiment".to_owned(),
            bounds: [2.41, 48.84, 2.43, 48.85],
            srs_name: None,
            count: 5000,
            start: 0,
            params: Vec::new(),
        }
    }

    #[test]
    fn a_parameter_given_in_another_case_replaces_the_one_written() {
        let url = GetFeature {
            params: vec![("count".into(), "100".into())],
            ..paris()
        }
        .url();

        assert!(url.contains("&COUNT=100") && !url.contains("count="), "{url}");
    }

    #[test]
    fn a_request_asks_for_a_box_latitude_first() {
        assert_eq!(
            paris().url(),
            "https://data.geopf.fr/wfs/ows?SERVICE=WFS&VERSION=2.0.0&REQUEST=GetFeature&TYPENAMES=BDTOPO_V3%3Abatiment\
             &OUTPUTFORMAT=application%2Fjson&SRSNAME=EPSG%3A4326\
             &BBOX=48.84%2C2.41%2C48.85%2C2.43%2Curn%3Aogc%3Adef%3Acrs%3AEPSG%3A%3A4326&COUNT=5000"
        );
    }

    #[test]
    fn a_later_page_starts_at_its_index_and_parameters_come_last_or_replace() {
        let request = GetFeature {
            srs_name: Some("EPSG:2154".to_owned()),
            start: 5000,
            params: vec![
                ("CQL_FILTER".to_owned(), "hauteur > 30".to_owned()),
                ("COUNT".to_owned(), "10".to_owned()),
            ],
            url: "https://example.org/wfs?old=1".to_owned(),
            ..paris()
        };
        let url = request.url();

        assert!(url.starts_with("https://example.org/wfs?SERVICE=WFS&"));
        assert!(url.contains("&SRSNAME=EPSG%3A2154&"));
        assert!(url.ends_with("&COUNT=10&STARTINDEX=5000&CQL_FILTER=hauteur+%3E+30"));
    }

    #[test]
    fn the_first_page_tells_how_many_features_the_box_holds() {
        assert_eq!(
            read_first_page(br#"{"type":"FeatureCollection","numberMatched":12000,"features":[{},{}]}"#),
            Ok((2, Some(12000)))
        );
        assert_eq!(
            read_first_page(br#"{"type":"FeatureCollection","numberMatched":"7","features":[]}"#),
            Ok((0, Some(7)))
        );
        assert_eq!(read_first_page(br#"{"features":[]}"#), Ok((0, None)));
        assert!(read_first_page(b"<xml/>").is_err());
    }

    #[test]
    fn the_pages_after_the_first_are_asked_up_to_the_limit() {
        assert_eq!(next_pages(5000, Some(12_000), 50_000), [(5000, 5000), (10_000, 2000)]);
        assert_eq!(next_pages(5000, Some(12_000), 8000), [(5000, 3000)]);
        // A server that gives 1000 at most though 5000 are asked: by its own pages
        assert_eq!(next_pages(1000, Some(2500), 50_000), [(1000, 1000), (2000, 500)]);
        // None, all of them, or a server that does not say: the first page is all
        assert_eq!(next_pages(0, Some(12_000), 50_000), []);
        assert_eq!(next_pages(1200, Some(1200), 50_000), []);
        assert_eq!(next_pages(5000, Some(5000), 50_000), []);
        assert_eq!(next_pages(5000, None, 50_000), []);
    }
}
