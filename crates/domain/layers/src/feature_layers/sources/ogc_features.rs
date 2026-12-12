//! OGC API - Features: the request of a collection's items (by box, by a CQL2 filter, in another CRS, some of their
//! properties), and the next page each page links to. What `ogcFeatures` asks page by page.

use isard_system::url::{component, resolve};
use serde::Deserialize;

/// The items of a collection asked for
#[derive(Clone, Debug, PartialEq)]
pub struct Items {
    /// The service's landing page
    pub url: String,
    /// The collection's id
    pub collection: String,
    /// The box the features meet: west, south, east, north (degrees)
    pub bbox: Option<[f64; 4]>,
    /// A CQL2 filter (Part 3)
    pub filter: Option<String>,
    /// The filter's language (`cql2-text`, `cql2-json`)
    pub filter_lang: String,
    /// The CRS of the features' coordinates (Part 2), a URI; None for the server's, CRS84
    pub crs: Option<String>,
    /// The properties kept; None for all of them
    pub properties: Option<Vec<String>>,
    /// Features at most
    pub count: u32,
    /// Features a page
    pub page_size: u32,
}

impl Items {
    /// The URL of the first page. Spaces written `%20`, not `+` (`URLSearchParams`): a server writes a `+` again as
    /// `%2B` in its next link, which breaks the filter past one page
    #[must_use]
    pub fn url(&self) -> String {
        let base = self.url.strip_suffix('/').unwrap_or(&self.url);
        let mut query = vec![
            ("f", "json".to_owned()),
            ("limit", self.page_size.min(self.count).max(1).to_string()),
        ];

        if let Some(bbox) = self.bbox {
            query.push(("bbox", bbox.map(|v| v.to_string()).join(",")));
        }
        if let Some(filter) = &self.filter {
            query.push(("filter", filter.clone()));
            query.push(("filter-lang", self.filter_lang.clone()));
        }
        if let Some(crs) = &self.crs {
            query.push(("crs", crs.clone()));
        }
        if let Some(properties) = &self.properties {
            query.push(("properties", properties.join(",")));
        }

        let query: Vec<String> = query
            .iter()
            .map(|(name, value)| format!("{name}={}", component(value)))
            .collect();

        format!(
            "{base}/collections/{}/items?{}",
            component(&self.collection),
            query.join("&")
        )
    }
}

/// What a page tells: its features, its links
#[derive(Deserialize)]
struct Page {
    features: Vec<serde::de::IgnoredAny>,
    #[serde(default)]
    links: Vec<Link>,
}

#[derive(Deserialize)]
struct Link {
    href: String,
    #[serde(default)]
    rel: String,
}

/// The features a page holds and the URL of the next page (its `next` link, resolved against `asked`, the page's
/// URL); None at the last page. An empty page ends the paging whatever its links say (a server that always links
/// further)
///
/// # Errors
///
/// The page is not a GeoJSON feature collection
pub fn read_page(page: &[u8], asked: &str) -> Result<(u32, Option<String>), String> {
    let page: Page = serde_json::from_slice(page).map_err(|_| format!("{asked}: not a GeoJSON feature collection"))?;
    let count = u32::try_from(page.features.len()).unwrap_or(u32::MAX);
    let next = page
        .links
        .into_iter()
        .find(|link| link.rel == "next")
        .filter(|_| count > 0)
        .map(|link| resolve(asked, &link.href));

    Ok((count, next))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buildings() -> Items {
        Items {
            url: "https://example.org/ogc/".to_owned(),
            collection: "buildings".to_owned(),
            bbox: None,
            filter: None,
            filter_lang: "cql2-text".to_owned(),
            crs: None,
            properties: None,
            count: 10_000,
            page_size: 1000,
        }
    }

    #[test]
    fn the_first_page_is_asked_with_its_box_filter_crs_and_properties() {
        assert_eq!(
            buildings().url(),
            "https://example.org/ogc/collections/buildings/items?f=json&limit=1000"
        );

        let items = Items {
            bbox: Some([2.3, 48.8, 2.4, 48.9]),
            filter: Some("ueboname = 'Kleve'".to_owned()),
            crs: Some("http://www.opengis.net/def/crs/EPSG/0/2154".to_owned()),
            properties: Some(vec!["name".to_owned(), "height".to_owned()]),
            count: 300,
            ..buildings()
        };

        assert_eq!(
            items.url(),
            "https://example.org/ogc/collections/buildings/items?f=json&limit=300&bbox=2.3%2C48.8%2C2.4%2C48.9\
             &filter=ueboname%20%3D%20'Kleve'&filter-lang=cql2-text\
             &crs=http%3A%2F%2Fwww.opengis.net%2Fdef%2Fcrs%2FEPSG%2F0%2F2154&properties=name%2Cheight"
        );
    }

    #[test]
    fn a_page_links_to_the_next_until_the_last_or_an_empty_one() {
        let asked = "https://example.org/ogc/collections/b/items?f=json&limit=2";
        let page = br#"{"type":"FeatureCollection","features":[{},{}],
            "links":[{"rel":"self","href":"x"},{"rel":"next","href":"items?f=json&limit=2&offset=2"}]}"#;

        assert_eq!(
            read_page(page, asked),
            Ok((
                2,
                Some("https://example.org/ogc/collections/b/items?f=json&limit=2&offset=2".to_owned())
            ))
        );
        assert_eq!(read_page(br#"{"features":[{}]}"#, asked), Ok((1, None)));
        assert_eq!(
            read_page(
                br#"{"features":[],"links":[{"rel":"next","href":"https://o.org/n"}]}"#,
                asked
            ),
            Ok((0, None))
        );
        assert!(read_page(b"{}", asked).is_err());
    }
}
