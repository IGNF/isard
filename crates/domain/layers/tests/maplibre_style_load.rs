//! A vector basemap's style loaded, against what the SDK's TypeScript loader gave for the same styles
//! (`data/vector-style-sources.json`, recorded by a script removed with that loader): the styles the
//! visual tests recorded, served from their recordings, and small styles for the edges

mod common;

use common::gunzipped;
use isard_layers::maplibre_style::load::{LoadError, NoArchives, StyleInput, load_style};
use isard_system::{Fetch, FetchError, Request};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

/// The repository's root
const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");

/// The visual tests' recordings: a URL's body, 404 for a URL not recorded
struct Recorded(HashMap<String, String>);

impl Recorded {
    fn new() -> Self {
        let dir = format!("{ROOT}/tests/visual/fixtures");
        let manifest: Value =
            serde_json::from_str(&std::fs::read_to_string(format!("{dir}/manifest.json")).expect("the manifest"))
                .expect("JSON");
        let bodies = manifest
            .as_object()
            .expect("an object")
            .iter()
            .filter(|(_, r)| r["status"] == 200)
            .map(|(hash, r)| {
                (
                    r["url"].as_str().expect("a URL").to_owned(),
                    format!("tests/visual/fixtures/{hash}.gz"),
                )
            })
            .collect();

        Self(bodies)
    }
}

impl Fetch for Recorded {
    type Body = Vec<u8>;

    #[expect(clippy::unused_async_trait_impl, reason = "answered at once")]
    async fn fetch(&self, request: &Request) -> Result<Option<Vec<u8>>, FetchError> {
        let Some(file) = self.0.get(&request.url) else {
            return Ok(None);
        };
        Ok(Some(gunzipped(file)))
    }
}

/// A future whose every wait ends at once (the recordings are read on the spot), polled to its end
fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);

    match future.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(output) => output,
        Poll::Pending => panic!("a recording never waits"),
    }
}

/// The kind of an error, as the fixture names the TypeScript loader's
fn kind(error: &LoadError) -> &'static str {
    match error {
        LoadError::Fetch(..) | LoadError::Missing(_) => "fetch",
        LoadError::NotAStyle(_) => "not-a-style",
        LoadError::NotATileJson(_) => "not-a-tilejson",
        LoadError::SecondVectorSource(_) => "second-vector-source",
        LoadError::NoVectorSource => "no-vector-source",
        LoadError::NoTiles(_) => "no-tiles",
        LoadError::Archive(..) => "archive",
    }
}

#[test]
fn a_style_loads_as_the_typescript_loader_loaded_it() {
    let fixture: Value = serde_json::from_str(include_str!("../data/vector-style-sources.json")).expect("the fixture");
    let fetch = Recorded::new();

    for case in fixture["cases"].as_array().expect("cases") {
        let name = &case["name"];
        let input = match case["url"].as_str() {
            Some(url) => StyleInput::Url(url),
            None => StyleInput::Text(case["style"].as_str().expect("a style's text")),
        };
        let got = match block_on(load_style(&fetch, &NoArchives, input)) {
            Ok(loaded) => {
                let style: Value = serde_json::from_str(&loaded.style.to_string()).expect("the style written back");
                let layers: Vec<&Value> = style["layers"]
                    .as_array()
                    .expect("layers")
                    .iter()
                    .map(|l| &l["id"])
                    .collect();
                let rasters: Vec<Value> = loaded
                    .rasters
                    .iter()
                    .map(|r| json!({ "source": r.name, "tiles": r.tiles, "maxzoom": r.max_zoom, "tileSize": r.tile_size }))
                    .collect();

                json!({ "tiles": loaded.tiles, "maxzoom": loaded.max_zoom, "rasters": rasters, "layers": layers })
            }
            Err(error) => json!({ "error": kind(&error) }),
        };

        assert_eq!(got, case["expected"], "{name}");
    }
}

/// The documents of a network, by URL (404 for the others)
struct Documents(HashMap<&'static str, &'static str>);

impl Fetch for Documents {
    type Body = Vec<u8>;

    #[expect(clippy::unused_async_trait_impl, reason = "answered at once")]
    async fn fetch(&self, request: &Request) -> Result<Option<Vec<u8>>, FetchError> {
        assert!(
            request.timeout.is_some(),
            "a server that never answers is given up: {}",
            request.url
        );

        Ok(self.0.get(request.url.as_str()).map(|body| body.as_bytes().to_vec()))
    }
}

