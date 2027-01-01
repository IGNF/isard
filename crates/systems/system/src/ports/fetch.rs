//! The `Fetch` port: the bytes at a URL, through the browser's `fetch` (`web`), isard's own client natively
//! (`native`), or an application's.
//!
//! A request ends in one of three ways (the skill `report-an-error`): its body (`Ok(Some)`), nothing there
//! (`Ok(None)`: 204, 404, 410, a normal absence), or an error (`FetchError`). In the browser it is cancelled by its
//! caller's `AbortSignal` (`web::Browser::new`) or by dropping its future (`FetchError::Aborted`); natively a request
//! runs on the thread that polls it, to its end.
//!
//! The body stays where the platform holds it (`Fetch::Body`: the browser's `Uint8Array`, a `Vec` natively):
//! a body handed on to JavaScript as it is never crosses the WebAssembly memory.

use std::fmt;
use std::ops::Range;
use std::time::Duration;

/// Gets the bytes at a URL
pub trait Fetch {
    /// A response's body, where the platform holds it
    type Body;

    /// The body of a GET of `request.url`; None when there is nothing there (204, 404, 410)
    ///
    /// # Errors
    ///
    /// An error status, no answer, past `request.timeout`, a URL the page's rules refuse, or cancelled
    fn fetch(&self, request: &Request) -> impl Future<Output = Result<Option<Self::Body>, FetchError>>;
}

/// A body read into the module's memory, for a document read here rather than handed on (a style, a TileJSON)
pub trait IntoBytes {
    /// Its bytes
    fn into_bytes(self) -> Vec<u8>;
}

impl IntoBytes for Vec<u8> {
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
    /// Those bytes of the body only (an HTTP range request: a tile archive read in place); none: the whole body. A
    /// server that ignores ranges answers with the whole body, which the caller cuts
    pub range: Option<Range<u64>>,
    /// Past the HTTP cache, which may hold a bad answer of an earlier attempt (the browser's `cache: 'reload'`); the
    /// new answer is kept in its place
    pub reload: bool,
}

impl Request {
    /// A GET of `url`, at the default priority, without a timeout of its own
    #[must_use]
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            priority: Priority::Auto,
            timeout: None,
            range: None,
            reload: false,
        }
    }
}

/// The `Range` header asking for the bytes of `range`, whose last one it names; one byte at least
#[must_use]
pub fn range_header(range: &Range<u64>) -> String {
    let last = range.end.saturating_sub(1).max(range.start);

    format!("bytes={}-{last}", range.start)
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
}

/// A server silent this long before its answer is a network error, for the requests without a `Timeout` of their own:
/// the native client's (in the middle of a body too), and those the page makes itself (`ANSWER_TIMEOUT_MS`,
/// `packages/typescript/src/util/fetch.ts`, which has no module to ask it from before the first one is there). Also the
/// `answer` of a style's files. A slow service has the time to work an answer out
pub const SILENCE: Duration = Duration::from_secs(30);

/// How long a request may take: past `answer` without its server answering (the connection, the request sent, the
/// answer's head), the connection is taken as hung; past `body` from the start, its body is too slow. Either way the
/// request fails (`FetchError::TimedOut`)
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
    /// Cancelled by its caller (the job that asked for it aborted, the module started again)
    Aborted,
    /// The answer came but its reader could not read it (a tile archive's header or directory), with why
    Unreadable(String),
}

impl FetchError {
    /// Whether the server asked for fewer requests (429 Too Many Requests, 503 Service Unavailable): asked again
    /// later, the requests slowed down
    #[must_use]
    pub const fn is_throttled(&self) -> bool {
        matches!(self, Self::Status(429 | 503))
    }
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Status(status) => write!(f, "HTTP {status}"),
            Self::Network(message) => write!(f, "no answer ({message})"),
            Self::TimedOut => f.write_str("timed out"),
            Self::Refused => f.write_str("outside the allowed origins (setAllowedOrigins)"),
            Self::Aborted => f.write_str("aborted"),
            Self::Unreadable(why) => write!(f, "unreadable ({why})"),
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

/// A whole HTTP answer, its status not sorted: for a client that sorts it itself (`native::local::LocalNetwork`, which
/// reads a range's 206 and a 429's `Retry-After`)
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    /// Its HTTP status
    pub status: u16,
    /// Its body
    pub body: Vec<u8>,
    /// Seconds to wait before asking again (`Retry-After`), when the server says
    pub retry_after: Option<f64>,
}

impl Answer {
    /// An answer of `status` and `body`, no `Retry-After`
    #[must_use]
    pub const fn new(status: u16, body: Vec<u8>) -> Self {
        Self {
            status,
            body,
            retry_after: None,
        }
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
        assert!(FetchError::Status(429).is_throttled() && FetchError::Status(503).is_throttled());
        assert!(!FetchError::Status(500).is_throttled());
    }
}
