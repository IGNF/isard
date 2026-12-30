//! The label candidates against the workers' job they replaced (`tests/fixtures/label-candidates.json`, written
//! from that job, `worker/labels.ts`, by a script deleted with it): the same tiles of the
//! `vector-3d` and `vector` examples with their styles, the glyph ranges the visual tests recorded measuring the texts
//! along lines, and every label's text, place and style values (along lines, those whose text fits on its line, as
//! `MapLibre` places them).

mod common;

use common::gunzipped;
use glam::DVec2;
use isard_layers::labels::candidates::{Candidate, LabelStyle, LabelTile, Overlap, Size, candidates};
use isard_layers::labels::glyphs;
use isard_layers::labels::placement::{LABEL_FLOATS, QUAD_FLOATS};
use isard_layers::labels::tile::{GlyphRanges, TileLabels};
use isard_layers::maplibre_style::color::parse_css_color;
use isard_layers::maplibre_style::expression::{Compiler, Context, NoProperties};
use isard_layers::maplibre_style::json::Json;
use isard_layers::mvt::writer::LayerWriter;
use isard_layers::mvt::{self, GeometryType, TileLayer};
use isard_system::{Clock, Fetch, FetchError, IntoBytes, Request};
use serde_json::Value;
use std::collections::HashMap;
use std::pin::pin;
use std::task::{Poll, Waker};
use std::time::Duration;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
/// Degrees two places may differ by (f64 both sides: the same operations)
const DEGREES: f64 = 1e-9;

/// The visual tests' recordings, by URL
struct Recorded(HashMap<String, String>);

impl Recorded {
    fn new() -> Self {
        let manifest: Value = serde_json::from_str(
            &std::fs::read_to_string(format!("{ROOT}/tests/visual/fixtures/manifest.json")).unwrap(),
        )
        .unwrap();
        let files = manifest
            .as_object()
            .unwrap()
            .iter()
            .filter(|(_, entry)| entry.get("range").is_none())
            .map(|(key, entry)| {
                (
                    entry["url"].as_str().unwrap().to_owned(),
                    format!("tests/visual/fixtures/{key}.gz"),
                )
            })
            .collect();

        Self(files)
    }

    fn bytes(&self, url: &str) -> Option<Vec<u8>> {
        Some(gunzipped(self.0.get(url)?))
    }
}

impl Fetch for Recorded {
    type Body = Vec<u8>;

    #[expect(clippy::unused_async_trait_impl, reason = "answered at once")]
    async fn fetch(&self, request: &Request) -> Result<Option<Vec<u8>>, FetchError> {
        Ok(self.bytes(&request.url))
    }
}

impl Clock for Recorded {
    fn now(&self) -> f64 {
        0.0
    }

    async fn sleep(&self, _: Duration) {}
}

/// A future whose every wait ends at once (the recordings are read on the spot), polled to its end
fn block_on<F: Future>(future: F) -> F::Output {
    match pin!(future).poll(&mut std::task::Context::from_waker(Waker::noop())) {
        Poll::Ready(output) => output,
        Poll::Pending => panic!("a recording never waits"),
    }
}

fn close(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() <= tolerance * (1.0 + b.abs())
}

/// The fixture's size (a number, zoom stops, or a legacy function) at a zoom
fn size_at(size: &Value, zoom: f64) -> f64 {
    if let Some(n) = size.as_f64() {
        return n;
    }

    let json = Json::parse(&size.to_string()).unwrap();
    let mut compiler = Compiler::default();

    if let Some(stops) = size.as_array() {
        // Stops as the engine reads them: linear between them, the ends held
        let stops: Vec<[f64; 2]> = stops
            .iter()
            .map(|s| [s[0].as_f64().unwrap(), s[1].as_f64().unwrap()])
            .collect();
        let i = stops.iter().position(|s| s[0] > zoom).unwrap_or(stops.len());

        return match i {
            0 => stops[0][1],
            i if i == stops.len() => stops[i - 1][1],
            i => {
                let ([z0, v0], [z1, v1]) = (stops[i - 1], stops[i]);

                v0 + (v1 - v0) * (zoom - z0) / (z1 - z0)
            }
        };
    }

    let ctx = Context {
        zoom,
        geometry_type: GeometryType::Unknown,
        id: None,
        properties: &NoProperties,
    };

    compiler.value(&json).evaluate(&ctx).number()
}

fn same_size(what: &str, got: &Size, expected: &Value, zoom: f64) {
    let values = match got {
        Size::Fixed(n) => vec![[zoom, *n]],
        Size::Stops(stops) => stops.clone(),
    };

    for [z, value] in values {
        assert!(
            close(value, size_at(expected, z), 1e-9),
            "{what}: {got:?} against {expected} at {z}"
        );
    }
}