#[test]
fn a_raster_source_s_tilejson_is_read_and_one_that_fails_leaves_only_its_layers_out() {
    let style = r#"{"version":8,"sources":{
        "t":{"type":"vector","tiles":["t/{z}/{x}/{y}"]},
        "hills":{"type":"raster","url":"https://a/hills.json","maxzoom":9},
        "gone":{"type":"raster","url":"https://a/gone.json"}
    },"layers":[
        {"id":"hills","type":"raster","source":"hills"},
        {"id":"gone","type":"raster","source":"gone"},
        {"id":"water","type":"fill","source":"t"}
    ]}"#;
    let documents = Documents(HashMap::from([(
        "https://a/hills.json",
        r#"{"tilejson":"3.0.0","tiles":["https://a/{z}/{x}/{y}.png"],"maxzoom":12,"tileSize":256}"#,
    )]));
    let loaded = block_on(load_style(&documents, &NoArchives, StyleInput::Text(style))).expect("loaded");
    let [hills] = loaded.rasters.as_slice() else {
        panic!("one raster source, not {:?}", loaded.rasters);
    };

    // The source's own level before its TileJSON's
    assert_eq!(
        (hills.tiles.as_str(), hills.max_zoom, hills.tile_size),
        ("https://a/{z}/{x}/{y}.png", 9, 256)
    );
    assert_eq!(loaded.unread, [LoadError::Missing("https://a/gone.json".to_owned())]);
    assert_eq!(loaded.layers().len(), 2);
}

#[test]
fn a_vector_source_after_the_first_is_said_to_be_left_out() {
    let style = r#"{"version": 8, "sources": {
        "a": {"type": "vector", "tiles": ["https://a/{z}/{x}/{y}"]},
        "b": {"type": "vector", "tiles": ["https://b/{z}/{x}/{y}"]}
    }, "layers": []}"#;
    let loaded = block_on(load_style(&Recorded::new(), &NoArchives, StyleInput::Text(style))).expect("the style");

    assert_eq!(loaded.source, "a");
    assert_eq!(loaded.unread, [LoadError::SecondVectorSource("b".to_owned())]);
}

#[test]
fn rows_counted_from_the_south_are_asked_for_so() {
    // `"scheme": "tms"`, of the source or of its TileJSON, the source's first
    let of = |source: &str| {
        let style = format!(r#"{{"version":8,"sources":{{"t":{source}}},"layers":[]}}"#);
        let documents = Documents(HashMap::from([(
            "https://a/tms.json",
            r#"{"tiles":["https://a/{z}/{x}/{y}.pbf"],"scheme":"tms"}"#,
        )]));

        block_on(load_style(&documents, &NoArchives, StyleInput::Text(&style)))
            .expect("loaded")
            .tiles
    };

    assert_eq!(
        of(r#"{"type":"vector","tiles":["t/{z}/{x}/{y}"],"scheme":"tms"}"#),
        "t/{z}/{x}/{-y}"
    );
    assert_eq!(
        of(r#"{"type":"vector","url":"https://a/tms.json"}"#),
        "https://a/{z}/{x}/{-y}.pbf"
    );
    assert_eq!(
        of(r#"{"type":"vector","url":"https://a/tms.json","scheme":"xyz"}"#),
        "https://a/{z}/{x}/{y}.pbf"
    );
}

#[test]
fn a_style_keeps_its_other_keys() {
    let text = r#"{"version":8,"glyphs":"g/{fontstack}/{range}.pbf","sources":{"t":{"type":"vector","tiles":["t/{z}/{x}/{y}"]}},"layers":[]}"#;
    let loaded = block_on(load_style(
        &Recorded(HashMap::new()),
        &NoArchives,
        StyleInput::Text(text),
    ))
    .expect("loaded");

    assert_eq!(loaded.style.to_string(), text);
    assert_eq!(loaded.source, "t");
}

/// A JSON value its numbers all floats: `-2.0` and `-2` are the same number to JavaScript
fn numbers_as_floats(value: &Value) -> Value {
    match value {
        Value::Number(n) => json!(n.as_f64()),
        Value::Array(items) => items.iter().map(numbers_as_floats).collect(),
        Value::Object(entries) => entries.iter().map(|(k, v)| (k.clone(), numbers_as_floats(v))).collect(),
        other => other.clone(),
    }
}

#[test]
fn a_recorded_style_is_written_back_as_it_was_read() {
    let fetch = Recorded::new();

    for url in [
        "https://tiles.openfreemap.org/styles/positron",
        "https://tiles.openfreemap.org/styles/liberty",
        "https://data.geopf.fr/annexes/ressources/vectorTiles/styles/PLAN.IGN/gris.json",
    ] {
        let loaded = block_on(load_style(&fetch, &NoArchives, StyleInput::Url(url))).expect("loaded");
        let original: Value = serde_json::from_slice(
            &block_on(fetch.fetch(&Request::new(url)))
                .expect("fetched")
                .expect("a body"),
        )
        .expect("JSON");
        let written: Value = serde_json::from_str(&loaded.style.to_string()).expect("written back");
        let kept: Vec<&Value> = written["layers"].as_array().expect("layers").iter().collect();
        let originals: Vec<&Value> = original["layers"]
            .as_array()
            .expect("layers")
            .iter()
            .filter(|l| kept.iter().any(|k| k["id"] == l["id"]))
            .collect();

        for (a, b) in kept.iter().zip(&originals) {
            assert_eq!(numbers_as_floats(a), numbers_as_floats(b), "{url}");
        }
        assert_eq!(written["sources"], original["sources"], "{url}");
    }
}
