//! The cost of an answer the disk cache holds (`isard_system::native::Network`): a raster tile of 25 kB, asked again
//! and again, and tiles asked once each in turn. The bare `std::fs::read` of a file of that size is the floor.
//!
//!   cargo bench -p isard-system --features native

use criterion::{Criterion, criterion_group, criterion_main};
use isard_system::native::Network;
use std::hint::black_box;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;

/// The size of an orthophoto's tile
const TILE_BYTES: usize = 25_000;
/// Tiles asked in turn, as a pan over a region already seen asks them
const TILES: usize = 500;

/// A server that answers every request with a tile, fresh for a day; its address
fn serve() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a local port");
    let address = format!("http://{}", listener.local_addr().expect("its address"));

    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut lines = BufReader::new(&stream).lines();

            while lines.next().is_some_and(|line| line.is_ok_and(|line| !line.is_empty())) {}

            let head = format!(
                "HTTP/1.1 200 OK\r\nCache-Control: max-age=86400\r\nETag: \"1\"\r\nContent-Length: {TILE_BYTES}\r\nConnection: close\r\n\r\n"
            );

            stream.write_all(head.as_bytes()).expect("the head sent");
            stream.write_all(&vec![7; TILE_BYTES]).expect("the body sent");
        }
    });

    address
}

fn hits(c: &mut Criterion) {
    let folder = std::env::temp_dir().join(format!("isard-cache-bench-{}", std::process::id()));
    let network = Network::new("isard-bench", Some(folder.clone()));
    let server = serve();
    let urls: Vec<String> = (0..TILES).map(|n| format!("{server}/tile/{n}")).collect();

    for url in &urls {
        assert!(network.answer(url, None, false).is_some());
    }

    let bare = folder.join("bare");

    std::fs::write(&bare, vec![7; TILE_BYTES]).expect("a file written");

    c.bench_function("bare read of 25 kB", |b| b.iter(|| std::fs::read(black_box(&bare))));
    c.bench_function("hit, one tile", |b| {
        b.iter(|| network.answer(black_box(&urls[0]), None, false));
    });

    let mut turn = urls.iter().cycle();

    c.bench_function("hit, 500 tiles in turn", |b| {
        b.iter(|| turn.next().and_then(|url| network.answer(black_box(url), None, false)));
    });

    std::fs::remove_dir_all(folder).expect("the bench's folder removed");
}

criterion_group!(benches, hits);
criterion_main!(benches);
