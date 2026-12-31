//! Values made once and kept (`Kept`): a file's head, the grid of a COG, a decoded source image, a relief's tile its
//! finer ones are cut from. Whoever asks for a value being made waits for it rather than making it again. Every value
//! several tiles share goes through here, so that all follow the same rule when one fails (`Failure`). Making a value
//! is given up by the request's own timeouts (`isard_system::Timeout`, `super::host::with_timeouts`) and with the tile
//! that makes it, one waiting then making it in its turn; never by the timeouts of a tile that waits for it.

use super::host::FetchFailure;
use isard_system::FetchError;
use std::cell::RefCell;
use std::rc::Rc;
use std::task::{Poll, Waker};

/// What becomes of a value that could not be made
pub trait Failure: Clone {
    /// Whether whoever asks next would fail alike: the failure is kept as a value is
    fn is_final(&self) -> bool;

    /// Whether it says nothing of the value itself, only that its maker gave up (its tile left the view): the next that
    /// waits makes the value. Any other failure is that of all those waiting, who do not each ask a server in trouble
    fn is_its_makers(&self) -> bool;
}

impl Failure for FetchFailure {
    fn is_final(&self) -> bool {
        matches!(self, Self::Missing | Self::Final(_))
    }

    fn is_its_makers(&self) -> bool {
        false
    }
}

impl Failure for FetchError {
    /// The file came and cannot be read. A refusal is not kept: these values outlive the layers, and the application
    /// may have changed its headers since
    fn is_final(&self) -> bool {
        matches!(self, Self::Unreadable(_))
    }

    fn is_its_makers(&self) -> bool {
        matches!(self, Self::Aborted)
    }
}

/// The readers of archives fail with a sentence, which does not say whether the request was given up
impl Failure for String {
    fn is_final(&self) -> bool {
        false
    }

    fn is_its_makers(&self) -> bool {
        true
    }
}

/// Values by key, each made once, the least recently used let go past their greatest number
pub struct Kept<K, V, E> {
    /// The most recently asked for last
    entries: RefCell<Vec<(K, Entry<V, E>)>>,
    most: usize,
}

/// A single value made once
pub type Once<V, E> = Kept<(), V, E>;

#[derive(Clone)]
enum Entry<V, E> {
    Made(Result<V, E>),
    Making(Rc<RefCell<Making<V, E>>>),
}

/// A value being made: who waits for it, then how it ended
enum Making<V, E> {
    Waited(Vec<Waker>),
    Ended(Result<V, E>),
    /// Its maker gave up, or was dropped
    GivenUp,
}

impl<V: Clone, E: Failure> Default for Once<V, E> {
    fn default() -> Self {
        Self::new(1)
    }
}

impl<V: Clone, E: Failure> Once<V, E> {
    /// The value, made by `make` unless it is made or being made (`get`)
    ///
    /// # Errors
    ///
    /// `make`'s
    pub async fn get_or_load(&self, make: impl Future<Output = Result<V, E>>) -> Result<V, E> {
        self.get((), make).await
    }
}

impl<K: PartialEq + Clone, V: Clone, E: Failure> Kept<K, V, E> {
    /// None yet, `most` kept
    #[must_use]
    pub const fn new(most: usize) -> Self {
        Self {
            entries: RefCell::new(Vec::new()),
            most,
        }
    }

    /// The value of `key`, made by `load` unless it is made, or being made: waited for then
    ///
    /// # Errors
    ///
    /// What `load` fails with, or what the maker waited for failed with
    pub async fn get(&self, key: K, load: impl Future<Output = Result<V, E>>) -> Result<V, E> {
        let making = loop {
            match self.entry(&key) {
                Some(Entry::Made(value)) => return value,
                Some(Entry::Making(making)) => {
                    if let Some(ended) = ended(&making).await {
                        return ended;
                    }
                }
                None => break self.start(key.clone()),
            }
        };
        // On drop, those waiting are woken however this ends
        let mut maker = Maker {
            kept: self,
            key,
            making,
            made: None,
        };
        let value = load.await;

        maker.made = Some(value.clone());

        value
    }

    /// What there is of `key`, asked for last from now on
    fn entry(&self, key: &K) -> Option<Entry<V, E>> {
        let mut entries = self.entries.borrow_mut();
        let at = entries.iter().rposition(|(kept, _)| kept == key)?;
        let entry = entries.remove(at);
        let found = entry.1.clone();

        entries.push(entry);

        Some(found)
    }

    fn start(&self, key: K) -> Rc<RefCell<Making<V, E>>> {
        let making = Rc::new(RefCell::new(Making::Waited(Vec::new())));

        self.entries.borrow_mut().push((key, Entry::Making(making.clone())));

        making
    }
}

/// Waits until the value is no longer being made: how it ended, none when its maker gave up
async fn ended<V: Clone, E: Failure>(making: &RefCell<Making<V, E>>) -> Option<Result<V, E>> {
    std::future::poll_fn(|context| match &mut *making.borrow_mut() {
        Making::Waited(waiting) => {
            waiting.push(context.waker().clone());
            Poll::Pending
        }
        Making::Ended(ended) => Poll::Ready(Some(ended.clone())),
        Making::GivenUp => Poll::Ready(None),
    })
    .await
}

