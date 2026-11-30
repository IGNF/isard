//! A vector tile's bytes, downloaded through the `Fetch` port (`isard-system`): the browser's in the basemap workers,
//! isard's own client natively, the module never knowing which. A tile's request is given up when its server hangs or
//! its body crawls, and an error status is asked again twice before the tile fails. The tiles' own backoff (the next
//! request of a tile that failed) is the page's, and goes to `graphic-engine::streaming` with the tree of the tiles.

use isard_system::{Clock, Fetch, FetchError, Priority, Request, Timeout};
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

/// The bytes of the vector tile at `url`, `priority` its place among the page's requests; None when there is no tile
/// there (204, 404, 410), or the page's rules refuse the URL (`setAllowedOrigins`: reported by them, never asked
/// again). An error status is asked again after `RETRY_PAUSE`, then twice as long, `ATTEMPTS` requests in all
///
/// # Errors
///
/// The last error status, no answer, past the timeouts, or aborted by the caller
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
            Err(FetchError::Status(_)) if attempt < ATTEMPTS => {
                clock.sleep(RETRY_PAUSE * attempt).await;
                attempt += 1;
            }
            answer => return answer,
        }
    }
}

/// The bytes of an image of the style's raster sources at `url` (drawn under its vectors in a tile's image), with the
/// tiles' timeouts, asked once, kept as the platform decodes it (`Request::image`: a `Blob` in the browser); None when
/// there is none there or the page's rules refuse the URL
///
/// # Errors
///
/// An error status, no answer, or past the timeouts
pub async fn download_image<F: Fetch>(fetch: &F, url: &str, priority: Priority) -> Result<Option<F::Body>, FetchError> {
    let request = Request {
        image: true,
        ..request(url, priority)
    };

    match fetch.fetch(&request).await {
        Err(FetchError::Refused) => Ok(None),
        answer => answer,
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
        image: false,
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

    #[test]
    fn an_image_is_asked_once_as_an_image_with_the_tiles_timeouts() {
        let fetch = Answers(
            RefCell::new(vec![Err(FetchError::Status(503)), Ok(Some(vec![1]))]),
            RefCell::default(),
        );
        let Poll::Ready(result) = std::pin::pin!(download_image(&fetch, "https://t/a.png", Priority::Low))
            .poll(&mut Context::from_waker(Waker::noop()))
        else {
            panic!("a download that waits on nothing is done at once");
        };
        let requests = fetch.1.take();

        assert_eq!(result, Err(FetchError::Status(503)));
        assert_eq!(requests.len(), 1);
        assert!(requests[0].image);
        assert_eq!(requests[0].priority, Priority::Low);
        assert!(requests[0].timeout.is_some());
    }
}