fn same_color(what: &str, got: [f64; 4], expected: &Value) {
    let expected = parse_css_color(expected.as_str().unwrap()).unwrap().0;

    assert!(
        got.iter().zip(expected).all(|(g, e)| (g - e).abs() < 2e-3),
        "{what}: {got:?} against {expected:?}"
    );
}

fn overlap(v: &Value) -> Overlap {
    match v {
        Value::Bool(true) => Overlap::Always,
        Value::String(s) if s == "allow" => Overlap::Allow,
        Value::String(s) if s == "ignore" => Overlap::Ignore,
        _ => Overlap::Never,
    }
}

fn numbers(v: &Value) -> Vec<f64> {
    v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect()
}

fn same_label(what: &str, got: &Candidate, e: &Value, zoom: f64) {
    let number = |key: &str| e[key].as_f64().unwrap();

    assert_eq!(got.text, e["text"].as_str().unwrap(), "{what}");
    assert_eq!(got.layer as u64, e["layer"].as_u64().unwrap(), "{what}");
    assert!(
        close(got.at.x, number("lon"), DEGREES) && close(got.at.y, number("lat"), DEGREES),
        "{what}: {:?}",
        got.at
    );
    assert_eq!(got.along.is_some(), e.get("along").is_some(), "{what}: along");
    if let Some(along) = got.along {
        let expected = numbers(&e["along"]);

        assert!(
            close(along.x, expected[0], 1e-6) && close(along.y, expected[1], 1e-6),
            "{what}: along {along:?}"
        );
    }
    assert_eq!(got.path.is_some(), e.get("path").is_some(), "{what}: path");
    if let Some(path) = &got.path {
        let expected = numbers(&e["path"]);
        let flat: Vec<f64> = path.iter().flat_map(|p| [p.x, p.y]).collect();

        assert_eq!(flat.len(), expected.len(), "{what}: path");
        assert!(
            flat.iter().zip(&expected).all(|(a, b)| close(*a, *b, DEGREES)),
            "{what}: path"
        );
    }
    assert_eq!(got.text_along, e.get("textAlong").is_some(), "{what}: textAlong");
    assert_eq!(
        got.text_optional,
        e.get("textOptional").is_some(),
        "{what}: textOptional"
    );
    assert_eq!(got.repeat, e.get("repeat").and_then(Value::as_f64), "{what}: repeat");
    assert_eq!(got.height, e.get("height").and_then(Value::as_f64), "{what}: height");
    assert_eq!(got.font, e["font"].as_str().unwrap(), "{what}: font");
    same_size(&format!("{what}: size"), &got.size, &e["size"], zoom);
    same_color(&format!("{what}: color"), got.color.0, &e["color"]);
    same_color(&format!("{what}: halo color"), got.halo_color.0, &e["haloColor"]);
    assert_eq!(got.halo_width, number("haloWidth"), "{what}: halo width");
    assert_eq!(got.anchor, e["anchor"].as_str().unwrap(), "{what}: anchor");
    assert_eq!(got.offset.to_vec(), numbers(&e["offset"]), "{what}: offset");
    assert_eq!(
        (got.max_width, got.line_height),
        (number("maxWidth"), number("lineHeight")),
        "{what}"
    );
    assert_eq!(got.overlap, overlap(&e["overlap"]), "{what}: overlap");
    assert_eq!(got.icon.is_some(), e.get("icon").is_some(), "{what}: icon");
    if let Some(icon) = &got.icon {
        let i = &e["icon"];

        assert_eq!(icon.image, i["image"].as_str().unwrap(), "{what}: icon");
        same_size(&format!("{what}: icon size"), &icon.size, &i["size"], zoom);
        assert_eq!(icon.anchor, i["anchor"].as_str().unwrap(), "{what}: icon anchor");
        assert_eq!(icon.offset.to_vec(), numbers(&i["offset"]), "{what}: icon offset");
        assert_eq!(icon.rotate, i["rotate"].as_f64().unwrap(), "{what}: icon rotate");
        assert_eq!(icon.with_map, i["alignment"] == "map", "{what}: icon alignment");
        assert_eq!(icon.overlap, overlap(&i["overlap"]), "{what}: icon overlap");
        assert_eq!(icon.optional, i["optional"].as_bool().unwrap(), "{what}: icon optional");
        assert_eq!(icon.fit, i["fit"].as_str().unwrap(), "{what}: icon fit");
        assert_eq!(icon.padding.to_vec(), numbers(&i["padding"]), "{what}: icon padding");
        same_color(&format!("{what}: icon color"), icon.color.0, &i["color"]);
        assert_eq!(icon.opacity, i["opacity"].as_f64().unwrap(), "{what}: icon opacity");
    }
}

