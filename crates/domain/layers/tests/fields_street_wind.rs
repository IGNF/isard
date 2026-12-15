//! A square of Paris around the Louvre solved through its task (`fields::street_wind::download_and_solve`): the style
//! read for its vector tiles, the buildings read from a real tile, the flow solved round them.
//! `data/fields/openfreemap_buildings_14_8298_5636.pbf` is OpenFreeMap's tile 14/8298/5636 (© OpenStreetMap
//! contributors, Open Database License), recorded on 15 December 2026 with only its `building` layer kept.

use isard_layers::fields::street_wind::{StreetWindTask, download_and_solve, flows_from_words};
use isard_system::{Fetch, FetchError, Request};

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
    let input = task.to_bytes();
    let run = std::pin::pin!(download_and_solve(&Served, &input));
    let std::task::Poll::Ready(words) = run.poll(&mut std::task::Context::from_waker(std::task::Waker::noop())) else {
        panic!("served at once");
    };
    let flows = flows_from_words(&words.expect("a square solved")).expect("its flows");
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
