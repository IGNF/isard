//! The tile archives against their references: `PMTiles` read as Protomaps' reader reads them
//! (`tests/fixtures/pmtiles.json`), `MBTiles` as `SQLite` answers the specification's query (`tests/fixtures/mbtiles.json`),
//! both written by `scripts/test/archives-fixture.ts` and read first by the former TypeScript readers. The files are
//! served by range requests, and once by a server that ignores ranges (the whole file each time).

use isard_layers::xyz::archive::{self, pmtiles};
use isard_layers::xyz::download::download_or_read;
use isard_system::{Clock, Fetch, FetchError, Priority, Request};
use serde_json::Value as Json;
use std::cell::Cell;
use std::pin::pin;
use std::task::{Context, Poll, Waker};
use std::time::Duration;

/// A file served from memory: by ranges, or whole when `ranges` is false; the requests counted
struct Served {
    bytes: Vec<u8>,
    ranges: bool,
    requests: Cell<usize>,
}

impl Fetch for Served {
    type Body = Vec<u8>;

    #[expect(clippy::unused_async_trait_impl, reason = "answered at once")]
    async fn fetch(&self, request: &Request) -> Result<Option<Vec<u8>>, FetchError> {
        self.requests.set(self.requests.get() + 1);

        Ok(Some(match (&request.range, self.ranges) {
            (Some(range), true) => {
                let end = (range.end as usize).min(self.bytes.len());

                self.bytes[(range.start as usize).min(end)..end].to_vec()
            }
            _ => self.bytes.clone(),
        }))
    }
}

impl Clock for Served {
    async fn sleep(&self, _: Duration) {}
}

/// The result of a future that waits on nothing
fn now<T>(future: impl Future<Output = T>) -> T {
    match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("reading memory waits on nothing"),
    }
}

