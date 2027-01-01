//! The relief's loaders against `tests/fixtures/relief-loaders.json`, recorded on the TypeScript loaders before their
//! port (slice 14.2): Terrarium and Terrain-RGB pixels, DTED cells read and sampled, the pixels a source covers, and
//! composed reliefs with the tiles each source was asked for.

use glam::DVec2;
use isard_geodesy::body::Body;
use isard_layers::relief::composed::{self, Coverage, Extent, TerrainMode};
use isard_layers::relief::dted;
use isard_layers::relief::encodings::{self, Encoding};
use isard_layers::relief::presets::TerrainOptions;
use isard_layers::relief::source::{Altitudes, Downloads, Relief, ReliefSource, Source};
use isard_layers::xyz::host::{FetchFailure, TileRequest};
use isard_layers::xyz::native::{Abort, Image, Native, TileLoader, Tiles};
use isard_map::camera::tiles::TileId;
use isard_system::native::local::LocalFuture;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

const SIDE: usize = 256;

fn fixture() -> Value {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../tests/fixtures/relief-loaders.json"
    ))
    .expect("the fixture");

    serde_json::from_str(&text).expect("JSON")
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap_or(f64::NAN)
}

fn tile_of(case: &Value) -> TileId {
    let at = |k: &str| case[k].as_u64().expect("z, x, y");

    TileId {
        z: at("z") as u8,
        x: at("x") as u32,
        y: at("y") as u32,
    }
}

/// Whether two altitudes are the same within `tolerance`, NaN (null in the fixture) only as NaN
fn same(actual: f64, expected: f64, tolerance: f64) -> bool {
    (actual.is_nan() && expected.is_nan()) || (actual - expected).abs() <= tolerance
}

/// A tile against its summary in the fixture: its samples, its count of NaN, the sum of the others
fn check_tile(actual: Option<&[f32]>, expected: &Value, fixture: &Value, what: &str) {
    let tolerance = number(&fixture["tolerance"]);

    let Some(actual) = actual else {
        assert!(expected.is_null(), "{what}: no tile, the fixture has one");
        return;
    };

    assert!(!expected.is_null(), "{what}: a tile, the fixture has none");
    assert_eq!(actual.len(), SIDE * SIDE, "{what}: its size");

    let samples: Vec<usize> = fixture["samples"]
        .as_array()
        .expect("samples")
        .iter()
        .map(|s| s.as_u64().unwrap() as usize)
        .collect();

    for (r, row) in samples.iter().enumerate() {
        for (c, column) in samples.iter().enumerate() {
            let (got, want) = (
                f64::from(actual[row * SIDE + column]),
                number(&expected["samples"][r][c]),
            );

            assert!(
                same(got, want, tolerance),
                "{what}: pixel {row}, {column}: {got}, expected {want}"
            );
        }
    }

    let nan = actual.iter().filter(|h| h.is_nan()).count();
    let sum: f64 = actual.iter().filter(|h| !h.is_nan()).map(|&h| f64::from(h)).sum();

    assert_eq!(nan as u64, expected["nan"].as_u64().unwrap(), "{what}: its NaN");
    // The sum of 65 536 altitudes rounded to f32 each
    assert!(
        same(sum, number(&expected["sum"]), tolerance * 65536.0),
        "{what}: sum {sum}, expected {}",
        expected["sum"]
    );
}

#[test]
fn pixels_are_altitudes_in_their_encoding() {
    let fixture = fixture();

    for case in fixture["encodings"].as_array().unwrap() {
        let encoding = if case["encoding"] == "terrarium" {
            Encoding::Terrarium
        } else {
            Encoding::Mapbox
        };
        let rgba: Vec<u8> = case["rgba"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap() as u8)
            .collect();
        let floor = case["floor"].as_f64().map(|f| f as f32);
        let heights = encodings::altitudes(&rgba, encoding, floor);
        let expected = case["heights"].as_array().unwrap();

        assert_eq!(heights.len(), expected.len(), "{} floor {floor:?}", case["encoding"]);
        for (k, (got, want)) in heights.iter().zip(expected).enumerate() {
            assert!(
                same(f64::from(*got), number(want), number(&fixture["tolerance"])),
                "{} floor {floor:?}, pixel {k}: {got}, expected {want}",
                case["encoding"]
            );
        }
    }
}

/// The cells of the fixture by name, read
fn cells(fixture: &Value) -> Vec<(String, dted::Cell)> {
    fixture["dted"]["cells"]
        .as_array()
        .unwrap()
        .iter()
        .map(|cell| {
            let bytes = base64(cell["bytes"].as_str().unwrap());

            (
                cell["name"].as_str().unwrap().to_owned(),
                dted::parse(&bytes).expect("a cell"),
            )
        })
        .collect()
}

