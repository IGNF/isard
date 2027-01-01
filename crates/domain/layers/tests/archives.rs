//! The tile archives against their references: `PMTiles` read as Protomaps' reader reads them
//! (`tests/fixtures/pmtiles.json`), `MBTiles` as `SQLite` answers the specification's query (`tests/fixtures/mbtiles.json`),
//! both written by `scripts/test/archives-fixture.ts` and read first by the former TypeScript readers; a `GeoPackage`'s
//! elevations as GDAL reads them (`scripts/test/geopackage-elevations-fixture.py`). The files are
//! served by range requests, and once by a server that ignores ranges (the whole file each time).

use isard_layers::xyz::archive;
use isard_layers::xyz::download::download_or_read;
use isard_layers::xyz::file_grid::tile_values;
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
    fn now(&self) -> f64 {
        0.0
    }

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
    check_tiles("pmtiles.json", "archives", "pmtiles");
}

#[test]
fn a_pmtiles_description_as_protomaps_reads_it() {
    let (fixtures, fixture) = fixture("pmtiles.json");

    for archive in fixture["archives"].as_array().expect("archives") {
        let path = archive["file"].as_str().expect("file");
        let bytes = std::fs::read(format!("{fixtures}/{path}")).expect("the archive");
        let served = Served {
            bytes,
            ranges: true,
            requests: Cell::new(0),
        };
        let description = now(archive::describe(&served, &format!("pmtiles://https://meta/{path}"))).expect("read");
        let metadata: Json = serde_json::from_str(&description.metadata).expect("JSON");
        let header = &archive["header"];
        let number = |key: &str| header[key].as_u64().expect("a number") as u8;
        let types = ["unknown", "mvt", "png", "jpeg", "webp", "avif"];

        assert_eq!(metadata, archive["metadata"], "{path}");
        assert_eq!(
            description.bounds,
            serde_json::from_value(header["bounds"].clone()).expect("bounds"),
            "{path}"
        );
        assert_eq!(
            (description.tile_type.as_str(), description.zooms),
            (
                types[usize::from(number("tileType"))],
                (number("minZoom"), number("maxZoom"))
            ),
            "{path}"
        );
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
fn an_mbtiles_file_without_its_deepest_level_has_its_tiles_deepest() {
    let (fixtures, fixture) = fixture("mbtiles.json");

    for file in fixture["files"].as_array().expect("files") {
        let path = file["file"].as_str().expect("file");
        let mut bytes = std::fs::read(format!("{fixtures}/{path}")).expect("the file");

        // Its metadata's row `maxzoom` under another name
        let rows: Vec<usize> = (0..bytes.len() - 7)
            .filter(|&at| &bytes[at..at + 7] == b"maxzoom")
            .collect();

        assert!(!rows.is_empty(), "{path}");
        for at in rows {
            bytes[at..at + 7].copy_from_slice(b"unnamed");
        }

        let served = Served {
            bytes,
            ranges: true,
            requests: Cell::new(0),
        };
        let description = now(archive::describe(&served, &format!("mbtiles://https://bare/{path}"))).expect("read");

        assert_eq!(description.zooms, (0, 3), "{path}");
    }
}

#[test]
fn an_mbtiles_file_without_an_index_on_its_levels_has_its_rows_deepest() {
    let (fixtures, _) = fixture("mbtiles.json");
    let mut bytes = std::fs::read(format!("{fixtures}/archives/tiles.mbtiles")).expect("the file");

    // No `maxzoom`, and an index on another column
    for (from, to) in [
        (&b"maxzoom"[..], &b"unnamed"[..]),
        (b"ON tiles (zoom", b"ON tiles (some"),
    ] {
        let at = bytes
            .windows(from.len())
            .position(|window| window == from)
            .expect("in the file");

        bytes[at..at + from.len()].copy_from_slice(to);
    }

    let served = Served {
        bytes,
        ranges: true,
        requests: Cell::new(0),
    };
    let description = now(archive::describe(&served, "mbtiles://https://bare/unindexed.mbtiles")).expect("read");

    assert_eq!(description.zooms, (0, 3));
}

#[test]
fn an_mbtiles_file_has_no_tile_past_the_levels_it_can_write() {
    let path = format!(
        "{}/../../../tests/fixtures/archives/tiles.mbtiles",
        env!("CARGO_MANIFEST_DIR")
    );
    let file = Served {
        bytes: std::fs::read(path).unwrap(),
        ranges: true,
        requests: Cell::new(0),
    };

    for level in [31, 64, 255] {
        let url = format!("mbtiles://https://h/deep.mbtiles/{level}/0/0");
        let tile = archive::ArchivedTile::of_url(&url).unwrap();

        assert!(
            now(archive::tile(&file, &tile, Priority::High)).unwrap().is_none(),
            "{level}"
        );
    }
}

#[test]
fn a_geopackage_s_tile_tables_read_as_sqlite_answers() {
    let (fixtures, fixture) = fixture("geopackage.json");
    let path = fixture["file"].as_str().expect("file");

    for ranges in [true, false] {
        let url = format!("https://gpkg/{ranges}/{path}");
        let served = Served {
            bytes: std::fs::read(format!("{fixtures}/{path}")).expect("the file"),
            ranges,
            requests: Cell::new(0),
        };
        let tables = now(archive::geopackage_tile_tables(&served, &format!("gpkg://{url}"))).expect("read");
        let expected = fixture["tables"].as_array().expect("tables");

        assert_eq!(tables.len(), expected.len());
        for (table, expected) in tables.iter().zip(expected) {
            let read = serde_json::to_value(table).expect("JSON");

            for field in ["table", "srs", "matrices"] {
                assert_eq!(floats(&read[field]), floats(&expected[field]), "{field}");
            }

            // The table's name as a URL writes it
            let name = table.table.replace(' ', "%20").replace('/', "%2F");

            for tile in expected["tiles"].as_array().expect("tiles") {
                let n = |key: &str| tile[key].as_u64().expect("a number");
                let tile_url = format!("gpkg://{url}/{name}/{}/{}/{}", n("z"), n("x"), n("y"));
                let bytes = now(download_or_read(&served, &served, &tile_url, Priority::Auto)).expect("read");

                assert_eq!(
                    bytes.as_deref().map_or(Json::Null, |bytes| Json::from(base64(bytes))),
                    tile["bytes"],
                    "{tile_url}"
                );
            }
        }
    }
}

/// GDAL's altitudes (`scripts/test/geopackage-elevations-fixture.py`), of PNGs of integers scaled by tile and of TIFFs
/// of floats. A thousandth of a metre apart at most: the altitudes are floats of 32 bits, the fixture's are rounded
#[test]
fn a_geopackage_s_elevations_are_gdal_s() {
    let (fixtures, fixture) = fixture("geopackage-elevations.json");
    let n = |value: &Json| value.as_u64().expect("a number") as usize;
    let (tile_side, step) = (n(&fixture["tile"]), n(&fixture["step"]));

    for file in fixture["files"].as_array().expect("files") {
        let name = file["file"].as_str().expect("a name");
        let url = format!("https://gpkg/{name}");
        let served = Served {
            bytes: std::fs::read(format!("{fixtures}/archives/{name}")).expect("the file"),
            ranges: true,
            requests: Cell::new(0),
        };
        let elevations = now(archive::geopackage_elevations(&served, &url, Priority::High)).expect("read");
        let tiles = file["tiles"].as_array().expect("tiles");
        let finest = elevations
            .tiles
            .matrices
            .iter()
            .map(|level| level.resolution)
            .fold(f64::MAX, f64::min);

        assert_eq!(
            elevations.tiles.srs.code,
            file["epsg"].as_i64().expect("a code"),
            "{name}"
        );
        assert_eq!(
            floats(&Json::from(elevations.extent.to_vec())),
            floats(&file["extent"]),
            "{name}"
        );
        assert_eq!(Some(finest), file["resolution"][0].as_f64(), "{name}");

        // The levels that have tiles, no other: GDAL describes a coarser one without any
        let mut levels: Vec<String> = tiles.iter().map(|tile| tile["tile"][0].to_string()).collect();
        let mut read: Vec<String> = elevations.tiles.matrices.iter().map(|level| level.id.clone()).collect();

        levels.sort();
        levels.dedup();
        read.sort();
        assert_eq!(read, levels, "{name}");

        for tile in tiles {
            let at = format!("{}/{}/{}", tile["tile"][0], tile["tile"][1], tile["tile"][2]);
            let (altitudes, size) = now(tile_values(
                &served,
                &format!("gpkg-elevations://{url}/{at}"),
                Priority::High,
            ))
            .expect("read")
            .expect("a tile");
            let sampled = (0..tile_side)
                .step_by(step)
                .flat_map(|row| (0..tile_side).step_by(step).map(move |column| row * tile_side + column));

            assert_eq!(size, (tile_side as u32, tile_side as u32));
            for (pixel, expected) in sampled.zip(tile["altitudes"].as_array().expect("altitudes")) {
                let altitude = altitudes[pixel];

                match expected.as_f64() {
                    Some(expected) => assert!(
                        (f64::from(altitude) - expected).abs() < 0.001,
                        "{name} {at}, pixel {pixel}: {altitude}, not {expected}"
                    ),
                    None => assert!(altitude.is_nan(), "{name} {at}, pixel {pixel}: {altitude}, not no data"),
                }
            }
        }

        let outside = now(tile_values(
            &served,
            &format!("gpkg-elevations://{url}/1/9/9"),
            Priority::High,
        ));

        assert_eq!(outside.map(|tile| tile.is_none()).ok(), Some(true), "{name}");
    }
}

#[test]
fn a_geopackage_without_elevations_is_an_error_that_says_so() {
    let (fixtures, _) = fixture("geopackage.json");
    let served = Served {
        bytes: std::fs::read(format!("{fixtures}/archives/tiles.gpkg")).expect("the file"),
        ranges: true,
        requests: Cell::new(0),
    };
    let read = now(archive::geopackage_elevations(
        &served,
        "https://gpkg/none",
        Priority::High,
    ));

    assert!(
        read.expect_err("no elevations")
            .to_string()
            .contains("without elevations")
    );
}

#[test]
fn a_geopackage_s_feature_tables_read_as_sqlite_answers() {
    let (fixtures, fixture) = fixture("geopackage-features.json");
    let served = Served {
        bytes: std::fs::read(format!("{fixtures}/archives/features.gpkg")).expect("the file"),
        ranges: true,
        requests: Cell::new(0),
    };
    let url = "gpkg://https://gpkg/features";
    let contents = now(archive::geopackage_contents(&served, url)).expect("read");
    let expected = fixture["tables"].as_array().expect("tables");

    assert_eq!(contents.len(), expected.len());
    for (content, expected) in contents.iter().zip(expected) {
        assert_eq!(content.table, expected["table"].as_str().expect("a name"));
        assert_eq!(content.srs_id, expected["srs"].as_i64());

        let read = now(archive::geopackage_features(&served, url, &content.table)).expect("read");
        let features = expected["features"].as_array().expect("features");
        let properties: Json = serde_json::from_str(&read.properties).expect("JSON");
        let field = |name: &str| -> Json { features.iter().map(|f| f[name].clone()).collect() };
        let written = field("geometry").to_string().matches("[652").count();

        assert_eq!(read.srs.map(|srs| srs.id), expected["srs"].as_i64());
        assert_eq!(floats(&properties), floats(&field("properties")), "{}", content.table);
        // Every position of the geometries (each starts with an x of 652 km), made GeoJSON by the page
        // (`packages/typescript/test/cartography/geopackage.test.ts`)
        assert_eq!(read.geometries.heights.len(), written);
    }
    assert_eq!(now(archive::geopackage_srs(&served, url, 27_572)), Ok(None));
    assert_eq!(
        now(archive::geopackage_features(&served, url, "roads")).err(),
        Some("no table roads".to_owned())
    );
}

/// A JSON value with every number a float: the file's integers are the record's floats
fn floats(value: &Json) -> Json {
    match value {
        Json::Number(n) => Json::from(n.as_f64().expect("a number")),
        Json::Array(values) => values.iter().map(floats).collect(),
        Json::Object(fields) => fields.iter().map(|(key, value)| (key.clone(), floats(value))).collect(),
        other => other.clone(),
    }
}

/// The COG fixtures (`tests/fixtures/cog`, see `xyz::cog`'s tests) read through range requests
#[test]
fn a_cog_s_tiles_are_images_or_values_read_by_ranges() {
    use isard_layers::xyz::cog::{self, CogTile, Image};

    let (fixtures, _) = fixture("geopackage.json");
    let served = |name: &str| Served {
        bytes: std::fs::read(format!("{fixtures}/cog/{name}.tif")).expect("the file"),
        ranges: true,
        requests: Cell::new(0),
    };
    let tile = |file, position| CogTile { file, position };

    // Floats: values, the last tile's within the image only; the coarsest level's range for the default grey
    let dem = served("dem-deflate");
    let (values, size) = now(cog::values(
        &dem,
        &tile("https://cog/dem.tif", (0, 2, 1)),
        Priority::Auto,
    ))
    .expect("read")
    .expect("a tile");

    assert_eq!((size, values.len()), ((44, 72), 44 * 72));
    assert_eq!(values[0], 256.0 + 500.0 * 128.0 + 0.25);
    // One request: the file, smaller than the head read first, is kept whole
    assert_eq!(dem.requests.get(), 1);
    assert_eq!(
        now(cog::values(
            &dem,
            &tile("https://cog/dem.tif", (0, 3, 0)),
            Priority::Auto
        )),
        Ok(None)
    );

    let (least, greatest) = now(cog::value_range(&dem, "https://cog/dem.tif"))
        .expect("read")
        .expect("values");

    assert!(
        (0.0..2000.0).contains(&least) && (90_000.0..100_000.0).contains(&greatest),
        "{least} {greatest}"
    );

    // Bytes of colors: pixels
    let rgb = served("rgb-lzw");
    let image = now(cog::image(
        &rgb,
        &tile("https://cog/rgb.tif", (0, 1, 1)),
        None,
        Priority::Auto,
    ))
    .expect("read");
    let Some(Image::Pixels(rgba, (128, 72))) = image else {
        panic!("pixels of 128 × 72: {image:?}");
    };

    // Column 128, row 128: red the column, green the row, blue their sum
    assert_eq!(rgba[..4], [128, 128, 0, 255]);

    // JPEG: an image for the platform's decoder, with the file's tables
    let jpeg = served("rgb-jpeg");
    let image = now(cog::image(
        &jpeg,
        &tile("https://cog/jpeg.tif", (0, 2, 0)),
        None,
        Priority::Auto,
    ))
    .expect("read");
    let Some(Image::Encoded {
        bytes,
        tile: (128, 128),
        within: (44, 128),
    }) = image
    else {
        panic!("an encoded image of 44 × 128 within the image");
    };

    assert_eq!(
        (&bytes[..2], &bytes[bytes.len() - 2..]),
        (&[0xff, 0xd8][..], &[0xff, 0xd9][..])
    );
    assert!(
        now(cog::values(
            &jpeg,
            &tile("https://cog/jpeg.tif", (0, 0, 0)),
            Priority::Auto
        ))
        .is_err()
    );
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
                for url in &urls {
                    now(download_or_read(&served, &served, url, Priority::Auto)).expect("read");
                }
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
