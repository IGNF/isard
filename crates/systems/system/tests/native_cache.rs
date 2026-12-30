//! The native network's cache against HTTP caching (RFC 9111, and RFC 5861 for `stale-while-revalidate`), with a local
//! server that says what it was asked. No test waits for an answer to age: the server says how old it is (`Age`).

#![cfg(feature = "native")]

use isard_system::native::Network;
use isard_system::native::cache::{DiskCache, MemoryCache};
use isard_system::{Answer, Cache, Request};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A request the server received: its headers, their names in lower case
type Asked = HashMap<String, String>;

/// What the server answers: its status, its headers (a line each), its body
type Said = (u16, &'static str, &'static str);

/// In the place of an answer: the server takes the request and says nothing, its connection left open
const SILENCE: Said = (0, "", "");

/// A server on a free local port, which stops answering once its last answer is given
struct Server {
    url: String,
    asked: Arc<Mutex<Vec<Asked>>>,
}

impl Server {
    /// A server giving `answers` in turn, one per request
    fn new(answers: &'static [Said]) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a local port");
        let url = format!("http://{}/tile", listener.local_addr().expect("its address"));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let received = asked.clone();

        std::thread::spawn(move || {
            let mut silent = Vec::new();

            for ((status, headers, body), stream) in answers.iter().zip(listener.incoming()) {
                let mut stream = stream.expect("a connection");
                let request = BufReader::new(&stream)
                    .lines()
                    .map(|line| line.expect("a line of the request"))
                    .take_while(|line| !line.is_empty())
                    .filter_map(|line| {
                        line.split_once(": ")
                            .map(|(name, value)| (name.to_lowercase(), value.to_owned()))
                    })
                    .collect();

                received.lock().expect("the requests").push(request);

                if *status == SILENCE.0 {
                    silent.push(stream);
                    continue;
                }

                write!(
                    stream,
                    "HTTP/1.1 {status} Status\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .expect("the answer sent");
            }
        });

        Self { url, asked }
    }

    fn requests(&self) -> usize {
        self.asked.lock().expect("the requests").len()
    }

    /// A header of the last request
    fn last_asked(&self, header: &str) -> Option<String> {
        self.asked.lock().expect("the requests").last()?.get(header).cloned()
    }
}

/// A folder of its own for a test, deleted with it
struct TestFolder(PathBuf);

impl TestFolder {
    fn new(test: &str) -> Self {
        Self(std::env::temp_dir().join(format!("isard-http-cache-{test}-{}", std::process::id())))
    }
}

impl Drop for TestFolder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).expect("the test's folder deleted");
    }
}

/// A client of its own memory
fn in_memory() -> Network {
    Network::new("isard-test", None)
}

/// The body of the answer to a GET of `url`
fn body(network: &Network, url: &str) -> Option<String> {
    network
        .answer(url, None, false)
        .map(|answer| String::from_utf8(answer.body).expect("a text"))
}

