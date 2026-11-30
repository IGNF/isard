//! Remote services, one question and one answer each, asked through the `Fetch` port of `isard-system`:
//!
//! - `geocoding`: the places matching a text (`Geocoder`), the places at a position (`ReverseGeocoder`)
//! - `routing`: a route between two places, the area reached from one within a time or a distance (`Router`)
//! - `elevation`: the ground's altitude at points, without loading any tile (`Elevation`)
//! - `catalog`: what a service offers, read from its description: a WMTS's capabilities, an OGC API's collections
//! - `geoplateforme`: the IGN Géoplateforme's services, the default implementations of the traits above
//!
//! An application plugs its own service by implementing the trait. What the map displays continuously (WMTS, WMS,
//! 3D Tiles and point clouds, the Géoplateforme's too) is a source, in `isard-layers`, not a service. Neither
//! `isard-map` nor `isard-layers` imports this crate (`docs/contribute/target.md`).

#![forbid(unsafe_code)]

pub mod catalog;
pub mod elevation;
pub mod geocoding;
pub mod geoplateforme;
pub mod routing;

use isard_system::{Fetch, FetchError, Request};
use std::fmt;

/// Why a service gave no answer
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServiceError {
    /// The request failed (an error status, no answer, refused by the page's rules, cancelled)
    Fetch {
        /// What was asked
        url: String,
        /// Why it failed
        error: FetchError,
    },
    /// Nothing at the URL (404, 410) where a document was expected (a catalog, altitudes)
    Missing {
        /// What was asked
        url: String,
    },
    /// The answer is not what the service describes: not JSON, a field missing, not a WMTS document
    Unreadable {
        /// What was asked
        url: String,
        /// What was wrong with it
        why: String,
    },
}

impl fmt::Display for ServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fetch { url, error } => write!(f, "{url}: {error}"),
            Self::Missing { url } => write!(f, "{url}: nothing there (HTTP 404 or 410)"),
            Self::Unreadable { url, why } => write!(f, "{url}: {why}"),
        }
    }
}

impl std::error::Error for ServiceError {}

/// The body at `url`, None when there is nothing there (404, 410): the one request every service makes
///
/// # Errors
///
/// The request failed (`ServiceError::Fetch`)
pub(crate) async fn get<F: Fetch<Body = Vec<u8>>>(fetch: &F, url: &str) -> Result<Option<Vec<u8>>, ServiceError> {
    fetch
        .fetch(&Request::new(url))
        .await
        .map_err(|error| ServiceError::Fetch {
            url: url.to_owned(),
            error,
        })
}

/// The JSON answer at `url` read as `T`, None when there is nothing there
///
/// # Errors
///
/// The request failed, or its answer is not a `T` (`ServiceError::Unreadable`)
pub(crate) async fn get_json<T: serde::de::DeserializeOwned, F: Fetch<Body = Vec<u8>>>(
    fetch: &F,
    url: &str,
) -> Result<Option<T>, ServiceError> {
    let Some(body) = get(fetch, url).await? else {
        return Ok(None);
    };

    serde_json::from_slice(&body)
        .map(Some)
        .map_err(|error| unreadable(url, &error))
}

/// An answer that is not what the service describes
pub(crate) fn unreadable(url: &str, why: &impl fmt::Display) -> ServiceError {
    ServiceError::Unreadable {
        url: url.to_owned(),
        why: why.to_string(),
    }
}

/// `text` as a value of a URL's query, encoded as JavaScript's `encodeURIComponent` encodes it: everything but letters,
/// digits and `-_.!~*'()` as `%XX` of its UTF-8 bytes. The same requests as the SDK made, byte for byte
#[must_use]
pub fn query_value(text: &str) -> String {
    use fmt::Write;

    text.bytes().fold(String::with_capacity(text.len()), |mut out, b| {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }

        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_query_value_is_encoded_as_encode_uri_component() {
        assert_eq!(query_value("rue de rivoli"), "rue%20de%20rivoli");
        assert_eq!(
            query_value("12 rue de la Paix, Paris"),
            "12%20rue%20de%20la%20Paix%2C%20Paris"
        );
        assert_eq!(query_value("cathédrale"), "cath%C3%A9drale");
        assert_eq!(query_value("a-b_c.d!e~f*g'h(i)"), "a-b_c.d!e~f*g'h(i)");
        assert_eq!(query_value("a&b=c/d?e#f+g"), "a%26b%3Dc%2Fd%3Fe%23f%2Bg");
    }
}
