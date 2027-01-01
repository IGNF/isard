//! A square of Paris around the Louvre solved through its task (`fields::street_wind::download_and_solve`): the style
//! read for its vector tiles, the buildings read from a real tile, the flow solved round them.
//! `data/fields/openfreemap_buildings_14_8298_5636.pbf` is OpenFreeMap's tile 14/8298/5636 (© OpenStreetMap
//! contributors, Open Database License), recorded on 15 December 2026 with only its `building` layer kept.

use isard_layers::fields::street_wind::{StreetWindTask, download_and_solve, flows_from_words};
use isard_system::{Clock, Fetch, FetchError, Request};
use std::cell::RefCell;
use std::time::Duration;

const STYLE: &str = "https://tiles.test/style.json";
const TILE: &[u8] = include_bytes!("../data/fields/openfreemap_buildings_14_8298_5636.pbf");

/// The style and its one tile; no other tile
struct Served;

impl Fetch for Served {
    type Body = Vec<u8>;

    fn fetch(&self, request: &Request) -> impl Future<Output = Result<Option<Vec<u8>>, FetchError>> {
        let style = r#"{"version": 8, "sources": {"openmaptiles": {"type": "vector",
            "tiles": ["https://tiles.test/{z}/{x}/{y}.pbf"], "maxzoom": 14}}, "layers": []}"#;
        let body = match request.url.as_str() {
            STYLE => Some(style.as_bytes().to_vec()),
            "https://tiles.test/14/8298/5636.pbf" => Some(TILE.to_vec()),
            _ => None,
        };

        std::future::ready(Ok(body))
    }
}

impl Clock for Served {
    fn now(&self) -> f64 {
        0.0
    }

    async fn sleep(&self, _: Duration) {}
}

/// `download_and_solve` of a task served at once
fn solved<F>(served: &F, task: &StreetWindTask) -> Result<Box<[u64]>, String>
where
    F: Fetch<Body = Vec<u8>> + Clock,
{
    let input = task.to_bytes();
    let run = std::pin::pin!(download_and_solve(served, served, &input));

    match run.poll(&mut std::task::Context::from_waker(std::task::Waker::noop())) {
        std::task::Poll::Ready(words) => words,
        std::task::Poll::Pending => panic!("served at once"),
    }
}

/// How many cells of a task solved lie in a building
fn cells_in_a_building(words: &[u64]) -> usize {
    let (u, _) = flows_from_words(words).expect("its flows").east;

    u.iter().filter(|u| u.is_nan()).count()
}

/// A longitude and latitude in Mercator (0 to 1, y down)
fn mercator([longitude, latitude]: [f64; 2]) -> [f64; 2] {
    let y = latitude.to_radians().tan().asinh();

    [(longitude + 180.0) / 360.0, (1.0 - y / std::f64::consts::PI) / 2.0]
}

/// The square's cells across and down, 4 m each over 600 m
const SIDE: usize = 150;

#[test]
fn a_square_of_paris_is_solved_round_the_buildings_of_a_real_tile() {
    let ([west, north], [east, south]) = (mercator([2.3336, 48.8632]), mercator([2.3418, 48.8578]));
    let task = StreetWindTask {
        style: STYLE.to_owned(),
        layers: vec!["building".to_owned()],
        bounds: [west, north, east, south],
        size: (SIDE as u32, SIDE as u32),
        iterations: 300,
    };
    let flows = flows_from_words(&solved(&Served, &task).expect("a square solved")).expect("its flows");
    let (u, v) = &flows.east;
    // The cell at a longitude and latitude
    let cell = |[longitude, latitude]: [f64; 2]| {
        let [x, y] = mercator([longitude, latitude]);
        let column = ((x - west) / (east - west) * SIDE as f64) as usize;
        let row = ((y - north) / (south - north) * SIDE as f64) as usize;

        row * SIDE + column
    };
    let speed = |at: usize| f64::from(u[at].hypot(v[at]));
    let buildings = u.iter().filter(|u| u.is_nan()).count() as f64 / u.len() as f64;

    // Along the meridian 2.3380 from the Seine north across the Louvre's Cour Carrée (a wind of 1 m/s towards the east)
    let at = |latitude: f64| speed(cell([2.3380, latitude]));

    assert!(
        (0.2..0.4).contains(&buildings),
        "{buildings} of the cells in a building"
    );
    assert!(at(48.8583) > 0.9, "the Seine lets the wind through");
    assert!(
        at(48.8598).is_nan() && at(48.8611).is_nan(),
        "the courtyard's south and north wings are buildings"
    );
    assert!(at(48.8605) < 0.01, "the closed courtyard is calm");
    assert!(at(48.8619) > 1.1, "north of the wing the air goes faster than far away");
}

/// `Served`, but tile 14/8297/5636, whose answers are given in turn (nothing there after them), and with `none` the
/// other tile too; the requests of the tiles recorded
struct Failing {
    answers: RefCell<Vec<Result<Option<Vec<u8>>, FetchError>>>,
    none: bool,
    tiles: RefCell<Vec<Request>>,
}

impl Fetch for Failing {
    type Body = Vec<u8>;

    async fn fetch(&self, request: &Request) -> Result<Option<Vec<u8>>, FetchError> {
        if request.url == STYLE {
            return Served.fetch(request).await;
        }
        self.tiles.borrow_mut().push(request.clone());
        if request.url == "https://tiles.test/14/8297/5636.pbf" {
            return self.answers.borrow_mut().pop().unwrap_or(Ok(None));
        }
        if self.none {
            return Err(FetchError::Status(400));
        }

        Served.fetch(request).await
    }
}

