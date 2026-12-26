//! From a basemap's style to its layers: the style layers a vector layer draws, the sprites loaded and the labels'
//! style, against what the page made of them in TypeScript (`tests/fixtures/style-layers.json`, recorded by the SDK's
//! `style-layers.test.ts`, which the page still passes)

use isard_layers::city::RoofMode;
use isard_layers::maplibre_style::json::Json;
use isard_layers::maplibre_style::load::{LoadedStyle, NoArchives, StyleInput, load_style};
use isard_layers::maplibre_style::sprites::{Sheet, load_sprites};
use isard_layers::vector_tiles::layer::{VectorTileLayer, drawn_layers, shows_icons};
use isard_system::{Fetch, FetchError, Request};
use std::cell::RefCell;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

fn fixture() -> Json {
    let path = format!(
        "{}/../../../tests/fixtures/style-layers.json",
        env!("CARGO_MANIFEST_DIR")
    );

    Json::parse(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// How a server answers a file asked
type Answer = Result<Option<Vec<u8>>, FetchError>;

/// A server: its answer to each URL, the URLs asked kept in their order
struct Server<F: Fn(&str) -> Answer> {
    answer: F,
    asked: RefCell<Vec<String>>,
}

impl<F: Fn(&str) -> Answer> Server<F> {
    fn new(answer: F) -> Self {
        Self {
            answer,
            asked: RefCell::default(),
        }
    }
}

impl<F: Fn(&str) -> Answer> Fetch for Server<F> {
    type Body = Vec<u8>;

    /// Answered at the second poll, as a network never answers at once: what is asked together is all asked first
    async fn fetch(&self, request: &Request) -> Answer {
        let mut waited = false;

        self.asked.borrow_mut().push(request.url.clone());
        std::future::poll_fn(|_| {
            if waited {
                Poll::Ready(())
            } else {
                waited = true;
                Poll::Pending
            }
        })
        .await;

        (self.answer)(&request.url)
    }
}

/// How many polls `future` takes, and what it gives
fn polled<F: Future>(future: F) -> (usize, F::Output) {
    let mut future = pin!(future);
    let mut context = Context::from_waker(Waker::noop());

    (1..100)
        .find_map(|polls| match future.as_mut().poll(&mut context) {
            Poll::Ready(output) => Some((polls, output)),
            Poll::Pending => None,
        })
        .expect("done within 100 polls")
}

/// The style of a case, loaded: it names its tiles, so that nothing is fetched
fn loaded_style(case: &Json) -> LoadedStyle {
    let text = case.get("style").unwrap().to_string();
    let server = Server::new(|_| Ok(None));

    polled(load_style(&server, &NoArchives, StyleInput::Text(&text)))
        .1
        .unwrap()
}

/// Whether the application of a case keeps `layer` (its `keep`: their ids, null for all)
fn keeps(case: &Json, layer: &Json) -> bool {
    match case.get("keep").and_then(Json::as_array) {
        Some(ids) => ids
            .iter()
            .any(|id| id.as_str() == layer.get("id").and_then(Json::as_str)),
        None => true,
    }
}

fn is_true(case: &Json, key: &str) -> bool {
    matches!(case.get(key), Some(Json::Bool(true)))
}

/// A sheet of one pixel, whatever the file
fn one_pixel() -> Sheet {
    Sheet {
        width: 1,
        height: 1,
        rgba: vec![0; 4],
    }
}

#[test]
fn the_layers_drawn_are_the_page_s() {
    let fixture = fixture();
    let cases = fixture.get("layers").and_then(Json::as_array).unwrap();

    assert_eq!(cases.len(), 5);
    for case in cases {
        let name = case.get("name").and_then(Json::as_str).unwrap();
        let loaded = loaded_style(case);
        let loaded = if is_true(case, "flatBuildings") {
            loaded.with_flat_buildings()
        } else {
            loaded
        };
        let extra = case.get("extraLayers").and_then(Json::as_array).unwrap();
        let drawn = drawn_layers(&loaded, |_, layer| keeps(case, layer), extra);
        let all: Vec<&Json> = loaded.layers().iter().chain(extra).collect();
        let layers: Vec<Json> = drawn.iter().map(|&(_, layer)| layer.clone()).collect();

        assert_eq!(
            Json::Array(layers).to_string(),
            case.get("drawn").unwrap().to_string(),
            "{name}"
        );
        assert!(
            drawn.iter().all(|&(place, layer)| all[place] == layer),
            "{name}: places"
        );

        // The native application's layer draws the same, its own layers apart
        let of_style = VectorTileLayer::of_style(&loaded, |_, layer| keeps(case, layer), RoofMode::Data);
        let without_extra = drawn.iter().filter(|(place, _)| *place < loaded.layers().len());

        assert_eq!(of_style.rules().unwrap().len(), without_extra.count(), "{name}: rules");
    }
}

#[test]
fn the_labels_style_and_the_files_it_asks_are_the_page_s() {
    let fixture = fixture();
    let cases = fixture.get("labels").and_then(Json::as_array).unwrap();

    assert_eq!(cases.len(), 7);
    for case in cases {
        let name = case.get("name").and_then(Json::as_str).unwrap();
        let expected = case.get("labels").unwrap();
        let loaded = loaded_style(case);
        let server = Server::new(|url| {
            Ok(case
                .get("files")
                .and_then(|files| files.get(url))
                .map(|file| file.to_string().into_bytes()))
        });
        let sprite = loaded.style.get("sprite").filter(|_| shows_icons(&loaded));
        let (_, sprites) = polled(load_sprites(
            &server,
            sprite.unwrap_or(&Json::Null),
            is_true(case, "highDensity"),
            async |_| Some(one_pixel()),
        ));
        let mut asked = server.asked.take();

        asked.sort_unstable();
        asked.dedup();

        let expected_files: Vec<&str> = case
            .get("asked")
            .and_then(Json::as_array)
            .unwrap()
            .iter()
            .filter_map(Json::as_str)
            .collect();

        assert_eq!(asked, expected_files, "{name}: files asked");

        let keep = |_: usize, layer: &Json| keeps(case, layer);
        let labels = VectorTileLayer::labels_of_style(&loaded, keep, &sprites, is_true(case, "roofs"));
        let labels = Json::parse(&labels).unwrap();

        for key in ["glyphs", "layers", "sprites", "roofs"] {
            assert_eq!(
                labels.get(key).map(Json::to_string),
                expected.get(key).map(Json::to_string),
                "{name}: {key}"
            );
        }
    }
}

/// The ids of the sprites loaded on a high-density screen from a server answering `answer`, how many polls they took
/// and the files asked
fn loaded_from(sprite: &str, answer: impl Fn(&str) -> Answer) -> (Vec<String>, usize, Vec<String>) {
    let server = Server::new(answer);
    let sprite = Json::parse(sprite).unwrap();
    let decode = async |png: Vec<u8>| (png != b"not an image").then(one_pixel);
    let (polls, sprites) = polled(load_sprites(&server, &sprite, true, decode));

    (
        sprites.into_iter().map(|sprite| sprite.id).collect(),
        polls,
        server.asked.take(),
    )
}

#[test]
fn every_file_of_a_style_s_sprites_is_asked_at_once() {
    let sprite = r#"[{"id":"a","url":"https://s/a"},{"id":"b","url":"https://s/b"}]"#;
    let (ids, polls, asked) = loaded_from(sprite, |_| Ok(Some(b"{}".to_vec())));

    assert_eq!(ids, ["a", "b"]);
    assert_eq!(asked.len(), 4);
    // One round trip for the four
    assert_eq!(polls, 2);
}

#[test]
fn the_plain_files_are_asked_once_the_server_has_not_the_dense_ones_not_when_it_does_not_answer() {
    let dense_or = |url: &str, dense: Answer| {
        if url.contains("@2x") {
            dense
        } else {
            Ok(Some(b"{}".to_vec()))
        }
    };
    let (ids, _, asked) = loaded_from(r#""https://s/a""#, |url| dense_or(url, Err(FetchError::Status(500))));

    // An error status is not asked again before the plain files
    assert_eq!((ids.len(), asked.len()), (1, 4));

    let (ids, _, asked) = loaded_from(r#""https://s/a""#, |url| {
        dense_or(url, Err(FetchError::Network("reset".to_owned())))
    });

    assert_eq!((ids.len(), asked.len()), (0, 2));

    // Nor for a sheet that is not an image
    let (ids, _, asked) = loaded_from(r#""https://s/a""#, |url| {
        Ok(Some(if url.ends_with("png") {
            b"not an image".to_vec()
        } else {
            b"{}".to_vec()
        }))
    });

    assert_eq!((ids.len(), asked.len()), (0, 2));
}