/// Waits for what another thread does, 10 s at most
fn wait_until(done: impl Fn() -> bool) {
    let start = Instant::now();

    while !done() {
        assert!(start.elapsed() < Duration::from_secs(10), "never done");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Which answers are given again without asking the server (RFC 9111, 3 and 4.2)
#[test]
fn an_answer_is_given_again_when_its_headers_allow_it() {
    const SECOND: Said = (200, "", "second");

    let cases: [(&[Said], &str); 9] = [
        (&[(200, "Cache-Control: max-age=60\r\n", "first"), SECOND], "first"),
        (&[(200, "", "first"), SECOND], "first"),
        (&[(200, "Vary: Accept-Encoding\r\n", "first"), SECOND], "first"),
        (&[(200, "Cache-Control: no-store\r\n", "first"), SECOND], "second"),
        (&[(200, "Cache-Control: no-cache\r\n", "first"), SECOND], "second"),
        (&[(200, "Cache-Control: max-age=0\r\n", "first"), SECOND], "second"),
        (&[(200, "Expires: 0\r\n", "first"), SECOND], "second"),
        (&[(200, "Vary: *\r\n", "first"), SECOND], "second"),
        (&[(500, "Cache-Control: max-age=60\r\n", "first"), SECOND], "second"),
    ];

    for (answers, expected) in cases {
        let server = Server::new(answers);
        let network = in_memory();

        assert_eq!(body(&network, &server.url).as_deref(), Some("first"));
        assert_eq!(body(&network, &server.url).as_deref(), Some(expected), "{answers:?}");
    }
}

/// RFC 9111, 4.3: a stale answer is confirmed by its validators, or replaced
#[test]
fn an_expired_answer_is_confirmed_by_a_304_or_replaced() {
    let server = Server::new(&[
        (
            200,
            "Cache-Control: max-age=0\r\nETag: \"1\"\r\nLast-Modified: Sun, 06 Nov 1994 08:49:37 GMT\r\n",
            "first",
        ),
        (304, "ETag: \"1\"\r\n", ""),
        (200, "Cache-Control: max-age=60\r\nETag: \"2\"\r\n", "second"),
    ]);
    let network = in_memory();

    assert_eq!(body(&network, &server.url).as_deref(), Some("first"));
    assert_eq!(server.last_asked("if-none-match"), None);
    assert_eq!(
        network.answer(&server.url, None, false),
        Some(Answer::new(200, b"first".to_vec())),
        "a 304 is given as the answer it confirms"
    );
    assert_eq!(server.last_asked("if-none-match").as_deref(), Some("\"1\""));
    assert_eq!(
        server.last_asked("if-modified-since").as_deref(),
        Some("Sun, 06 Nov 1994 08:49:37 GMT")
    );

    for _ in 0..2 {
        assert_eq!(body(&network, &server.url).as_deref(), Some("second"));
    }
    assert_eq!(server.requests(), 3);
}

/// RFC 9111, 4.3.4: the 304's headers give the entry a new lifetime
#[test]
fn a_304_makes_an_answer_fresh_again() {
    let server = Server::new(&[
        (200, "Cache-Control: max-age=60\r\nAge: 200\r\nETag: \"1\"\r\n", "first"),
        (304, "", ""),
    ]);
    let network = in_memory();

    for _ in 0..4 {
        assert_eq!(body(&network, &server.url).as_deref(), Some("first"));
    }
    assert_eq!(server.requests(), 2);
}

/// RFC 5861, 3, and isard's own window without the directive
#[test]
fn a_stale_answer_is_given_while_it_is_asked_again() {
    let cases: [&[Said]; 2] = [
        &[
            (200, "Cache-Control: max-age=60\r\nAge: 90\r\nETag: \"1\"\r\n", "first"),
            (200, "Cache-Control: max-age=60\r\n", "second"),
        ],
        &[
            (
                200,
                "Cache-Control: max-age=1, stale-while-revalidate=600\r\nAge: 90\r\nETag: \"1\"\r\n",
                "first",
            ),
            (200, "Cache-Control: max-age=60\r\n", "second"),
        ],
    ];

    for answers in cases {
        let server = Server::new(answers);
        let network = in_memory();

        assert_eq!(body(&network, &server.url).as_deref(), Some("first"));
        assert_eq!(body(&network, &server.url).as_deref(), Some("first"), "given stale");
        wait_until(|| body(&network, &server.url).as_deref() == Some("second"));
        assert_eq!(server.last_asked("if-none-match").as_deref(), Some("\"1\""));
        assert_eq!(server.requests(), 2, "asked again once");
    }
}

/// RFC 9111, 4.2.4 and 5.2.2.2: a stale answer stands for a server that does not answer, unless it forbids it
#[test]
fn a_server_that_does_not_answer_or_fails_leaves_the_answer_kept_unless_it_forbids_it() {
    let network = in_memory();
    let gone = Server::new(&[(200, "Cache-Control: max-age=0\r\n", "first")]);
    let failing = Server::new(&[(200, "Cache-Control: max-age=0\r\n", "first"), (503, "", "")]);
    let strict = Server::new(&[(200, "Cache-Control: max-age=0, must-revalidate\r\n", "first")]);

    for server in [&gone, &failing, &strict] {
        assert_eq!(body(&network, &server.url).as_deref(), Some("first"));
    }

    assert_eq!(body(&network, &gone.url).as_deref(), Some("first"));
    assert_eq!(body(&network, &failing.url).as_deref(), Some("first"));
    assert_eq!(body(&network, &strict.url), None);
}

/// A server that does not answer does not hold up a map whose tiles are kept: they are given after a second, then at
/// once, and asked again meanwhile for a server that was only slow
#[test]
fn a_silent_server_does_not_hold_up_what_is_kept() {
    let server = Server::new(&[
        (200, "Cache-Control: max-age=0\r\n", "first"),
        SILENCE,
        (200, "Cache-Control: max-age=60\r\n", "second"),
    ]);
    let network = in_memory();

    assert_eq!(body(&network, &server.url).as_deref(), Some("first"));

    let start = Instant::now();

    assert_eq!(body(&network, &server.url).as_deref(), Some("first"));
    assert!(start.elapsed() < Duration::from_secs(10), "not the 30 s of a request");
    wait_until(|| body(&network, &server.url).as_deref() == Some("second"));
    assert_eq!(server.requests(), 3);
}

/// RFC 9110, 10.2.3 for `Retry-After`
#[test]
fn a_server_that_failed_is_left_alone_for_a_while() {
    let cases: [&[Said]; 3] = [
        // Asked before the answer is given, then while it is
        &[
            (200, "Cache-Control: max-age=0\r\n", "first"),
            (500, "", ""),
            (200, "", "second"),
        ],
        &[
            (200, "Cache-Control: max-age=60\r\nAge: 90\r\n", "first"),
            (503, "Retry-After: 60\r\n", ""),
            (200, "", "second"),
        ],
        &[
            (200, "Cache-Control: max-age=60\r\nAge: 90\r\n", "first"),
            (429, "Retry-After: 60\r\n", ""),
            (200, "", "second"),
        ],
    ];

    for answers in cases {
        let server = Server::new(answers);
        let network = in_memory();

        for _ in 0..2 {
            assert_eq!(body(&network, &server.url).as_deref(), Some("first"));
        }
        wait_until(|| server.requests() == 2);

        for _ in 0..50 {
            assert_eq!(body(&network, &server.url).as_deref(), Some("first"), "{answers:?}");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(server.requests(), 2);
    }
}

/// RFC 9111, 3 and 4.2.2: an answer reached through a redirect is given again for as long as both allow; a permanent
/// redirect without a lifetime has one by the heuristic, a temporary one none
#[test]
fn an_answer_is_kept_no_longer_than_the_redirect_that_led_to_it() {
    const FILE: Said = (
        200,
        "Cache-Control: max-age=31536000, immutable\r\nETag: \"1\"\r\n",
        "file",
    );
    const SAME: Said = (304, "", "");
    const UNDATED: Said = (302, "Location: /file\r\n", "elsewhere");
    const NO_STORE: Said = (302, "Location: /file\r\nCache-Control: no-store\r\n", "");
    const DATED: Said = (307, "Location: /file\r\nCache-Control: max-age=60\r\n", "");
    const PERMANENT: Said = (301, "Location: /file\r\n", "");

    let cases: [(&[Said], usize); 4] = [
        (&[UNDATED, FILE, UNDATED, SAME], 4),
        (&[NO_STORE, FILE, NO_STORE, SAME], 4),
        (&[DATED, FILE], 2),
        (&[PERMANENT, FILE], 2),
    ];

    for (answers, requests) in cases {
        let server = Server::new(answers);
        let network = in_memory();

        for _ in 0..2 {
            assert_eq!(body(&network, &server.url).as_deref(), Some("file"), "{answers:?}");
        }
        assert_eq!(server.requests(), requests, "{answers:?}");
    }
}

/// RFC 9111, 4.3.1: only the file that gave an answer can confirm it. A redirect led to a file, then to an older one,
/// which has not changed since the first one did
#[test]
fn a_redirect_that_leads_elsewhere_gives_the_other_file() {
    let server = Server::new(&[
        (302, "Location: /v2\r\n", ""),
        (200, "Last-Modified: Sat, 05 Mar 2022 00:00:00 GMT\r\n", "v2"),
        (302, "Location: /v1\r\n", ""),
        (200, "Last-Modified: Sat, 01 Jan 2022 00:00:00 GMT\r\n", "v1"),
    ]);
    let network = in_memory();

    assert_eq!(body(&network, &server.url).as_deref(), Some("v2"));
    assert_eq!(body(&network, &server.url).as_deref(), Some("v1"));
    assert_eq!(server.last_asked("if-modified-since"), None);
}

#[test]
fn a_file_too_large_for_the_cache_is_given_and_not_kept() {
    let server = Server::new(&[
        (200, "", "a"),
        (200, "", "a body of thirty characters..."),
        (200, "", "again"),
    ]);
    let network = Network::with_cache("isard-test", Some(Arc::new(MemoryCache::new(200))));
    let large = format!("{}/large", server.url);

    assert_eq!(body(&network, &server.url).as_deref(), Some("a"));
    assert_eq!(
        body(&network, &large).as_deref(),
        Some("a body of thirty characters...")
    );
    assert_eq!(body(&network, &large).as_deref(), Some("again"));
    assert_eq!(body(&network, &server.url).as_deref(), Some("a"));
}

#[test]
fn only_whole_seconds_are_read_as_the_time_to_wait() {
    for (header, expected) in [
        ("Retry-After: 3\r\n", Some(3.0)),
        ("Retry-After: inf\r\n", None),
        ("Retry-After: -5\r\n", None),
    ] {
        let server = Server::new(vec![(503, header, "")].leak());
        let answer = in_memory().answer(&server.url, None, false).expect("an answer");

        assert_eq!(answer.retry_after, expected, "{header}");
    }
}

#[test]
fn redirects_without_end_are_no_answer() {
    let server = Server::new(&[(302, "Location: /tile\r\n", ""); 20]);

    assert_eq!(body(&in_memory(), &server.url), None);
}

/// A file no longer there, or no longer to be stored, is not given from the cache afterwards
#[test]
fn what_the_server_withdraws_leaves_the_cache() {
    for withdrawn in [
        &[(200, "Cache-Control: max-age=0\r\n", "first"), (404, "", "")][..],
        &[(200, "Cache-Control: max-age=0\r\n", "first"), (204, "", "")],
        &[
            (200, "Cache-Control: max-age=0\r\n", "first"),
            (200, "Cache-Control: no-store\r\n", "second"),
        ],
    ] {
        let server = Server::new(withdrawn);
        let network = in_memory();

        assert_eq!(body(&network, &server.url).as_deref(), Some("first"));
        assert_ne!(body(&network, &server.url).as_deref(), Some("first"));
        assert_eq!(
            body(&network, &server.url),
            None,
            "the server is gone, and nothing is kept"
        );
    }
}

#[test]
fn a_reload_goes_past_the_cache_and_replaces_what_it_held() {
    let server = Server::new(&[(200, "ETag: \"1\"\r\n", "first"), (200, "ETag: \"2\"\r\n", "second")]);
    let network = in_memory();
    let reload = Request {
        reload: true,
        ..Request::new(&server.url)
    };

    assert_eq!(body(&network, &server.url).as_deref(), Some("first"));
    assert_eq!(network.get_blocking(&reload), Ok(Some(b"second".to_vec())));
    assert_eq!(server.last_asked("if-none-match"), None);
    assert_eq!(body(&network, &server.url).as_deref(), Some("second"));
}

/// RFC 9111, 4.1: an answer the server says varies with the `User-Agent` is for the one it was given to
#[test]
fn an_answer_varying_with_the_application_is_not_given_to_another() {
    let folder = TestFolder::new("vary");
    let server = Server::new(&[
        (200, "Vary: User-Agent\r\n", "for one"),
        (200, "Vary: User-Agent\r\n", "for two"),
    ]);

    for (application, expected) in [("one", "for one"), ("one", "for one"), ("two", "for two")] {
        let network = Network::new(application, Some(folder.0.clone()));

        assert_eq!(body(&network, &server.url).as_deref(), Some(expected));
    }
}

/// RFC 9110, 14.2 and 15.3.7: the ranges of a file are kept apart, and a range of an earlier version is asked again
#[test]
fn a_range_of_a_file_that_changed_is_not_given() {
    let server = Server::new(&[
        (206, "Cache-Control: max-age=60\r\nETag: \"1\"\r\n", "head 1"),
        (206, "Cache-Control: max-age=60\r\nETag: \"1\"\r\n", "node 1"),
        (206, "Cache-Control: max-age=60\r\nETag: \"2\"\r\n", "other 2"),
        (206, "Cache-Control: max-age=60\r\nETag: \"2\"\r\n", "head 2"),
    ]);
    let network = in_memory();
    let range = |range| {
        let answer = network.answer(&server.url, Some(&range), false)?;

        assert_eq!(answer.status, 206);

        String::from_utf8(answer.body).ok()
    };

    assert_eq!(range(0..6).as_deref(), Some("head 1"));
    assert_eq!(range(6..12).as_deref(), Some("node 1"));
    assert_eq!(range(0..6).as_deref(), Some("head 1"), "kept");
    assert_eq!(range(12..19).as_deref(), Some("other 2"), "the file changed");
    assert_eq!(range(0..6).as_deref(), Some("head 2"));
    assert_eq!(server.last_asked("range").as_deref(), Some("bytes=0-5"));
    assert_eq!(
        server.last_asked("accept-encoding").as_deref(),
        Some("identity"),
        "a piece of a file"
    );
    assert_eq!(server.last_asked("if-none-match").as_deref(), Some("\"1\""));
    assert_eq!(range(0..6).as_deref(), Some("head 2"), "kept");
    assert_eq!(range(6..12), None, "of the earlier version, and the server is gone");
}

/// The body of a range of a file, when the server or the cache has it
fn range_body(network: &Network, url: &str, range: std::ops::Range<u64>) -> Option<String> {
    String::from_utf8(network.answer(url, Some(&range), false)?.body).ok()
}

#[test]
fn a_range_of_a_file_that_changed_in_an_earlier_run_is_not_given() {
    let folder = TestFolder::new("versions");
    let server = Server::new(&[
        (206, "Cache-Control: max-age=60\r\nETag: \"1\"\r\n", "head 1"),
        (206, "Cache-Control: max-age=60\r\nETag: \"2\"\r\n", "node 2"),
        (206, "Cache-Control: max-age=60\r\nETag: \"2\"\r\n", "head 2"),
    ]);
    let run = || Network::new("isard-test", Some(folder.0.clone()));
    let first = run();

    assert_eq!(range_body(&first, &server.url, 0..6).as_deref(), Some("head 1"));
    assert_eq!(range_body(&first, &server.url, 6..12).as_deref(), Some("node 2"));

    let second = run();

    assert_eq!(range_body(&second, &server.url, 0..6).as_deref(), Some("head 2"));
    assert_eq!(range_body(&second, &server.url, 6..12).as_deref(), Some("node 2"));
    assert_eq!(server.requests(), 3);
}

/// The server went back to a file's earlier version: its range is confirmed, with the lifetime it had
#[test]
fn a_range_asked_again_for_its_version_keeps_its_lifetime() {
    let server = Server::new(&[
        (206, "Cache-Control: max-age=60\r\nETag: \"1\"\r\n", "head 1"),
        (206, "Cache-Control: max-age=60\r\nETag: \"2\"\r\n", "node 2"),
        (304, "", ""),
    ]);
    let network = in_memory();

    assert_eq!(range_body(&network, &server.url, 0..6).as_deref(), Some("head 1"));
    assert_eq!(range_body(&network, &server.url, 6..12).as_deref(), Some("node 2"));

    for _ in 0..2 {
        assert_eq!(range_body(&network, &server.url, 0..6).as_deref(), Some("head 1"));
    }
    assert_eq!(server.requests(), 3);
}

#[test]
fn a_folder_keeps_the_answers_for_the_next_run_and_no_url_in_clear() {
    let folder = TestFolder::new("runs");
    let server = Server::new(&[(200, "ETag: \"1\"\r\n", "first")]);
    let url = format!("{}?token=secret", server.url);

    for _ in 0..2 {
        let network = Network::new("isard-test", Some(folder.0.clone()));

        assert_eq!(body(&network, &url).as_deref(), Some("first"));
    }

    let files: Vec<_> = std::fs::read_dir(&folder.0)
        .expect("the folder listed")
        .map(|file| file.expect("a file"))
        .collect();

    assert_eq!(files.len(), 1);
    assert!(!files[0].file_name().to_string_lossy().contains("secret"));

    let entry = std::fs::read(files[0].path()).expect("the entry");

    assert!(!String::from_utf8_lossy(&entry).contains("secret"));
}

#[test]
fn an_entry_that_cannot_be_read_is_asked_again() {
    let folder = TestFolder::new("damaged");
    let server = Server::new(&[(200, "", "first"), (200, "", "second")]);
    let network = Network::new("isard-test", Some(folder.0.clone()));

    assert_eq!(body(&network, &server.url).as_deref(), Some("first"));

    for file in std::fs::read_dir(&folder.0).expect("the folder listed") {
        std::fs::write(file.expect("a file").path(), "damaged").expect("damaged");
    }

    assert_eq!(body(&network, &server.url).as_deref(), Some("second"));
}

#[test]
fn a_folder_stays_within_its_budget() {
    const ENTRIES: usize = 60;
    const ANSWER: Said = (200, "", "a body of thirty characters...");

    let folder = TestFolder::new("budget");
    let server = Server::new(&[ANSWER; ENTRIES]);
    let cache = DiskCache::new(folder.0.clone(), 2000);
    let network = Network::with_cache("isard-test", Some(Arc::new(cache)));

    for n in 0..ENTRIES {
        assert!(network.answer(&format!("{}/{n}", server.url), None, false).is_some());
    }

    wait_until(|| {
        let bytes: u64 = std::fs::read_dir(&folder.0)
            .expect("the folder listed")
            .filter_map(|file| file.ok()?.metadata().ok())
            .map(|metadata| metadata.len())
            .sum();

        bytes <= 2000
    });
}

#[test]
fn an_application_brings_its_own_cache_or_none() {
    /// Keeps everything
    #[derive(Default)]
    struct KeepAll(Mutex<HashMap<String, Vec<u8>>>);

    impl Cache for KeepAll {
        fn read(&self, key: &str) -> Option<Vec<u8>> {
            self.0.lock().ok()?.get(key).cloned()
        }

        fn write(&self, key: &str, entry: &[u8]) {
            self.0
                .lock()
                .expect("the entries")
                .insert(key.to_owned(), entry.to_owned());
        }

        fn remove(&self, key: &str) {
            self.0.lock().expect("the entries").remove(key);
        }
    }

    let server = Server::new(&[(200, "", "first"), (200, "", "second"), (200, "", "third")]);
    let own = Arc::new(KeepAll::default());
    let network = Network::with_cache("isard-test", Some(own.clone()));

    for _ in 0..2 {
        assert_eq!(body(&network, &server.url).as_deref(), Some("first"));
    }
    assert!(own.0.lock().expect("the entries").contains_key(&server.url));

    let none = Network::with_cache("isard-test", None);

    assert_eq!(body(&none, &server.url).as_deref(), Some("second"));
    assert_eq!(body(&none, &server.url).as_deref(), Some("third"));
}