/// A tile's labels, their glyph ranges fetched first when its texts lack some: the worker's first tiles of a font
/// label twice
async fn label_with_glyphs<F: Fetch<Body: IntoBytes>>(
    (fetch, clock): (&F, &impl Clock),
    glyphs: &GlyphRanges,
    style: &LabelStyle,
    layers: &[TileLayer],
    tile: &LabelTile,
) -> TileLabels {
    let (labels, missing) = glyphs.label(style, layers, tile, None, clock.now());

    if missing.is_empty() {
        return labels;
    }
    assert_eq!(glyphs.load(fetch, clock, &missing).await, [""; 0]);

    glyphs.label(style, layers, tile, None, clock.now()).0
}

/// A tile's labels along lines (`got`) against the job's (`expected`, all of the tile's). The job also kept the anchors
/// where the text does not fit on its line both sides (`MapLibre`'s `resample` leaves them out, and labels such a line's
/// middle instead): the others must be as the job's. How many of the job's are kept, how many left out, and how many
/// middles are labelled instead
fn check_along_lines(
    what: &str,
    (got, expected): (&[Candidate], &[Value]),
    style_json: &str,
    tile: &LabelTile,
    advance: impl Fn(&str, char) -> Option<f64>,
) -> [usize; 3] {
    let along: Vec<&Candidate> = got.iter().filter(|g| g.along.is_some()).collect();
    let expected_along: Vec<&Value> = expected.iter().filter(|e| e.get("along").is_some()).collect();
    let is_at = |g: &Candidate, e: &Value| {
        e["text"] == g.text.as_str()
            && e["layer"].as_u64() == Some(g.layer as u64)
            && close(g.at.x, e["lon"].as_f64().unwrap(), DEGREES)
            && close(g.at.y, e["lat"].as_f64().unwrap(), DEGREES)
    };
    // How long a label of the job is, and the line it recorded around it, as much on both sides (CSS pixels, a tile
    // 512 across at its level). The text at its size at zoom 18, as `MapLibre` places it, its letters spaced
    let style: Value = serde_json::from_str(style_json).unwrap();
    let text_length = |e: &Value| {
        let layout = &style["layers"][e["layer"].as_u64().unwrap() as usize]["layout"];
        let spacing = layout["text-letter-spacing"].as_f64().unwrap_or(0.0);
        let font = e["font"].as_str().unwrap();
        let ems: f64 = e["text"]
            .as_str()
            .unwrap()
            .chars()
            .map(|c| advance(font, c).expect("a recorded glyph") / 24.0 + spacing)
            .sum();

        ems * size_at(&e["size"], 18.0)
    };
    let line_length = |e: &Value| {
        let world = 512.0 * tile.zoom.exp2();
        let points: Vec<DVec2> = numbers(&e["path"])
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[lon, lat]| isard_geodesy::crs::mercator(lon, lat) * world)
            .collect();

        points.windows(2).map(|p| (p[1] - p[0]).length()).sum::<f64>()
    };
    let mut missing: Vec<&Value> = Vec::new();

    for (i, e) in expected_along.iter().enumerate() {
        let text = e["text"].as_str().unwrap();
        let found = along.iter().find(|g| is_at(g, e));

        if let Some(g) = found {
            same_label(&format!("{what} along {i} {text:?}"), g, e, tile.zoom);
        } else {
            missing.push(e);
        }
        // An icon alone is always kept; the line around a shield, drawn upright, was not recorded
        if text.is_empty() {
            assert!(found.is_some(), "{what} along {i}: an icon lost");
        } else if e.get("path").is_some() {
            let (text_length, line_length) = (text_length(e), line_length(e));

            assert_eq!(
                found.is_some(),
                text_length <= line_length,
                "{what} along {i} {text:?}: {text_length} px on {line_length} px"
            );
        }
    }

    let extra: Vec<&&Candidate> = along
        .iter()
        .filter(|g| !expected_along.iter().any(|e| is_at(g, e)))
        .collect();

    // One of its own is the middle of a line whose anchors the text did not fit at
    for g in &extra {
        assert!(
            missing
                .iter()
                .any(|e| e["text"] == g.text.as_str() && e["layer"].as_u64() == Some(g.layer as u64)),
            "{what}: {:?} at {}, which the job had not",
            g.text,
            g.at
        );
    }

    let kept = expected_along.len() - missing.len();

    assert_eq!(along.len(), kept + extra.len(), "{what}: one label twice");

    [kept, missing.len(), extra.len()]
}

