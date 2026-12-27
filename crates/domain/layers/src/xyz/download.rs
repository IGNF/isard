//! A tile's bytes, downloaded through the `Fetch` port (`isard-system`): the browser's in the workers,
//! isard's own client natively, the module never knowing which (`download`); or read from its file when its URL names
//! a tile of a `PMTiles` archive or an `MBTiles` file (`archive`), both in one natively (`download_or_read`). The page
//! keeps them in two modules: the vector tiles module downloads, the archives module reads files, loaded with the
//! first of them, so that a map without one never loads their reader. A tile's request is given up when its server hangs or
//! its body crawls, and an error status is asked again twice before the tile fails. The tiles' own backoff (the next
//! request of a tile that failed) is `graphic-engine::streaming`'s, per node of the tree of the tiles. These quick
//! retries stay while the worker's cache of decoded tiles, which every job of the worker reads through, is shared with
//! the jobs not on the tree yet (labels, trees, extrusions).

use super::archive::{self, ArchivedTile};
use isard_system::retry::may_pass;
use isard_system::{Clock, Fetch, FetchError, IntoBytes, Priority, Request, Timeout};
use std::time::Duration;

/// Longest wait for a tile's server to answer: past it the connection is taken as hung, the request fails and the
/// tile is asked again, rather than every view of it waiting on it
pub const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);
/// Longest a tile's body may take from the start: a slow link (a mobile network) brings it slowly, not never; given
/// up before it, it would be asked again and again
pub const BODY_TIMEOUT: Duration = Duration::from_secs(120);
/// Requests of a tile its server answers with an error status, before the tile fails
pub const ATTEMPTS: u32 = 3;
/// The pause before the second request of a tile; before the third, twice that
pub const RETRY_PAUSE: Duration = Duration::from_millis(400);

/// The bytes of the tile at `url`: read from its file, decompressed, its bytes in the module's memory, for a tile of a
/// file (`pmtiles://<file>/{z}/{x}/{y}`, `mbtiles://…`, `archive::tile`), else downloaded (`download`)
///
/// # Errors
///
/// As `download`'s, or a file that could not be read
pub async fn download_or_read<F: Fetch<Body: IntoBytes + for<'a> From<&'a [u8]>>>(
    fetch: &F,
    clock: &impl Clock,
    url: &str,
    priority: Priority,
) -> Result<Option<F::Body>, FetchError> {
    let Some(tile) = ArchivedTile::of_url(url) else {
        return download(fetch, clock, url, priority).await;
    };
    let bytes = archive::tile(fetch, &tile, priority)
        .await
        .map_err(FetchError::Unreadable)?;

    Ok(bytes.map(|bytes| F::Body::from(&bytes[..])))
}

/// The bytes of the tile at `url`, `priority` its place among the page's requests; None when there is no tile there
/// (204, 404, 410), or the page's rules refuse the URL (`setAllowedOrigins`: reported by them, never asked again). An
/// error status that may pass (`may_pass`) is asked again after `RETRY_PAUSE`, then twice as long, `ATTEMPTS` requests
/// in all
///
/// # Errors
///
/// The last error status, no answer, past the timeouts, aborted by the caller
pub async fn download<F: Fetch>(
    fetch: &F,
    clock: &impl Clock,
    url: &str,
    priority: Priority,
) -> Result<Option<F::Body>, FetchError> {
    let request = request(url, priority);
    let mut attempt = 1;

    loop {
        match fetch.fetch(&request).await {
            Err(FetchError::Refused) => return Ok(None),
            // No answer fails at once: it is the tiles' own backoff that asks again
            Err(error @ FetchError::Status(_)) if attempt < ATTEMPTS && may_pass(&error) => {
                clock.sleep(RETRY_PAUSE * attempt).await;
                attempt += 1;
            }
            answer => return answer,
        }
    }
}