impl Clock for Failing {
    fn now(&self) -> f64 {
        0.0
    }

    async fn sleep(&self, _: Duration) {}
}

/// A square across the edge of the tiles 14/8297/5636 and 14/8298/5636
fn across_two_tiles() -> StreetWindTask {
    let ([west, north], [east, south]) = (mercator([2.3270, 48.8632]), mercator([2.3350, 48.8578]));

    StreetWindTask {
        style: STYLE.to_owned(),
        layers: vec!["building".to_owned()],
        bounds: [west, north, east, south],
        size: (SIDE as u32, SIDE as u32),
        iterations: 10,
    }
}

#[test]
fn a_tile_that_fails_leaves_the_square_the_buildings_of_the_others() {
    let served = |answers: Vec<_>, none| Failing {
        answers: RefCell::new(answers),
        none,
        tiles: RefCell::default(),
    };
    let refused = served(vec![Err(FetchError::Status(400))], false);
    let words = solved(&refused, &across_two_tiles()).expect("solved without that tile");

    assert!(cells_in_a_building(&words) > 0);
    assert!(
        !flows_from_words(&words).unwrap().incomplete,
        "the same request again would fail alike"
    );
    // Each given up when its server hangs
    assert!(refused.tiles.borrow().iter().all(|request| request.timeout.is_some()));

    // Every tile failed: no square, asked for again later
    let none = served(vec![Err(FetchError::Status(400))], true);

    assert!(solved(&none, &across_two_tiles()).is_err());
}

#[test]
fn a_tile_whose_server_fails_a_moment_is_asked_again() {
    let served = Failing {
        answers: RefCell::new(vec![Ok(Some(TILE.to_vec())), Err(FetchError::Status(503))]),
        none: false,
        tiles: RefCell::default(),
    };

    solved(&served, &across_two_tiles()).expect("a square solved");
    assert!(served.answers.borrow().is_empty());
    assert_eq!(served.tiles.borrow().len(), 3, "two tiles, one asked twice");
}

#[test]
fn a_square_without_a_tile_whose_server_is_down_is_incomplete() {
    let served = Failing {
        answers: RefCell::new(vec![Err(FetchError::Status(500)); 10]),
        none: false,
        tiles: RefCell::default(),
    };
    let words = solved(&served, &across_two_tiles()).expect("solved without that tile");

    let flows = flows_from_words(&words).unwrap();

    assert!(flows.incomplete);
    assert!(
        flows.missing.contains("https://tiles.test/14/8297/5636.pbf"),
        "{}",
        flows.missing
    );
}

/// A `PMTiles` archive (version 3, nothing compressed) whose one tile, 0/0/0, is `tile`
fn archive_of(tile: &[u8]) -> Vec<u8> {
    let mut root = vec![1, 0, 1];
    let mut length = tile.len();

    while length >= 0x80 {
        root.push((length & 0x7f) as u8 | 0x80);
        length >>= 7;
    }
    root.push(length as u8);
    // Its offset, one more
    root.push(1);

    let metadata = b"{}";
    let after_root = 127 + root.len() as u64;
    let data = after_root + metadata.len() as u64;
    let mut out = b"PMTiles\x03".to_vec();

    for number in [
        127,
        root.len() as u64,
        after_root,
        metadata.len() as u64,
        data,
        0,
        data,
        tile.len() as u64,
        1,
        1,
        1,
    ] {
        out.extend(number.to_le_bytes());
    }
    // Clustered, its directories and its tiles uncompressed, vector tiles, levels 0 to 0
    out.extend([1, 1, 1, 1, 0, 0]);
    out.resize(127, 0);
    out.extend(&root);
    out.extend(metadata);
    out.extend(tile);

    out
}

/// A style whose source is a file of tiles, and the file, by ranges
struct FromAFile(Vec<u8>);

impl Fetch for FromAFile {
    type Body = Vec<u8>;

    #[expect(clippy::unused_async_trait_impl, reason = "answered at once")]
    async fn fetch(&self, request: &Request) -> Result<Option<Vec<u8>>, FetchError> {
        let style = r#"{"version": 8, "sources": {"planet": {"type": "vector",
            "url": "pmtiles://https://tiles.test/planet.pmtiles"}}, "layers": []}"#;

        Ok(match (request.url.as_str(), &request.range) {
            (STYLE, _) => Some(style.as_bytes().to_vec()),
            ("https://tiles.test/planet.pmtiles", Some(range)) => {
                let end = (range.end as usize).min(self.0.len());

                Some(self.0[(range.start as usize).min(end)..end].to_vec())
            }
            _ => None,
        })
    }
}

impl Clock for FromAFile {
    fn now(&self) -> f64 {
        0.0
    }

    async fn sleep(&self, _: Duration) {}
}

#[test]
fn the_buildings_of_a_style_whose_tiles_are_in_a_file_are_read_there() {
    let whole_world = StreetWindTask {
        bounds: [0.0, 0.0, 1.0, 1.0],
        ..across_two_tiles()
    };
    let words = solved(&FromAFile(archive_of(TILE)), &whole_world).expect("a square solved");

    assert!(cells_in_a_building(&words) > 0);
}