/// Base64 (RFC 4648, padded) of bytes, as the fixtures write them
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();

    for chunk in bytes.chunks(3) {
        let word = chunk
            .iter()
            .enumerate()
            .fold(0u32, |w, (i, &b)| w | (u32::from(b) << (16 - 8 * i)));

        for i in 0..4 {
            out.push(if i <= chunk.len() {
                ALPHABET[(word >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }

    out
}

fn fixture(name: &str) -> (String, Json) {
    let fixtures = format!("{}/../../../tests/fixtures", env!("CARGO_MANIFEST_DIR"));
    let json =
        serde_json::from_str(&std::fs::read_to_string(format!("{fixtures}/{name}")).expect("fixture")).expect("JSON");

    (fixtures, json)
}

/// Every tile of every file of a fixture read through `download_or_read`, served by ranges or whole, against its bytes
fn check_tiles(name: &str, files: &str, scheme: &str) {
    let (fixtures, fixture) = fixture(name);

    for ranges in [true, false] {
        for file in fixture[files].as_array().expect("files") {
            let path = file["file"].as_str().expect("file");
            // Each pass its own URL: a file opened once per thread and URL
            let url = format!("https://test/{ranges}/{path}");
            let served = Served {
                bytes: std::fs::read(format!("{fixtures}/{path}")).expect("the file"),
                ranges,
                requests: Cell::new(0),
            };

            for tile in file["tiles"].as_array().expect("tiles") {
                let n = |key: &str| tile[key].as_u64().expect("a number");
                let tile_url = format!("{scheme}://{url}/{}/{}/{}", n("z"), n("x"), n("y"));
                let bytes = now(download_or_read(&served, &served, &tile_url, Priority::Auto)).expect("read");

                assert_eq!(
                    bytes.as_deref().map_or(Json::Null, |bytes| Json::from(base64(bytes))),
                    tile["bytes"],
                    "{tile_url}"
                );
            }
            if !ranges {
                assert_eq!(
                    served.requests.get(),
                    1,
                    "{path}: the whole file kept after the first request"
                );
            }
        }
    }
}

#[test]
fn pmtiles_archives_read_as_protomaps_reads_them() {
    let (_, fixture) = fixture("pmtiles.json");

    for id in fixture["tileIds"].as_array().expect("ids") {
        let n = |i: usize| id[i].as_u64().expect("a number");

        assert_eq!(
            pmtiles::tile_id(n(0) as u8, n(1) as u32, n(2) as u32),
            Some(n(3)),
            "{id}"
        );
    }
    check_tiles("pmtiles.json", "archives", "pmtiles");
}

#[test]
fn a_pmtiles_header_and_metadata_as_protomaps_reads_them() {
    let (fixtures, fixture) = fixture("pmtiles.json");

    for archive in fixture["archives"].as_array().expect("archives") {
        let path = archive["file"].as_str().expect("file");
        let bytes = std::fs::read(format!("{fixtures}/{path}")).expect("the archive");
        let header = pmtiles::Header::read(&bytes).expect("a header");
        let expected = &archive["header"];
        let number = |key: &str| expected[key].as_f64().expect("a number");

        assert_eq!(
            header.root_directory,
            (
                number("rootDirectoryOffset") as u64,
                number("rootDirectoryLength") as u64
            )
        );
        assert_eq!(
            header.metadata,
            (number("metadataOffset") as u64, number("metadataLength") as u64)
        );
        assert_eq!(
            header.leaf_directories,
            (
                number("leafDirectoryOffset") as u64,
                number("leafDirectoryLength") as u64
            )
        );
        assert_eq!(
            header.tile_data,
            (number("tileDataOffset") as u64, number("tileDataLength") as u64)
        );
        assert_eq!(
            [
                header.internal_compression,
                header.tile_compression,
                header.tile_type,
                header.min_zoom,
                header.max_zoom
            ],
            [
                "internalCompression",
                "tileCompression",
                "tileType",
                "minZoom",
                "maxZoom"
            ]
            .map(|key| number(key) as u8)
        );
        let numbers = |key: &str| -> Vec<f64> {
            expected[key]
                .as_array()
                .expect(key)
                .iter()
                .filter_map(Json::as_f64)
                .collect()
        };

        assert_eq!(header.bounds.to_vec(), numbers("bounds"), "{path}");
        assert_eq!(header.center.to_vec(), numbers("center"), "{path}");

        let served = Served {
            bytes,
            ranges: true,
            requests: Cell::new(0),
        };
        let description = now(archive::describe(&served, &format!("pmtiles://https://meta/{path}"))).expect("read");
        let metadata: Json = serde_json::from_str(&description.metadata).expect("JSON");

        assert_eq!(metadata, archive["metadata"], "{path}");
    }
}

#[test]
fn mbtiles_files_read_as_sqlite_answers() {
    let (fixtures, fixture) = fixture("mbtiles.json");

    for file in fixture["files"].as_array().expect("files") {
        let path = file["file"].as_str().expect("file");
        let served = Served {
            bytes: std::fs::read(format!("{fixtures}/{path}")).expect("the file"),
            ranges: true,
            requests: Cell::new(0),
        };
        let description = now(archive::describe(&served, &format!("mbtiles://https://meta/{path}"))).expect("read");
        let metadata: Json = serde_json::from_str(&description.metadata).expect("JSON");

        assert_eq!(metadata, file["metadata"], "{path}");
        assert_eq!(
            (description.tile_type.as_str(), description.zooms),
            ("mvt", (0, 3)),
            "{path}"
        );
    }
    check_tiles("mbtiles.json", "files", "mbtiles");
}

#[test]
#[ignore = "a measure: cargo test --release -p isard-layers --test archives -- --ignored --nocapture"]
fn time_per_tile() {
    for (name, files, scheme) in [
        ("pmtiles.json", "archives", "pmtiles"),
        ("mbtiles.json", "files", "mbtiles"),
    ] {
        let (fixtures, fixture) = fixture(name);

        for file in fixture[files].as_array().expect("files") {
            let path = file["file"].as_str().expect("file");
            let served = Served {
                bytes: std::fs::read(format!("{fixtures}/{path}")).expect("file"),
                ranges: true,
                requests: Cell::new(0),
            };
            let urls: Vec<String> = file["tiles"]
                .as_array()
                .expect("tiles")
                .iter()
                .map(|t| format!("{scheme}://https://bench/{path}/{}/{}/{}", t["z"], t["x"], t["y"]))
                .collect();
            let run = || {
                urls.iter().for_each(|url| {
                    now(download_or_read(&served, &served, url, Priority::Auto)).expect("read");
                })
            };

            run();
            let start = std::time::Instant::now();
            for _ in 0..20 {
                run();
            }
            println!(
                "{path} {:.2} µs/tile",
                start.elapsed().as_secs_f64() * 1e6 / (20 * urls.len()) as f64
            );
        }
    }
}