/// Who makes a value: on drop, the value (or a final failure) is kept, else forgotten, and those waiting are woken
struct Maker<'a, K: PartialEq + Clone, V: Clone, E: Failure> {
    kept: &'a Kept<K, V, E>,
    key: K,
    making: Rc<RefCell<Making<V, E>>>,
    made: Option<Result<V, E>>,
}

impl<K: PartialEq + Clone, V: Clone, E: Failure> Drop for Maker<'_, K, V, E> {
    fn drop(&mut self) {
        let made = self.made.take();
        let mut entries = self.kept.entries.borrow_mut();

        if let Some(at) = entries.iter().position(|(key, _)| *key == self.key) {
            match &made {
                Some(made) if made.as_ref().err().is_none_or(Failure::is_final) => {
                    entries[at].1 = Entry::Made(made.clone());
                }
                _ => {
                    entries.remove(at);
                }
            }
        }

        // Never one being made: another would start making it again
        while entries.len() > self.kept.most
            && let Some(oldest) = entries.iter().position(|(_, entry)| matches!(entry, Entry::Made(_)))
        {
            entries.remove(oldest);
        }
        drop(entries);

        let end = match made {
            Some(Err(error)) if error.is_its_makers() => Making::GivenUp,
            Some(made) => Making::Ended(made),
            None => Making::GivenUp,
        };

        if let Making::Waited(waiting) = self.making.replace(end) {
            waiting.into_iter().for_each(Waker::wake);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::pin::pin;
    use std::task::Context;

    /// Polls once
    fn poll<T>(future: std::pin::Pin<&mut impl Future<Output = T>>) -> Poll<T> {
        future.poll(&mut Context::from_waker(Waker::noop()))
    }

    /// A value made at the second poll, counted
    async fn made(count: &Cell<u32>, value: Result<u32, FetchFailure>) -> Result<u32, FetchFailure> {
        let mut polled = false;

        count.set(count.get() + 1);
        std::future::poll_fn(|_| {
            if polled {
                return Poll::Ready(());
            }
            polled = true;
            Poll::Pending
        })
        .await;

        value
    }

    #[test]
    fn those_waiting_share_one_making_and_its_failure() {
        for (value, makings) in [
            (Ok(7), 1),
            (Err(FetchFailure::Final("no TIFF".into())), 1),
            (Err(FetchFailure::Transient), 2),
        ] {
            let kept = Kept::new(4);
            let count = Cell::new(0);
            let mut first = pin!(kept.get("a", made(&count, value.clone())));
            let mut second = pin!(kept.get("a", made(&count, value.clone())));

            assert!(poll(first.as_mut()).is_pending() && poll(second.as_mut()).is_pending());
            assert_eq!(poll(first), Poll::Ready(value.clone()));
            assert_eq!(poll(second), Poll::Ready(value.clone()));
            assert_eq!(count.get(), 1);

            // Asked for again: kept, unless it failed for a passing reason
            let mut third = pin!(kept.get("a", made(&count, value)));

            while poll(third.as_mut()).is_pending() {}
            assert_eq!(count.get(), makings);
        }
    }

    #[test]
    fn a_value_whose_maker_is_dropped_is_made_by_the_next_that_waits() {
        let kept = Kept::new(4);
        let count = Cell::new(0);
        let mut second = pin!(kept.get("a", made(&count, Ok(7))));

        {
            let mut first = pin!(kept.get("a", made(&count, Ok(3))));

            assert!(poll(first.as_mut()).is_pending() && poll(second.as_mut()).is_pending());
        }
        assert!(poll(second.as_mut()).is_pending());
        assert_eq!(poll(second), Poll::Ready(Ok(7)));
    }

    #[test]
    fn a_failure_of_the_maker_alone_is_not_that_of_those_waiting() {
        let kept: Once<u32, FetchError> = Once::default();
        let mut polled = false;
        let mut first = pin!(kept.get_or_load(std::future::poll_fn(|_| {
            if polled {
                return Poll::Ready(Err(FetchError::Aborted));
            }
            polled = true;
            Poll::Pending
        })));
        let mut second = pin!(kept.get_or_load(std::future::ready(Ok(7))));

        assert!(poll(first.as_mut()).is_pending() && poll(second.as_mut()).is_pending());
        assert_eq!(poll(first), Poll::Ready(Err(FetchError::Aborted)));
        assert_eq!(poll(second), Poll::Ready(Ok(7)));
    }

    #[test]
    fn the_least_recently_used_is_let_go() {
        let kept: Kept<u32, u32, FetchFailure> = Kept::new(2);
        let count = Cell::new(0);
        let ask = |key: u32| {
            let mut asked = pin!(kept.get(key, made(&count, Ok(key))));

            while poll(asked.as_mut()).is_pending() {}
        };

        // 1 used again before 3 comes: 2 let go
        [1, 2, 1, 3, 1].into_iter().for_each(ask);
        assert_eq!(count.get(), 3);
        ask(2);
        assert_eq!(count.get(), 4);
    }
}