/// A tile's request, with the tiles' timeouts
fn request(url: &str, priority: Priority) -> Request {
    Request {
        url: url.to_owned(),
        priority,
        timeout: Some(Timeout {
            answer: ANSWER_TIMEOUT,
            body: BODY_TIMEOUT,
        }),
        range: None,
        reload: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::task::{Context, Poll, Waker};

    /// What a request got
    type Fetched = Result<Option<Vec<u8>>, FetchError>;

    /// Answers in turn, recording the requests
    struct Answers(RefCell<Vec<Fetched>>, RefCell<Vec<Request>>);

    impl Fetch for Answers {
        type Body = Vec<u8>;

        #[expect(clippy::unused_async_trait_impl, reason = "answered at once")]
        async fn fetch(&self, request: &Request) -> Fetched {
            self.1.borrow_mut().push(request.clone());
            self.0.borrow_mut().remove(0)
        }
    }

    /// Records the pauses, without waiting
    #[derive(Default)]
    struct Pauses(RefCell<Vec<Duration>>);

    impl Clock for Pauses {
        fn now(&self) -> f64 {
            0.0
        }

        async fn sleep(&self, duration: Duration) {
            self.0.borrow_mut().push(duration);
        }
    }

    /// The download of a tile answered in turn by `answers`: its result, its requests, its pauses
    fn downloaded(answers: Vec<Fetched>) -> (Fetched, Vec<Request>, Vec<Duration>) {
        let (fetch, clock) = (Answers(RefCell::new(answers), RefCell::default()), Pauses::default());
        // Nothing waits: done at the first poll
        let Poll::Ready(result) = std::pin::pin!(download(&fetch, &clock, "https://t/1/0/0.pbf", Priority::High))
            .poll(&mut Context::from_waker(Waker::noop()))
        else {
            panic!("a download that waits on nothing is done at once");
        };

        (result, fetch.1.take(), clock.0.take())
    }

    #[test]
    fn a_tile_is_its_bytes_with_its_priority_and_timeouts() {
        let (result, requests, pauses) = downloaded(vec![Ok(Some(vec![1, 2, 3]))]);

        assert_eq!(result, Ok(Some(vec![1, 2, 3])));
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].priority, Priority::High);
        assert_eq!(
            requests[0].timeout.map(|t| (t.answer, t.body)),
            Some((ANSWER_TIMEOUT, BODY_TIMEOUT))
        );
        assert_eq!(pauses, []);
    }

    #[test]
    fn an_error_status_is_asked_again_twice_after_400_then_800_ms() {
        let (result, requests, pauses) = downloaded(vec![
            Err(FetchError::Status(503)),
            Err(FetchError::Status(500)),
            Ok(Some(vec![7])),
        ]);

        assert_eq!(result, Ok(Some(vec![7])));
        assert_eq!(requests.len(), 3);
        assert_eq!(pauses, [Duration::from_millis(400), Duration::from_millis(800)]);

        let (result, requests, _) = downloaded(vec![Err(FetchError::Status(500)); 3]);

        assert_eq!(result, Err(FetchError::Status(500)));
        assert_eq!(requests.len(), 3);
    }

    #[test]
    fn a_status_that_will_not_pass_fails_at_once() {
        for status in [400, 401, 403] {
            let (result, requests, _) = downloaded(vec![Err(FetchError::Status(status)); 3]);

            assert_eq!((result, requests.len()), (Err(FetchError::Status(status)), 1));
        }
    }

    #[test]
    fn no_answer_or_a_timeout_fails_at_once_and_a_refusal_is_no_tile() {
        let (result, requests, _) = downloaded(vec![Err(FetchError::TimedOut)]);

        assert_eq!((result, requests.len()), (Err(FetchError::TimedOut), 1));

        let (result, _, _) = downloaded(vec![Err(FetchError::Network("reset".into()))]);

        assert_eq!(result, Err(FetchError::Network("reset".into())));
        assert_eq!(downloaded(vec![Err(FetchError::Refused)]).0, Ok(None));
        assert_eq!(downloaded(vec![Ok(None)]).0, Ok(None));

        let (result, requests, _) = downloaded(vec![Err(FetchError::Aborted)]);

        assert_eq!((result, requests.len()), (Err(FetchError::Aborted), 1));
    }
}
