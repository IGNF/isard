//! The native `Fetch` against a local server: a body, nothing there, an error status, a hung server, no server, and
//! the cache on disk answering once the server is gone

#![cfg(feature = "native")]

use isard_system::native::{Network, block_on};
use isard_system::{Fetch, FetchError, Request, Timeout};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::time::Duration;

/// A body over 32 MB: a city model's or a video's size, not a tile's
static LARGE: [u8; (32 << 20) + 1] = [0; (32 << 20) + 1];

/// A server on a free local port answering `requests` connections, each by its path: `/tile` a body, `/large`
/// `LARGE`, `/missing` a 404, `/broken` a 500, `/hung` never; its address
fn serve(requests: usize) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a local port");
    let address = format!("http://{}", listener.local_addr().expect("its address"));

    std::thread::spawn(move || {
        for stream in listener.incoming().take(requests).flatten() {
            let mut stream = stream;
            let mut line = String::new();

            BufReader::new(&stream).read_line(&mut line).expect("a request line");

            let path = line.split(' ').nth(1).unwrap_or_default().to_owned();
            let (status, body): (&str, &[u8]) = match path.as_str() {
                "/tile" => ("200 OK", b"\x1a\x02tile"),
                "/large" => ("200 OK", &LARGE),
                "/missing" => ("404 Not Found", b""),
                "/broken" => ("500 Internal Server Error", b""),
                _ => {
                    // Hung: the connection held, never answered
                    std::thread::sleep(Duration::from_secs(2));
                    continue;
                }
            };
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );

            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(body);
        }
    });

    address
}

fn fetched(network: &Network, url: &str, timeout: Option<Timeout>) -> Result<Option<Vec<u8>>, FetchError> {
    let request = Request {
        timeout,
        ..Request::new(url)
    };

    block_on(network.fetch(&request))
}

#[test]
fn a_body_nothing_there_an_error_status_and_a_hung_server() {
    let server = serve(4);
    let network = Network::new("isard-test", None);
    let short = Some(Timeout {
        answer: Duration::from_millis(200),
        body: Duration::from_secs(1),
    });

    assert_eq!(
        fetched(&network, &format!("{server}/tile"), None),
        Ok(Some(b"\x1a\x02tile".to_vec()))
    );
    assert_eq!(fetched(&network, &format!("{server}/missing"), None), Ok(None));
    assert_eq!(
        fetched(&network, &format!("{server}/broken"), None),
        Err(FetchError::Status(500))
    );
    assert_eq!(
        fetched(&network, &format!("{server}/hung"), short),
        Err(FetchError::TimedOut)
    );
}

#[test]
fn no_server_is_no_answer() {
    // A port bound then freed: nothing listens there
    let address = TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .expect("a free port");

    assert!(matches!(
        fetched(
            &Network::new("isard-test", None),
            &format!("http://{address}/tile"),
            None
        ),
        Err(FetchError::Network(_))
    ));
}

#[test]
fn the_cache_answers_once_the_server_is_gone() {
    let folder = std::env::temp_dir().join(format!("isard-system-cache-{}", std::process::id()));
    let server = serve(2);
    let network = Network::new("isard-test", Some(folder.clone()));

    assert_eq!(
        fetched(&network, &format!("{server}/tile"), None),
        Ok(Some(b"\x1a\x02tile".to_vec()))
    );
    // A missing answer is not kept: asked again
    assert_eq!(fetched(&network, &format!("{server}/missing"), None), Ok(None));
    // The server has answered its two requests and is gone: the tile comes from the disk
    assert_eq!(
        fetched(&network, &format!("{server}/tile"), None),
        Ok(Some(b"\x1a\x02tile".to_vec()))
    );

    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_large_body_is_read_whole() {
    let network = Network::new("isard-test", None);
    let body = fetched(&network, &format!("{}/large", serve(1)), None).expect("an answer");

    assert_eq!(body.map(|body| body.len()), Some(LARGE.len()));
}
