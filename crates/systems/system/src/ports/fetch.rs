//! The `Fetch` port: the bytes at a URL, through the browser's `fetch` (`web`), isard's own client natively
//! (`native`), or an application's.
//!
//! A request ends in one of three ways (the skill `report-an-error`): its body (`Ok(Some)`), nothing there
//! (`Ok(None)`: 204, 404, 410, a normal absence), or an error (`FetchError`). It is cancelled by dropping its future:
//! the browser then aborts it; natively a request runs on the thread that polls it, to its end.
//!
//! The body stays where the platform holds it (`Fetch::Body`: the browser's memory, a `Vec` natively) until Rust reads
//! it (`Body::into_bytes`): a body handed on to JavaScript as it is never crosses the WebAssembly memory.

use std::fmt;
use std::time::Duration;

/// Gets the bytes at a URL
pub trait Fetch {
    /// A response's body, where the platform holds it
    type Body: Body;

    /// The body of a GET of `request.url`; None when there is nothing there (204, 404, 410)
    ///
    /// # Errors
    ///
    /// An error status, no answer, past `request.timeout`, or a URL the page's rules refuse
    fn fetch(&self, request: &Request) -> impl Future<Output = Result<Option<Self::Body>, FetchError>>;
}

/// A response's body
pub trait Body {
    /// Its bytes in Rust's memory (copied there from the browser's)
    fn into_bytes(self) -> Vec<u8>;
}

impl Body for Vec<u8> {
    fn into_bytes(self) -> Vec<u8> {
        self
    }
}

/// A GET of a URL
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    /// What to get
    pub url: String,
    /// Before or after the other requests of the page (the browser's Fetch Priority; ignored natively)
    pub priority: Priority,
    /// How long it may take; none: as long as the platform waits
    pub timeout: Option<Timeout>,
}

impl Request {
    /// A GET of `url`, at the default priority, without a timeout of its own
    #[must_use]
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            priority: Priority::Auto,
            timeout: None,
        }
    }
}

/// The browser's Fetch Priority of a request. Besides ordering, an explicit one keeps Firefox from holding a fetch back
/// while another request of the page is pending (`network.http.throttle.enable`)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Priority {
    /// Before the others: a tile at the screen's center
    High,
    /// After the others
    Low,
    /// As the browser chooses
    #[default]
    Auto,
}

impl Priority {
    /// Its name in the Fetch standard (`"high"`, `"low"`, `"auto"`)
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Low => "low",
            Self::Auto => "auto",
        }
    }

    /// The priority of that name; `Auto` for any other
    #[must_use]
    pub fn from_name(name: &str) -> Self {
        match name {
            "high" => Self::High,
            "low" => Self::Low,
            _ => Self::Auto,
        }
    }
}

/// How long a request may take: past `answer` without its server answering, the connection is taken as hung; past
/// `body` from the start, its body is too slow. Either way the request fails (`FetchError::TimedOut`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timeout {
    /// Until the server answers
    pub answer: Duration,
    /// Until the whole body is in, from the start
    pub body: Duration,
}

/// Why a request failed
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchError {
    /// The server answered with an error status (neither a success nor 204, 404, 410)
    Status(u16),
    /// No answer: the connection failed, the server is unknown, CORS refused it
    Network(String),
    /// Past the request's `Timeout`
    TimedOut,
    /// The page's rules do not let a request go there (`setAllowedOrigins`), reported by them: never asked again
    Refused,
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Status(status) => write!(f, "HTTP {status}"),
            Self::Network(message) => write!(f, "no answer ({message})"),
            Self::TimedOut => f.write_str("timed out"),
            Self::Refused => f.write_str("outside the allowed origins (setAllowedOrigins)"),
        }
    }
}

impl std::error::Error for FetchError {}

/// Whether an answer of `status` has a body to read (a success), nothing (204, 404, 410: no content there), or is an
/// error. The implementations share it, so that a status means the same in the browser and natively
///
/// # Errors
///
/// Any other status (`FetchError::Status`)
pub fn has_body(status: u16) -> Result<bool, FetchError> {
    match status {
        204 | 404 | 410 => Ok(false),
        200..=299 => Ok(true),
        _ => Err(FetchError::Status(status)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_is_a_body_nothing_or_an_error() {
        assert_eq!(has_body(200), Ok(true));
        assert_eq!(has_body(206), Ok(true));
        assert_eq!(has_body(204), Ok(false));
        assert_eq!(has_body(404), Ok(false));
        assert_eq!(has_body(410), Ok(false));
        assert_eq!(has_body(500), Err(FetchError::Status(500)));
        assert_eq!(has_body(429), Err(FetchError::Status(429)));
    }

    #[test]
    fn a_priority_by_its_name() {
        for priority in [Priority::High, Priority::Low, Priority::Auto] {
            assert_eq!(Priority::from_name(priority.name()), priority);
        }
        assert_eq!(Priority::from_name("urgent"), Priority::Auto);
    }
}