#[test]
fn dted_cells_read_their_heights_and_tiles() {
    let fixture = fixture();
    let cells = cells(&fixture);
    let cell = |name: &Value| {
        &cells
            .iter()
            .find(|(n, _)| name == n.as_str())
            .expect("a cell of the fixture")
            .1
    };

    for given in fixture["dted"]["cells"].as_array().unwrap() {
        let (read, got) = (&given["read"], cell(&given["name"]));
        let header = [got.west, got.south, got.lon_interval, got.lat_interval];

        for (got, key) in header.iter().zip(["west", "south", "lonInterval", "latInterval"]) {
            assert!(same(*got, number(&read[key]), 1e-12), "{}: {key} {got}", given["name"]);
        }
        assert_eq!(
            (got.columns as u64, got.rows as u64),
            (read["columns"].as_u64().unwrap(), read["rows"].as_u64().unwrap())
        );

        let expected = read["heights"].as_array().unwrap();

        assert_eq!(got.heights.len(), expected.len(), "{}: its posts", given["name"]);
        for (k, (h, want)) in got.heights.iter().zip(expected).enumerate() {
            assert!(
                same(f64::from(*h), number(want), 0.0),
                "{}: post {k}: {h}, expected {want}",
                given["name"]
            );
        }
    }
    for error in fixture["dted"]["errors"].as_array().unwrap() {
        let got = dted::parse(&base64(error["bytes"].as_str().unwrap())).expect_err("not a cell");

        assert_eq!(
            format!("isard: {got}"),
            error["error"].as_str().unwrap(),
            "{}",
            error["name"]
        );
    }
    for at in fixture["dted"]["heights"].as_array().unwrap() {
        let got = cell(&at["cell"]).height(number(&at["lon"]), number(&at["lat"]));

        assert!(same(got, number(&at["height"]), 1e-3), "{at}: {got}");
    }
    for case in fixture["dted"]["tiles"].as_array().unwrap() {
        let tile = tile_of(case);
        let got = cell(&case["cell"]).tile(tile);

        check_tile(
            got.as_deref(),
            &case["tile"],
            &fixture,
            &format!("cell {} tile {tile:?}", case["cell"]),
        );
    }
    for url in fixture["dted"]["urls"].as_array().unwrap() {
        let name = url["url"].as_str().unwrap();

        assert_eq!(dted::is_dted(name), url["isDted"].as_bool().unwrap(), "{name}");
        assert_eq!(
            u64::from(dted::max_level(name)),
            url["maxZoom"].as_u64().unwrap(),
            "{name}"
        );
    }
}

/// A source's extent from the fixture's options
fn extent(case: &Value) -> Extent {
    let ring = |ring: &Value| {
        ring.as_array()
            .unwrap()
            .iter()
            .map(|p| DVec2::new(number(&p[0]), number(&p[1])))
            .collect()
    };
    let polygon = |rings: &Value| rings.as_array().unwrap().iter().map(ring).collect();
    let mask = &case["mask"];

    Extent {
        bounds: case["bounds"].as_array().map(|b| [0, 1, 2, 3].map(|k| number(&b[k]))),
        mask: match mask["type"].as_str() {
            Some("Polygon") => Some(vec![polygon(&mask["coordinates"])]),
            Some("MultiPolygon") => Some(mask["coordinates"].as_array().unwrap().iter().map(polygon).collect()),
            _ => None,
        },
    }
}

#[test]
fn a_source_covers_the_pixels_within_its_bounds_and_mask() {
    let fixture = fixture();

    for (k, case) in fixture["coverage"].as_array().unwrap().iter().enumerate() {
        let tile = tile_of(case);
        let got = composed::coverage(&extent(case), tile);
        let expected = &case["cover"];
        let runs = |pixels: &[u8]| {
            let mut runs: Vec<[usize; 2]> = Vec::new();

            for (i, &p) in pixels.iter().enumerate() {
                match runs.last_mut() {
                    Some([start, length]) if p == 1 && *start + *length == i => *length += 1,
                    _ if p == 1 => runs.push([i, 1]),
                    _ => {}
                }
            }
            runs
        };

        match got {
            Coverage::Everywhere => assert_eq!(expected, &Value::Bool(true), "case {k} {tile:?}"),
            Coverage::Nowhere => assert_eq!(expected, &Value::Bool(false), "case {k} {tile:?}"),
            Coverage::Pixels(pixels) => {
                let want: Vec<[usize; 2]> =
                    serde_json::from_value(expected.clone()).unwrap_or_else(|_| panic!("case {k}: {expected}"));

                assert_eq!(runs(&pixels), want, "case {k} {tile:?}");
            }
        }
    }
}

/// A grid of the fixture as the application's loader of a source, which records the tiles it was asked for
struct FixtureGrid {
    /// The source's index
    source: usize,
    /// The fixture's formula of the grid; none for a source of a constant height, whose loader is never called
    formula: Value,
    /// The tiles every source of the relief was asked for, in order
    loaded: Rc<RefCell<Vec<String>>>,
}