#[test]
fn tiles_are_labelled_as_the_workers_labelled_them() {
    let fixture: Value =
        serde_json::from_str(&std::fs::read_to_string(format!("{ROOT}/tests/fixtures/label-candidates.json")).unwrap())
            .unwrap();
    let recorded = Recorded::new();
    let template = fixture["tiles"].as_str().unwrap();
    let mut counts = Vec::new();

    for case in fixture["cases"].as_array().unwrap() {
        let style_json = String::from_utf8(recorded.bytes(case["style"].as_str().unwrap()).unwrap()).unwrap();
        let style = Json::parse(&style_json).unwrap();
        let glyphs_url = style.get("glyphs").and_then(Json::as_str).unwrap().to_owned();
        let labels = LabelStyle::from_json(&style);
        let t = numbers(&case["tile"]);
        let (z, x, y) = (t[0] as u32, t[1] as u32, t[2] as u32);
        let url = template
            .replace("{z}", &z.to_string())
            .replace("{x}", &x.to_string())
            .replace("{y}", &y.to_string());
        let layers = mvt::decode(&recorded.bytes(&url).unwrap(), |name| labels.reads(name)).unwrap();
        let tile = LabelTile {
            z,
            x,
            y,
            zoom: case["zoom"].as_f64().unwrap(),
            roofs: case["roofs"].as_bool().unwrap(),
        };
        // Each range of each font read once, as the job's measures read them: none for a range not recorded
        let mut ranges: HashMap<String, HashMap<u32, f64>> = HashMap::new();
        let mut advance_of = |font: &str, c: char| {
            let start = u32::from(c) / 256 * 256;
            let url = glyphs_url
                .replace("{fontstack}", &font.replace(' ', "%20"))
                .replace("{range}", &format!("{start}-{}", start + 255));
            let range = ranges.entry(url.clone()).or_insert_with(|| {
                recorded.bytes(&url).map_or_else(HashMap::new, |bytes| {
                    glyphs::read(&bytes)
                        .unwrap()
                        .into_iter()
                        .map(|g| (g.id, f64::from(g.advance)))
                        .collect()
                })
            });

            range.get(&u32::from(c)).copied()
        };
        // The ranges read before, the closure given to `candidates` borrowing them alone
        for label in case["labels"].as_array().unwrap() {
            for c in label["text"].as_str().unwrap().chars() {
                advance_of(label["font"].as_str().unwrap(), c);
            }
        }

        let advance = |font: &str, c: char| {
            let start = u32::from(c) / 256 * 256;
            let url = glyphs_url
                .replace("{fontstack}", &font.replace(' ', "%20"))
                .replace("{range}", &format!("{start}-{}", start + 255));

            ranges.get(&url).and_then(|r| r.get(&u32::from(c))).copied()
        };
        let got = candidates(&labels, &layers, &tile, advance);
        let expected = case["labels"].as_array().unwrap();
        let what = format!("{} {url} at {}", case["style"], tile.zoom);

        // The labels at points as the job's, in its order
        let points: Vec<&Candidate> = got.iter().filter(|g| g.along.is_none()).collect();
        let expected_points: Vec<&Value> = expected.iter().filter(|e| e.get("along").is_none()).collect();

        assert_eq!(
            points.len(),
            expected_points.len(),
            "{what}: {:?}",
            points.iter().map(|l| &l.text).collect::<Vec<_>>()
        );
        for (i, (g, e)) in points.iter().zip(expected_points).enumerate() {
            same_label(&format!("{what} label {i} {:?}", g.text), g, e, tile.zoom);
        }

        counts.push(check_along_lines(&what, (&got, expected), &style_json, &tile, advance));
    }

    // The job's labels along lines kept, those left out, and the middles of lines labelled instead: in each of
    // the first two cases, 4 of those left out are shields, whose line is not recorded
    assert_eq!(counts, [[813, 186, 44], [24, 28, 2], [7, 2, 0], [5, 8, 0]]);
}

