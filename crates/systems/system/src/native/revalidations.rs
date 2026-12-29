//! The stale answers already given (`Freshness::StaleWhileRevalidate`), asked again on threads of their own.

use super::{Client, Get, console, has_failed, locked};
use crate::ports::fetch::Timeout;
use crate::url::origin;
use std::collections::{HashSet, VecDeque};
use std::ops::Range;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Threads asking again for the stale answers already given: few, so that they leave the connections to the tiles
/// the map waits for
const THREADS: usize = 4;

/// The time a server has for one of them: a thread is not held by a server that sends a byte now and then
const TIMEOUT: Timeout = Timeout {
    answer: Duration::from_secs(30),
    body: Duration::from_mins(2),
};

/// The stale answers to ask again. Dropped, those waiting are not asked: its threads end with the request each is
/// making, two minutes at most
#[derive(Default)]
pub struct Revalidations(Arc<Mutex<Queue>>);

/// What waits, and the threads asking
#[derive(Default)]
struct Queue {
    /// The URLs, and the range of each
    waiting: VecDeque<(String, Option<Range<u64>>)>,
    /// The keys of those waiting or being asked: an answer given many times is asked again once
    keys: HashSet<String>,
    threads: usize,
}

impl Revalidations {
    /// Has a thread of `client` ask again for an answer, unless one already does
    pub fn add(&self, client: &Arc<Client>, get: Get<'_>) {
        let mut queue = locked(&self.0);

        if !queue.keys.insert(get.key().into_owned()) {
            return;
        }

        queue.waiting.push_back((get.url.to_owned(), get.range.cloned()));

        if queue.threads == THREADS {
            return;
        }

        queue.threads += 1;
        drop(queue);

        let (client, queue) = (client.clone(), self.0.clone());
        let started = std::thread::Builder::new()
            .name("isard revalidation".to_owned())
            .spawn(move || ask_waiting(&client, &queue));

        if let Err(error) = started {
            locked(&self.0).threads -= 1;
            console::warn(&format!("isard: no thread to ask again for stale answers: {error}"));
        }
    }
}

impl Drop for Revalidations {
    fn drop(&mut self) {
        locked(&self.0).waiting.clear();
    }
}

impl Queue {
    /// The next to ask; None ends the thread that wanted it
    fn next(&mut self) -> Option<(String, Option<Range<u64>>)> {
        let next = self.waiting.pop_front();

        if next.is_none() {
            self.threads -= 1;
        }

        next
    }

    /// Lets go of those waiting for the server of `url`, which has just failed: asked again once given again
    fn give_up(&mut self, url: &str) {
        let Self { waiting, keys, .. } = self;

        waiting.retain(|(waiting, range)| {
            let kept = origin(waiting) != origin(url);

            if !kept {
                keys.remove(&*Get::new(waiting, range.as_ref()).key());
            }

            kept
        });
    }
}

/// Asks again for the answers of `queue`, until none waits
fn ask_waiting(client: &Client, queue: &Mutex<Queue>) {
    // Not the condition of the loop, which would hold the lock through its body
    let next = || locked(queue).next();

    while let Some((url, range)) = next() {
        let get = Get::new(&url, range.as_ref());
        // A failure leaves the entry as it is
        let failed = client
            .kept(get)
            .is_some_and(|mut kept| has_failed(&client.ask(get, Some(&mut kept), Some(TIMEOUT))));
        let mut queue = locked(queue);

        queue.keys.remove(&*get.key());

        if failed {
            queue.give_up(&url);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Revalidations whose threads are all busy, so that what is added waits
    fn waiting_for(urls: &[&str]) -> Revalidations {
        let revalidations = Revalidations::default();
        let client = Arc::new(Client::new("isard-test", None));

        locked(&revalidations.0).threads = THREADS;

        for url in urls {
            revalidations.add(&client, Get::new(url, None));
        }

        revalidations
    }

    #[test]
    fn once_the_network_is_gone_nothing_more_is_asked() {
        let revalidations = waiting_for(&["https://a.org/1", "https://a.org/2"]);
        let queue = revalidations.0.clone();

        assert_eq!(locked(&queue).waiting.len(), 2);
        drop(revalidations);
        assert_eq!(locked(&queue).next(), None);
    }

    #[test]
    fn a_failure_lets_go_of_what_waits_for_the_same_server() {
        let revalidations = waiting_for(&[
            "https://a.org/1",
            "https://b.org/1",
            "https://a.org/2",
            "https://a.org/2",
        ]);
        let mut queue = locked(&revalidations.0);

        queue.give_up("https://a.org/3?key=1");

        assert_eq!(queue.waiting, [("https://b.org/1".to_owned(), None)]);
        assert_eq!(queue.keys, HashSet::from(["https://b.org/1".to_owned()]));
    }
}