impl FixtureGrid {
    fn tile(&self, tile: TileId) -> Result<Vec<f32>, FetchFailure> {
        let grid = &self.formula;
        let key = format!("{}/{}/{}", tile.z, tile.x, tile.y);

        self.loaded.borrow_mut().push(format!("{} {key}", self.source));

        if grid["missing"].as_array().unwrap().iter().any(|m| m == key.as_str()) {
            return Err(FetchFailure::Missing);
        }

        let [a, b, c, d] = ["a", "b", "c", "d"].map(|k| number(&grid[k]));
        let nan_columns = grid["nanCols"].as_u64().unwrap() as usize;

        Ok((0..SIDE * SIDE)
            .map(|i| {
                let (row, column) = (i / SIDE, i % SIDE);

                if column < nan_columns {
                    f32::NAN
                } else {
                    (a + b * column as f64 + c * row as f64 + d * f64::from(tile.z)) as f32
                }
            })
            .collect())
    }
}

impl Tiles for FixtureGrid {
    fn image(&self, _: TileId, _: u32, _: &Abort) -> LocalFuture<Result<Image, FetchFailure>> {
        Box::pin(std::future::ready(Err(FetchFailure::Missing)))
    }

    fn heights(&self, tile: TileId, _: &Abort) -> LocalFuture<Result<Vec<f32>, FetchFailure>> {
        Box::pin(std::future::ready(self.tile(tile)))
    }
}

/// The relief of `sources`, each read by the fixture's grid it names, and the tiles they were asked for
fn relief(
    given: &[Value],
    sources: Vec<Source>,
    body: Body,
    grids: &Value,
) -> (Relief<Native>, Rc<RefCell<Vec<String>>>) {
    let loaded = Rc::new(RefCell::default());
    let loaders = given
        .iter()
        .enumerate()
        .map(|(source, options)| {
            TileLoader(Rc::new(FixtureGrid {
                source,
                formula: options["grid"].as_str().map_or(Value::Null, |name| grids[name].clone()),
                loaded: Rc::clone(&loaded),
            }))
        })
        .collect();
    let relief = Relief {
        options: TerrainOptions::default(),
        source: ReliefSource::new(sources, true, &body),
        body,
        geoid: false,
        loaders,
        file_grids: Vec::new(),
        credits: Vec::new(),
    };

    (relief, loaded)
}

/// The altitudes the sources of `relief` give for `tile`
fn altitudes(relief: &Relief<Native>, tile: TileId) -> Option<Vec<f32>> {
    let request = TileRequest {
        url: "",
        abort: &Abort::default(),
        responded: &Cell::new(false),
        reload: false,
        urgent: false,
        decoders: &(),
    };
    let downloads = Downloads {
        relief,
        request: &request,
    };

    now(relief.source.altitudes(tile, &downloads)).expect("no error")
}

/// A future that waits on nothing, run to its end
fn now<T>(future: impl Future<Output = T>) -> T {
    match std::pin::pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("the test's loaders answer at once"),
    }
}

#[test]
fn composed_reliefs_lay_each_source_over_those_before_it() {
    let fixture = fixture();
    // Consecutive cases with the same sources share one relief, as the TypeScript shared one loader
    let mut previous = None;

    for case in fixture["composed"].as_array().unwrap() {
        let given = case["sources"].as_array().unwrap();
        let sources = given
            .iter()
            .enumerate()
            .map(|(k, source)| Source {
                altitudes: source["height"]
                    .as_f64()
                    .map_or(Altitudes::Loader(k), Altitudes::Height),
                max_z: source["maxZoom"].as_u64().unwrap() as u8,
                extent: extent(source),
                mode: serde_json::from_value(source["mode"].clone()).unwrap_or(TerrainMode::Replace),
            })
            .collect();
        let body = Body {
            relief: (number(&case["below"]) + 800.0, 9000.0),
            ..Body::EARTH
        };
        let key = format!("{} {}", case["below"], case["sources"]);
        let (relief, loaded) = match previous.take() {
            Some((k, relief, loaded)) if k == key => (relief, loaded),
            _ => relief(given, sources, body, &fixture["grids"]),
        };
        let name = case["name"].as_str().unwrap();
        let got = altitudes(&relief, tile_of(case));
        let expected: Vec<String> = serde_json::from_value(case["loaded"].clone()).unwrap();

        assert_eq!(loaded.take(), expected, "{name}: the tiles asked for");
        check_tile(got.as_deref(), &case["tile"], &fixture, name);
        previous = Some((key, relief, loaded));
    }
}

/// Bytes of a base64 text (the fixture's DTED cells)
fn base64(text: &str) -> Vec<u8> {
    let value = |c: u8| match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        _ => 63,
    };
    let digits: Vec<u8> = text.bytes().filter(|&c| c != b'=').map(value).collect();

    digits
        .chunks(4)
        .flat_map(|chunk| {
            let n = chunk
                .iter()
                .enumerate()
                .fold(0u32, |n, (k, &d)| n | u32::from(d) << (18 - 6 * k));

            [(n >> 16) as u8, (n >> 8) as u8, n as u8]
                .into_iter()
                .take(chunk.len() - 1)
        })
        .collect()
}