#[test]
fn a_tile_task_labels_its_tile_with_the_glyph_ranges_it_fetches() {
    let fixture: Value =
        serde_json::from_str(&std::fs::read_to_string(format!("{ROOT}/tests/fixtures/label-candidates.json")).unwrap())
            .unwrap();
    let recorded = Recorded::new();
    let case = &fixture["cases"][0];
    let style =
        Json::parse(&String::from_utf8(recorded.bytes(case["style"].as_str().unwrap()).unwrap()).unwrap()).unwrap();
    let labels = LabelStyle::from_json(&style);
    let ranges = GlyphRanges::new(style.get("glyphs").and_then(Json::as_str).unwrap());
    let t = numbers(&case["tile"]);
    let (z, x, y) = (t[0] as u32, t[1] as u32, t[2] as u32);
    let url = fixture["tiles"]
        .as_str()
        .unwrap()
        .replace("{z}", &z.to_string())
        .replace("{x}", &x.to_string())
        .replace("{y}", &y.to_string());
    let layers = mvt::decode(&recorded.bytes(&url).unwrap(), |name| labels.reads(name)).unwrap();
    let tile = LabelTile {
        z,
        x,
        y,
        zoom: case["zoom"].as_f64().unwrap(),
        roofs: case["roofs"].as_bool().unwrap(),
    };

    // Before any range is read, the texts along lines are not measured: the labels lack them
    let (first, missing) = ranges.label(&labels, &layers, &tile, None, 0.0);

    assert!(!missing.is_empty() && first.quads.is_empty());

    let got = block_on(label_with_glyphs(
        (&recorded, &recorded),
        &ranges,
        &labels,
        &layers,
        &tile,
    ));
    let count = got.layers.len();
    // The candidates measured with the same recorded glyphs
    let glyphs_url = style.get("glyphs").and_then(Json::as_str).unwrap();
    let advance = |font: &str, c: char| {
        let start = u32::from(c) / 256 * 256;
        let url = glyphs_url
            .replace("{fontstack}", &font.replace(' ', "%20"))
            .replace("{range}", &format!("{start}-{}", start + 255));

        recorded
            .bytes(&url)
            .and_then(|bytes| glyphs::read(&bytes).unwrap().into_iter().find(|g| g.id == u32::from(c)))
            .map(|g| f64::from(g.advance))
    };
    let has_glyph = |l: &Candidate| {
        l.text
            .chars()
            .any(|c| !c.is_whitespace() && advance(&l.font, c).is_some())
    };
    let texts = candidates(&labels, &layers, &tile, advance)
        .iter()
        .filter(|l| has_glyph(l))
        .count();

    // Every text with a glyph shaped, none other
    assert_eq!(count, texts);
    assert_eq!(got.anchors.len(), count * 2);
    assert_eq!(got.boxes.len(), count * 4);
    assert_eq!(got.styles.len(), count * LABEL_FLOATS);
    // Each glyph named by its code point and its font's number
    for quad in got.quads.chunks(QUAD_FLOATS) {
        assert!((quad[0] as usize) < count && (quad[6] as usize) < got.fonts.len());
        assert!(char::from_u32(quad[5] as u32).is_some_and(|c| !c.is_whitespace()));
    }
    // The ranges read are kept: the same tile labels at once the second time
    assert_eq!(ranges.label(&labels, &layers, &tile, None, 0.0).1, Vec::new());
}

#[test]
fn the_tiles_cut_from_a_source_tile_put_back_by_rank_give_its_labels_in_its_order() {
    let fixture: Value =
        serde_json::from_str(&std::fs::read_to_string(format!("{ROOT}/tests/fixtures/label-candidates.json")).unwrap())
            .unwrap();
    let recorded = Recorded::new();
    let case = &fixture["cases"][0];
    let style =
        Json::parse(&String::from_utf8(recorded.bytes(case["style"].as_str().unwrap()).unwrap()).unwrap()).unwrap();
    let labels = LabelStyle::from_json(&style);
    let ranges = GlyphRanges::new(style.get("glyphs").and_then(Json::as_str).unwrap());
    let t = numbers(&case["tile"]);
    let (z, x, y) = (t[0] as u32, t[1] as u32, t[2] as u32);
    let url = fixture["tiles"]
        .as_str()
        .unwrap()
        .replace("{z}", &z.to_string())
        .replace("{x}", &x.to_string())
        .replace("{y}", &y.to_string());
    let layers = mvt::decode(&recorded.bytes(&url).unwrap(), |name| labels.reads(name)).unwrap();
    // The source tile drawn a level past its own, whole, then as its four tiles there
    let tile = LabelTile {
        z,
        x,
        y,
        zoom: f64::from(z + 1),
        roofs: false,
    };
    let whole = block_on(label_with_glyphs(
        (&recorded, &recorded),
        &ranges,
        &labels,
        &layers,
        &tile,
    ));
    let n = f64::from(1_u32 << (z + 1));
    let mut cut: Vec<(u32, u32, [f64; 2])> = [(0, 0), (1, 0), (0, 1), (1, 1)]
        .into_iter()
        .flat_map(|(dx, dy)| {
            let at = DVec2::new(f64::from(2 * x + dx), f64::from(2 * y + dy)) / n;
            let part = ranges.label(&labels, &layers, &tile, Some([at, at + 1.0 / n]), 0.0).0;

            (0..part.layers.len())
                .map(|i| {
                    (
                        part.layers[i],
                        part.ranks[i],
                        [part.anchors[2 * i], part.anchors[2 * i + 1]],
                    )
                })
                .collect::<Vec<_>>()
        })
        .collect();

    cut.sort_by_key(|&(layer, rank, _)| (std::cmp::Reverse(layer), rank));

    let anchors: Vec<[f64; 2]> = cut.iter().map(|&(_, _, a)| a).collect();
    // The whole tile's labels in the four (one on its edge, a rounding apart in Mercator, may fall out of them)
    let (lo, hi) = (
        DVec2::new(f64::from(x), f64::from(y)) * 2.0 / n,
        DVec2::new(f64::from(x + 1), f64::from(y + 1)) * 2.0 / n,
    );
    let expected: Vec<[f64; 2]> = whole
        .anchors
        .chunks(2)
        .filter(|a| DVec2::new(a[0], a[1]).cmpge(lo).all() && DVec2::new(a[0], a[1]).cmplt(hi).all())
        .map(|a| [a[0], a[1]])
        .collect();

    assert_ne!(expected, Vec::<[f64; 2]>::new());
    assert_eq!(anchors, expected);
}

