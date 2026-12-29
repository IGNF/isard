//! Requests asked again when they fail for a reason that may pass (`Retried`), whatever `Fetch` they go through.

use crate::{Clock, Fetch, FetchError, Request};
use std::time::Duration;

/// The requests of `fetch` asked again when they fail for a passing reason, `attempts` times in all: for a file nothing
/// asks for again later, as a style's sprites. A time-out is not asked again: it has already waited long
pub struct Retried<'a, F, C> {
    /// What the requests go through
    pub fetch: &'a F,
    /// What the pauses are waited on
    pub clock: C,
    /// How many times a request is made at most
    pub attempts: u32,
    /// The pause after the first failure; twice as long after the second, three times after the third…
    pub pause: Duration,
}

impl<F: Fetch, C: Clock> Fetch for Retried<'_, F, C> {
    type Body = F::Body;

    async fn fetch(&self, request: &Request) -> Result<Option<F::Body>, FetchError> {
        for attempt in 1..self.attempts {
            match self.fetch.fetch(request).await {
                Err(error) if may_pass(&error) => self.clock.sleep(self.pause * attempt).await,
                answer => return answer,
            }
        }

        self.fetch.fetch(request).await
    }
}

/// When a request that failed is worth asking again
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AskAgain {
    /// The same request gets the same answer: a request the server does not understand, a file that cannot be read
    Never,
    /// Later: the server refuses these credentials (401, 403), and the page may have renewed them since. Worth a word to
    /// the user
    Refused,
    /// Later, with fewer requests at once: the server asks for it (429, 503)
    Slower,
    /// Later
    Later,
}

/// When a request that failed with `error` is worth asking again: `may_pass`, or past its time or given up, which says
/// nothing of the next one
#[must_use]
pub const fn ask_again(error: &FetchError) -> AskAgain {
    if error.is_throttled() {
        AskAgain::Slower
    } else if matches!(error, FetchError::Status(401 | 403)) {
        AskAgain::Refused
    } else if may_pass(error) || matches!(error, FetchError::TimedOut | FetchError::Aborted) {
        AskAgain::Later
    } else {
        AskAgain::Never
    }
}

/// Whether the same request may succeed a moment later: no answer, a request the server gave up waiting for, too many
/// requests, the server's own failure. Not a refusal: the same request, with the same credentials, gets the same answer
/// (RFC 9110, 15.5: a 403 is not to be repeated with them, a 400 without a change)
#[must_use]
pub const fn may_pass(error: &FetchError) -> bool {
    matches!(error, FetchError::Network(_) | FetchError::Status(408 | 429 | 500..))
}

#[cfg(all(test, feature = "native"))]
mod tests {
    use super::*;
    use crate::native::block_on;
    use std::cell::RefCell;
    use std::collections::VecDeque;

    const PAUSE: Duration = Duration::from_millis(400);

    /// What a request got
    type Fetched = Result<Option<Vec<u8>>, FetchError>;

    /// Answers in turn, and the pauses between them
    #[derive(Default)]
    struct Script {
        answers: RefCell<VecDeque<Fetched>>,
        pauses: RefCell<Vec<Duration>>,
    }

    impl Fetch for Script {
        type Body = Vec<u8>;

        #[expect(clippy::unused_async_trait_impl, reason = "answered at once")]
        async fn fetch(&self, _: &Request) -> Fetched {
            self.answers.borrow_mut().pop_front().expect("one request too many")
        }
    }

    impl Clock for &Script {
        fn now(&self) -> f64 {
            0.0
        }

        async fn sleep(&self, duration: Duration) {
            self.pauses.borrow_mut().push(duration);
        }
    }

    /// What a request asked three times at most, answered in turn by `answers`, gets, how many answers are left and the
    /// pauses
    fn retried(answers: Vec<Fetched>) -> (Fetched, usize, Vec<Duration>) {
        let script = Script {
            answers: RefCell::new(answers.into()),
            ..Script::default()
        };
        let requests = Retried {
            fetch: &script,
            clock: &script,
            attempts: 3,
            pause: PAUSE,
        };
        let fetched = block_on(requests.fetch(&Request::new("https://s/sprite.json".to_owned())));

        (fetched, script.answers.borrow().len(), script.pauses.take())
    }

    #[test]
    fn a_request_without_an_answer_is_asked_again_after_a_pause_three_times_in_all() {
        let reset = || Err(FetchError::Network("reset".to_owned()));

        assert_eq!(
            retried(vec![reset(), Err(FetchError::Status(503)), Ok(Some(vec![1]))]),
            (Ok(Some(vec![1])), 0, vec![PAUSE, PAUSE * 2])
        );
        assert_eq!(
            retried(vec![reset(), reset(), reset(), Ok(None)]),
            (reset(), 1, vec![PAUSE, PAUSE * 2])
        );
    }

    #[test]
    fn a_request_the_server_gave_up_waiting_for_or_has_too_many_of_is_asked_again() {
        for status in [408, 429] {
            assert_eq!(
                retried(vec![Err(FetchError::Status(status)), Ok(Some(vec![1]))]),
                (Ok(Some(vec![1])), 0, vec![PAUSE]),
                "{status}"
            );
        }
    }

    #[test]
    fn an_unreadable_file_is_never_asked_again_a_refusal_later_and_a_busy_server_is_asked_less() {
        let of_status = |status| ask_again(&FetchError::Status(status));

        assert_eq!(of_status(400), AskAgain::Never);
        assert_eq!((of_status(401), of_status(403)), (AskAgain::Refused, AskAgain::Refused));
        assert_eq!((of_status(429), of_status(503)), (AskAgain::Slower, AskAgain::Slower));
        assert_eq!((of_status(408), of_status(500)), (AskAgain::Later, AskAgain::Later));
        assert_eq!(ask_again(&FetchError::TimedOut), AskAgain::Later);
        assert_eq!(
            ask_again(&FetchError::Unreadable("no TIFF".to_owned())),
            AskAgain::Never
        );
    }

    #[test]
    fn a_file_the_server_does_not_have_or_refuses_is_asked_once() {
        for answer in [
            Ok(None),
            Err(FetchError::Status(401)),
            Err(FetchError::Status(403)),
            Err(FetchError::TimedOut),
        ] {
            assert_eq!(retried(vec![answer.clone(), Ok(None)]), (answer, 1, Vec::new()));
        }
    }
}