#[test]
fn a_tile_s_labels_carry_their_glyphs_bitmaps_and_their_icons_laid_out_from_the_sprite() {
    let fixture: Value =
        serde_json::from_str(&std::fs::read_to_string(format!("{ROOT}/tests/fixtures/label-candidates.json")).unwrap())
            .unwrap();
    let recorded = Recorded::new();
    let case = &fixture["cases"][0];
    let style =
        Json::parse(&String::from_utf8(recorded.bytes(case["style"].as_str().unwrap()).unwrap()).unwrap()).unwrap();
    let t = numbers(&case["tile"]);
    let (z, x, y) = (t[0] as u32, t[1] as u32, t[2] as u32);
    let url = fixture["tiles"]
        .as_str()
        .unwrap()
        .replace("{z}", &z.to_string())
        .replace("{x}", &x.to_string())
        .replace("{y}", &y.to_string());
    let plain = LabelStyle::from_json(&style);
    let layers = mvt::decode(&recorded.bytes(&url).unwrap(), |name| plain.reads(name)).unwrap();
    let tile = LabelTile {
        z,
        x,
        y,
        zoom: case["zoom"].as_f64().unwrap(),
        roofs: false,
    };
    // A sprite of 20-pixel images, one for each icon the tile's labels show
    let names: std::collections::BTreeSet<String> = candidates(&plain, &layers, &tile, |_, _| Some(10.0))
        .into_iter()
        .filter_map(|c| c.icon.map(|i| i.image))
        .collect();
    let index: Vec<String> = names
        .iter()
        .map(|n| format!(r#""{n}":{{"x":0,"y":0,"width":20,"height":20,"pixelRatio":1}}"#))
        .collect();
    let labels = LabelStyle::from_json(&style)
        .with_sprites(&Json::parse(&format!(r#"[{{"id":"default","index":{{{}}}}}]"#, index.join(","))).unwrap());
    let ranges = GlyphRanges::new(style.get("glyphs").and_then(Json::as_str).unwrap());
    let got = block_on(label_with_glyphs(
        (&recorded, &recorded),
        &ranges,
        &labels,
        &layers,
        &tile,
    ));
    let count = got.layers.len();

    assert!(!names.is_empty());
    assert_eq!(got.label_icons.len(), count);
    assert!(got.label_icons.iter().any(|&i| i >= 0));
    // The higher style layers first
    assert!(got.layers.windows(2).all(|w| w[0] >= w[1]));

    let glyphs: std::collections::HashSet<(u32, u32)> = got.glyphs.chunks(4).map(|g| (g[0], g[1])).collect();
    let texels: u32 = got.glyphs.chunks(4).map(|g| g[2] * g[3]).sum();

    assert_eq!(texels as usize, got.bitmaps.len());
    // Icons among the quads, and glyphs
    assert!(got.quads.chunks(QUAD_FLOATS).any(|quad| quad[9] < 0.0));
    assert!(got.quads.chunks(QUAD_FLOATS).any(|quad| quad[9] >= 0.0));
    for quad in got.quads.chunks(QUAD_FLOATS) {
        let label = quad[0] as usize;

        if quad[9] < 0.0 {
            // An icon's quad, at its image's own texels
            assert!(got.label_icons[label] >= 0 && quad[7] <= 20.0 && quad[8] <= 20.0);
        } else {
            assert!(glyphs.contains(&(quad[6] as u32, quad[5] as u32)));
        }
    }
}

#[test]
fn a_tile_task_packs_its_labels_with_the_tile() {
    use isard_layers::city::RoofMode;
    use isard_layers::vector_tiles::packed::Packed;
    use isard_layers::vector_tiles::task::{TaskStyle, VectorTileTask, download_and_run};
    use isard_map::camera::tiles::tile_key;

    let fixture: Value =
        serde_json::from_str(&std::fs::read_to_string(format!("{ROOT}/tests/fixtures/label-candidates.json")).unwrap())
            .unwrap();
    let recorded = Recorded::new();
    let style = Json::parse(
        &String::from_utf8(recorded.bytes(fixture["cases"][0]["style"].as_str().unwrap()).unwrap()).unwrap(),
    )
    .unwrap();
    let layers = style.get("layers").unwrap().to_string();
    let glyphs = style.get("glyphs").and_then(Json::as_str).unwrap();
    let plain = TaskStyle::to_json(&layers, fixture["tiles"].as_str().unwrap(), 14, RoofMode::Data);
    let style = TaskStyle::read(
        TaskStyle::with_labels(
            &plain,
            &format!(r#"{{"glyphs":"{glyphs}","roofs":false,"layers":{layers}}}"#),
        )
        .as_bytes(),
    )
    .unwrap();
    // A tile of the source's deepest level, and one of its quarters two levels deeper: the labels placed in it alone
    let packed = |z: u8, x: u32, y: u32, labels_alone: bool| {
        let task = VectorTileTask {
            version: 0,
            key: tile_key(z, x, y),
            deepest: 16,
            prism: false,
            with_source: false,
            restyle: false,
            labels_alone,
        };

        block_on(download_and_run(&recorded, &recorded, &style, &task.to_bytes())).unwrap()
    };
    // The first tile goes without its labels, their glyphs not read yet; a labels task reads them
    let first = packed(14, 8297, 5634, false);
    let first = Packed::read(&first).unwrap();

    assert!(first.labels_later && first.label_layers.is_empty() && !first.fill_points.is_empty());
    assert_ne!(
        Packed::read(&packed(14, 8297, 5634, true)).unwrap().label_layers.len(),
        0
    );

    let (whole, quarter) = (
        packed(14, 8297, 5634, false),
        packed(16, 8297 * 4 + 1, 5634 * 4 + 2, false),
    );
    let (whole, quarter) = (Packed::read(&whole).unwrap(), Packed::read(&quarter).unwrap());

    assert!(whole.label_layers.len() > 100, "{} labels", whole.label_layers.len());
    assert!(!quarter.label_layers.is_empty() && quarter.label_layers.len() < whole.label_layers.len());
    assert_eq!(whole.label_styles.len(), whole.label_layers.len() * LABEL_FLOATS);
    assert!(std::str::from_utf8(whole.label_fonts).unwrap().contains("Noto Sans"));
    // The fills drawn as before, from the same decoded tile
    assert_ne!(whole.fill_points.len(), 0);
}

#[test]
fn a_text_along_a_line_is_not_anchored_where_its_line_comes_in_from_the_next_tile() {
    // `camera-controls`' tile at 16, overscaled 4 times: half a spacing times 4 is a whole spacing, the first anchor
    // of a line coming in from the next tile at its very start, where its text has no line behind it
    let recorded = Recorded::new();
    let style = Json::parse(
        &String::from_utf8(recorded.bytes("https://tiles.openfreemap.org/styles/liberty").unwrap()).unwrap(),
    )
    .unwrap();
    let labels = LabelStyle::from_json(&style);
    let bytes = recorded
        .bytes("https://tiles.openfreemap.org/planet/20261011_080001_pt/14/8299/5636.pbf")
        .unwrap();
    let layers = mvt::decode(&bytes, |name| labels.reads(name)).unwrap();
    let tile = LabelTile {
        z: 14,
        x: 8299,
        y: 5636,
        zoom: 16.0,
        roofs: false,
    };
    let curved: Vec<Candidate> = candidates(&labels, &layers, &tile, |_, _| None)
        .into_iter()
        .filter(|c| c.path.is_some())
        .collect();

    assert_ne!(curved, Vec::<Candidate>::new());
    for c in &curved {
        let path = c.path.as_ref().unwrap();

        assert!(path.windows(2).any(|s| s[0] != s[1]), "{:?} at {:?}", c.text, c.at);
    }
}

/// A feature of a test's tile: its geometry's type, its name, its rank, its lists of points
type TestFeature<'a> = (GeometryType, &'a str, f64, Vec<Vec<[i32; 2]>>);

/// The labels of features of the tile of level 0 under a symbol layer's
/// `layout`, at a zoom: each its text and its longitude as tile units of 4096
fn labels(features: &[TestFeature<'_>], layout: &str, zoom: f64) -> Vec<(String, i64, Candidate)> {
    let mut layer = LayerWriter::default();
    let mut tile = Vec::new();

    for (kind, name, rank, lists) in features {
        let properties = [("name", mvt::Value::String(name)), ("rank", mvt::Value::Number(*rank))];

        layer.feature(None, *kind, properties.into_iter(), lists);
    }
    layer.finish("l", 4096, &mut tile);

    let style = format!(r#"{{"layers":[{{"id":"s","type":"symbol","source-layer":"l","layout":{layout}}}]}}"#);
    let tile_at = LabelTile {
        z: 0,
        x: 0,
        y: 0,
        zoom,
        roofs: false,
    };

    candidates(
        &LabelStyle::from_json(&Json::parse(&style).unwrap()),
        &mvt::decode(&tile, |_| true).unwrap(),
        &tile_at,
        |_, _| Some(12.0),
    )
    .into_iter()
    .map(|label| {
        let x = ((label.at.x + 180.0) / 360.0 * 4096.0).round() as i64;

        (label.text.clone(), x, label)
    })
    .collect()
}

#[test]
fn the_tokens_of_a_field_are_replaced_by_zoom_too_and_empty_braces_stay() {
    let point = [(GeometryType::Point, "Paris", 1.0, vec![vec![[2048, 2048]]])];
    let text = |field: &str| {
        labels(&point, &format!(r#"{{"text-field":{field}}}"#), 9.0)[0]
            .0
            .clone()
    };

    assert_eq!(text(r#"{"stops":[[8,"{name}!"],[10,"{rank}"]]}"#), "Paris!");
    assert_eq!(text(r#""{} {name}""#), "{} Paris");
    assert_eq!(text(r#""a {b {name}""#), "a {b Paris");
}

#[test]
fn a_polygon_is_labelled_inside_and_each_of_several() {
    let square = |x: i32| vec![[x, 1000], [x + 800, 1000], [x + 800, 1800], [x, 1800]];
    let found = labels(
        &[(GeometryType::Polygon, "a", 1.0, vec![square(1000), square(2500)])],
        r#"{"text-field":"{name}"}"#,
        0.0,
    );

    assert_eq!(found.iter().map(|(_, x, _)| *x).collect::<Vec<_>>(), [1400, 2900]);
}

#[test]
fn a_line_center_label_stands_at_the_middle_of_each_line() {
    let lines = vec![vec![[500, 2000], [1500, 2000]], vec![[2000, 2000], [4000, 2000]]];
    let found = labels(
        &[(GeometryType::Line, "a", 1.0, lines)],
        r#"{"text-field":"{name}","symbol-placement":"line-center"}"#,
        0.0,
    );

    assert_eq!(found.iter().map(|(_, x, _)| *x).collect::<Vec<_>>(), [1000, 3000]);
    assert!(
        found
            .iter()
            .all(|(_, _, label)| label.path.is_some() && label.along.is_some())
    );
}

#[test]
fn the_least_sort_key_is_placed_first() {
    let point = |name, rank| (GeometryType::Point, name, rank, vec![vec![[2048, 2048]]]);
    let found = labels(
        &[point("minor", 9.0), point("major", 1.0)],
        r#"{"text-field":"{name}","symbol-sort-key":["get","rank"],"text-letter-spacing":0.2}"#,
        0.0,
    );

    assert_eq!([found[0].0.as_str(), found[1].0.as_str()], ["major", "minor"]);
    assert!((found[0].2.letter_spacing - 0.2).abs() < 1e-12);
}

#[test]
fn a_text_along_a_line_lies_on_the_ground_unless_the_style_faces_it_to_the_screen() {
    let street = (GeometryType::Line, "Rue", 0.0, vec![vec![[100, 2000], [4000, 2000]]]);
    let on_ground = |alignment: &str| {
        let layout = format!(r#"{{"text-field":"{{name}}","symbol-placement":"line"{alignment}}}"#);

        labels(std::slice::from_ref(&street), &layout, 0.0)[0].2.text_on_ground
    };

    // MapLibre's `auto`: as the text turns, with the map along a line
    assert!(on_ground(""));
    assert!(on_ground(r#","text-rotation-alignment":"map""#));
    assert!(!on_ground(r#","text-pitch-alignment":"viewport""#));
    assert!(!on_ground(r#","text-rotation-alignment":"viewport""#));
    // `auto` follows the text's rotation, on the ground for `map` only
    assert!(!on_ground(r#","text-rotation-alignment":"viewport-glyph""#));
    assert!(on_ground(
        r#","text-rotation-alignment":"viewport-glyph","text-pitch-alignment":"map""#
    ));
}
