//! A GeoJSON symbol layer's labels (`map.addSymbols`). The page evaluates the layer's style for each feature (its
//! values may be functions of the feature) and gives each feature's label in style terms with its places; this makes
//! them candidates, shapes their texts with the map's glyphs and lays out their icons as a vector tile's labels are
//! (`tile::label_candidates`), then moves their quads to their places in the map's atlases.
//!
//! A GeoJSON layer is labelled once as a whole and its labels placed every frame, not cut into a pyramid of tiles as
//! `MapLibre` does with geojson-vt: its labels are those of its features (a point each, the middle of a line), the
//! same at every zoom, so tiles would only shape them again at each level and cut the lines that cross a tile's edge.

use super::candidates::{Candidate, CandidateIcon, CandidatePart, Overlap, Size, largest_center};
use super::tile::{Fonts, GlyphRange, label_candidates};
use crate::maplibre_style::color::{Color, parse_css_color};
use crate::maplibre_style::json::Json;
use crate::maplibre_style::sprites::sprite_images;
use glam::DVec2;
use isard_geodesy::crs::mercator;
use isard_graphic_engine::renderer::glyph_atlas::GlyphAtlas;

/// A layer's labels as the symbol layers take them (`placement::build`), their quads at their places in the map's
/// atlases
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FeatureLabels {
    /// Their anchors (Mercator x, y)
    pub anchors: Vec<f64>,
    /// Their texts' collision boxes (CSS pixels from the anchor)
    pub boxes: Vec<f32>,
    /// Their styles (`LABEL_FLOATS` each)
    pub styles: Vec<f32>,
    /// Their icons' then their glyphs' quads (`QUAD_FLOATS` each, first their label's number)
    pub quads: Vec<f32>,
    /// Per label, the line its text follows: its number of points, its anchor's index among them, the points
    /// (Mercator); 0, 0 for a text that follows none
    pub paths: Vec<f64>,
}

/// The outer rings of the polygons labelled, flat: they are the features' whole outlines, long to read as text
#[derive(Clone, Copy, Debug, Default)]
pub struct Rings<'a> {
    /// Where each ring starts (in positions), and the end
    pub start: &'a [u32],
    /// Longitudes and latitudes, interleaved
    pub positions: &'a [f64],
}

impl Rings<'_> {
    /// The positions of a ring, none for one past them
    fn ring(&self, k: usize) -> Vec<DVec2> {
        let end = |k: usize| self.start.get(k).map(|&start| 2 * start as usize);
        let ring = end(k)
            .zip(end(k + 1))
            .and_then(|(from, to)| self.positions.get(from..to));

        ring.map_or_else(Vec::new, isard_graphic_engine::scene::points)
    }
}

/// What labelling a layer's features gives
#[derive(Debug, PartialEq)]
pub enum Labelling {
    /// Their labels
    Labelled(FeatureLabels),
    /// The glyph ranges their texts need and the map has not read yet: its host fetches them (`Fonts::add`), then
    /// labels the features again
    GlyphsMissing(Vec<GlyphRange>),
}

/// The labels of `features`, a list of the labels of a layer's features as the page evaluated them, in data order:
/// each with its `points`, `lines` (labelled at the middle of the longest), the outer `rings` of its polygons (from
/// which to which, excluded, of `rings`; labelled at the center of the largest), text `parts` (`text`, `scale`,
/// `font`), `font`, `size`, `alongLine`, `color`, `haloColor`, `haloWidth`, `anchor`, `offset`, `maxWidth`,
/// `lineHeight`, `overlap`, `textOptional`, `height` and `icon`. `images`: the map's images the icons name, as a
/// sprite's index (`x`, `y` their places in the icon atlas). The new glyphs the texts use are packed into `atlas`;
/// `now`: the time (ms) the glyph ranges that failed are asked for again by (`Fonts::failed`)
pub fn label_features(
    (features, rings): (&Json, &Rings),
    images: &Json,
    fonts: &Fonts,
    atlas: &mut GlyphAtlas,
    now: f64,
) -> Labelling {
    let labels = features.as_array().into_iter().flatten();
    let found: Vec<(u32, Candidate)> = (0..)
        .zip(labels.flat_map(|label| candidates_of(label, rings)))
        .collect();
    let (mut labels, missing) = label_candidates((fonts, now), &found, &sprite_images(images));

    if !missing.is_empty() {
        return Labelling::GlyphsMissing(missing);
    }

    let icon_places: Vec<i32> = labels
        .icons
        .iter()
        .flat_map(|name| {
            let image = images.get(name);
            let at = |key: &str| {
                image
                    .and_then(|i| i.get(key))
                    .and_then(Json::as_f64)
                    .map_or(-1, |v| v as i32)
            };

            [at("x"), at("y")]
        })
        .collect();

    super::tile::in_atlases(
        &mut labels.quads,
        (&labels.fonts, &labels.glyphs, &labels.bitmaps),
        (&labels.label_icons, &icon_places),
        atlas,
    );

    Labelling::Labelled(FeatureLabels {
        anchors: labels.anchors,
        boxes: labels.boxes,
        styles: labels.styles,
        quads: labels.quads,
        paths: labels.paths,
    })
}

/// A feature's candidates: one at each of its points, one at the center of its largest polygon, one at the middle of
/// its longest line
fn candidates_of(label: &Json, rings: &Rings) -> Vec<Candidate> {
    let base = style_of(label);
    let positions = |value: Option<&Json>| -> Vec<DVec2> {
        value
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
            .filter_map(|p| match p.as_array()?.as_slice() {
                [x, y, ..] => Some(DVec2::new(x.as_f64()?, y.as_f64()?)),
                _ => None,
            })
            .collect()
    };
    let lines: Vec<Vec<DVec2>> = label
        .get("lines")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .map(|line| positions(Some(line)))
        .collect();
    let outlines: Vec<Vec<DVec2>> = match numbers(label, "rings").as_slice() {
        &[from, to] => (from as usize..to as usize).map(|k| rings.ring(k)).collect(),
        _ => Vec::new(),
    };
    let at_points = positions(label.get("points"))
        .into_iter()
        .chain(largest_center(&outlines))
        .map(|at| Candidate { at, ..base.clone() });
    let at_line = longest(&lines).map(|line| Candidate {
        path: Some(line.to_vec()),
        ..base.clone()
    });

    at_points.chain(at_line).collect()
}

/// The longest of lines, measured in Mercator as the map draws them; None without a point
fn longest(lines: &[Vec<DVec2>]) -> Option<&[DVec2]> {
    let length = |line: &[DVec2]| -> f64 {
        line.windows(2)
            .map(|w| mercator(w[0].x, w[0].y).distance(mercator(w[1].x, w[1].y)))
            .sum()
    };

    lines
        .iter()
        .filter(|line| !line.is_empty())
        .map(|line| (length(line), line))
        .reduce(|best, next| if next.0 > best.0 { next } else { best })
        .map(|(_, line)| line.as_slice())
}

/// A feature's label in style terms, at no place yet
fn style_of(label: &Json) -> Candidate {
    let font = text(label, "font", super::candidates::DEFAULT_FONT);
    let parts: Vec<CandidatePart> = label
        .get("parts")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .map(|part| CandidatePart {
            text: text(part, "text", ""),
            scale: number(part, "scale", 1.0),
            font: text(part, "font", &font),
        })
        .collect();

    Candidate {
        layer: 0,
        text: parts.iter().map(|p| p.text.as_str()).collect(),
        parts,
        at: DVec2::ZERO,
        along: None,
        path: None,
        text_along: matches!(label.get("alongLine"), Some(Json::Bool(true))),
        text_on_ground: matches!(label.get("alongLine"), Some(Json::Bool(true))),
        text_optional: matches!(label.get("textOptional"), Some(Json::Bool(true))),
        repeat: None,
        icon: label.get("icon").map(icon_of),
        height: Some(number(label, "height", 0.0)),
        font,
        size: size(label, "size", 12.0),
        color: color(label, "color", BLACK),
        halo_color: color(label, "haloColor", WHITE),
        halo_width: number(label, "haloWidth", 0.0),
        anchor: text(label, "anchor", "center"),
        offset: pair(label, "offset"),
        max_width: number(label, "maxWidth", 10.0),
        line_height: number(label, "lineHeight", 1.2),
        letter_spacing: 0.0,
        overlap: overlap(label),
    }
}

/// A feature's icon in style terms
fn icon_of(icon: &Json) -> CandidateIcon {
    CandidateIcon {
        image: text(icon, "image", ""),
        size: size(icon, "size", 1.0),
        anchor: text(icon, "anchor", "center"),
        offset: pair(icon, "offset"),
        rotate: number(icon, "rotate", 0.0),
        with_map: matches!(icon.get("withMap"), Some(Json::Bool(true))),
        overlap: overlap(icon),
        optional: matches!(icon.get("optional"), Some(Json::Bool(true))),
        fit: text(icon, "fit", "none"),
        padding: match numbers(icon, "padding").as_slice() {
            &[top, right, bottom, left] => [top, right, bottom, left],
            _ => [0.0; 4],
        },
        color: color(icon, "color", BLACK),
        opacity: number(icon, "opacity", 1.0),
    }
}

fn text(json: &Json, key: &str, fallback: &str) -> String {
    json.get(key).and_then(Json::as_str).unwrap_or(fallback).to_owned()
}

fn number(json: &Json, key: &str, fallback: f64) -> f64 {
    json.get(key).and_then(Json::as_f64).unwrap_or(fallback)
}

fn numbers(json: &Json, key: &str) -> Vec<f64> {
    json.get(key)
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(Json::as_f64)
        .collect()
}

fn pair(json: &Json, key: &str) -> [f64; 2] {
    match numbers(json, key).as_slice() {
        &[x, y] => [x, y],
        _ => [0.0; 2],
    }
}

const BLACK: Color = Color([0.0, 0.0, 0.0, 1.0]);
const WHITE: Color = Color([1.0; 4]);

/// A CSS color, or its red, green, blue and alpha from 0 to 1; transparent if absent, `fallback` for null (an
/// expression without a value), black for what is not a color
fn color(json: &Json, key: &str, fallback: Color) -> Color {
    let value = match json.get(key) {
        None => return Color([0.0; 4]),
        Some(Json::Null) => return fallback,
        Some(value) => value,
    };
    let known = match numbers(json, key).as_slice() {
        &[r, g, b, a] => Some(Color([r, g, b, a])),
        _ => value.as_str().and_then(parse_css_color),
    };

    known.unwrap_or(BLACK)
}

/// A number, or zoom stops (`[[zoom, value], …]`)
fn size(json: &Json, key: &str, fallback: f64) -> Size {
    match json.get(key) {
        Some(Json::Array(stops)) => Size::Stops(
            stops
                .iter()
                .filter_map(|stop| match stop.as_array()?.as_slice() {
                    [zoom, value] => Some([zoom.as_f64()?, value.as_f64()?]),
                    _ => None,
                })
                .collect(),
        ),
        value => Size::Fixed(value.and_then(Json::as_f64).unwrap_or(fallback)),
    }
}

/// The public API's `Overlap`: `true` over the others and taking no place, `'allow'`, `'ignore'`, else neither
fn overlap(json: &Json) -> Overlap {
    match json.get("overlap") {
        Some(Json::Bool(true)) => Overlap::Always,
        Some(Json::String(rule)) if rule == "allow" => Overlap::Allow,
        Some(Json::String(rule)) if rule == "ignore" => Overlap::Ignore,
        _ => Overlap::Never,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::labels::glyphs::Glyph;
    use crate::labels::placement::QUAD_FLOATS;

    /// The map's glyphs of the font: `A` with 2 × 2 texels of ink
    fn fonts() -> Fonts {
        let mut fonts = Fonts::default();
        let glyph = Glyph {
            id: 65,
            width: 2,
            height: 2,
            left: 0,
            top: 2,
            advance: 4,
            bitmap: vec![255; 64],
        };

        fonts.add(("Noto Sans Regular".to_owned(), 0), vec![glyph]);

        fonts
    }

    fn labelled(features: &str, fonts: &Fonts, atlas: &mut GlyphAtlas) -> Labelling {
        let features = Json::parse(features).expect("JSON");

        label_features(
            (&features, &Rings::default()),
            &Json::Object(Vec::new()),
            fonts,
            atlas,
            0.0,
        )
    }

    #[test]
    fn a_color_without_a_value_is_its_field_s_default() {
        let label = Json::parse(r#"{"color": null, "haloColor": null, "icon": {"color": null}}"#).expect("JSON");
        let candidate = style_of(&label);

        assert_eq!(candidate.halo_color, WHITE);
        assert_eq!(candidate.color, BLACK);
        assert_eq!(candidate.icon.expect("an icon").color, BLACK);
    }

    #[test]
    fn a_text_whose_glyphs_were_not_read_asks_for_their_range() {
        let labelling = labelled(
            r#"[{"points": [[2.35, 48.85]], "parts": [{"text": "Ā"}]}]"#,
            &fonts(),
            &mut GlyphAtlas::default(),
        );

        assert_eq!(
            labelling,
            Labelling::GlyphsMissing(vec![("Noto Sans Regular".to_owned(), 256)])
        );
    }

    #[test]
    fn each_point_gets_a_label_its_glyphs_at_their_places_in_the_atlas() {
        let mut atlas = GlyphAtlas::default();
        let Labelling::Labelled(labels) = labelled(
            r#"[{"points": [[0, 0], [10, 0]], "parts": [{"text": "A"}], "size": 24}]"#,
            &fonts(),
            &mut atlas,
        ) else {
            panic!("labelled");
        };
        let (x, y) = atlas.place("Noto Sans Regular", 65).expect("packed");
        let quads = labels.quads.as_chunks::<QUAD_FLOATS>().0;

        assert_eq!(labels.anchors.len(), 4);
        assert_eq!(quads.len(), 2);
        assert_eq!([quads[0][0], quads[1][0]], [0.0, 1.0]);
        assert_eq!(quads[0][5..9], [x as f32, y as f32, x as f32 + 8.0, y as f32 + 8.0]);
    }

    /// The map's glyphs of the font for the printable ASCII characters, all alike: 10 × 14 pixels of ink, 12 of advance
    fn ascii() -> Fonts {
        let mut fonts = Fonts::default();
        let glyphs = (32..127)
            .map(|id| Glyph {
                id,
                width: 10,
                height: 14,
                left: 1,
                top: 12,
                advance: 12,
                bitmap: vec![255; 16 * 20],
            })
            .collect();

        fonts.add(("Noto Sans Regular".to_owned(), 0), glyphs);

        fonts
    }

    /// The labels of `features` with the map's `images`, every glyph read
    fn labels(features: &str, images: &str) -> FeatureLabels {
        labels_with(features, &Rings::default(), images)
    }

    fn labels_with(features: &str, rings: &Rings, images: &str) -> FeatureLabels {
        let (features, images) = (Json::parse(features).expect("JSON"), Json::parse(images).expect("JSON"));

        match label_features((&features, rings), &images, &ascii(), &mut GlyphAtlas::default(), 0.0) {
            Labelling::Labelled(labels) => labels,
            Labelling::GlyphsMissing(missing) => panic!("glyphs missing: {missing:?}"),
        }
    }

    #[test]
    fn a_small_polygon_is_labelled_at_its_center() {
        // Two metres of a side near Paris, then a square a tenth its size: the center is the mean of the corners
        let square = |x: f64, y: f64, w: f64, h: f64| [x, y, x + w, y, x + w, y + h, x, y + h, x, y];
        let positions = [square(2.35, 48.85, 3e-5, 2e-5), square(3.0, 48.0, 3e-6, 2e-6)].concat();
        let rings = Rings {
            start: &[0, 5, 10],
            positions: &positions,
        };
        let labels = labels_with(r#"[{"rings": [0, 2], "parts": [{"text": "a"}]}]"#, &rings, "{}");
        let center = mercator(2.350_015, 48.85001);

        assert_eq!(labels.anchors.len(), 2);
        // A thousandth of a millimetre of the Earth's turn
        assert!(
            (labels.anchors[0] - center.x).abs() < 1e-14,
            "{:?} {center}",
            labels.anchors
        );
        assert!(
            (labels.anchors[1] - center.y).abs() < 1e-14,
            "{:?} {center}",
            labels.anchors
        );
    }

    const LABEL: usize = crate::labels::placement::LABEL_FLOATS;

    #[test]
    fn a_color_is_css_or_its_numbers_its_default_for_null_black_for_anything_else_transparent_if_absent() {
        let label = Json::parse(
            r##"{"css": "#f00", "numbers": [1, 0, 0, 1], "text": "no color", "null": null, "number": 5, "boolean": true,
                 "three numbers": [1, 0, 0]}"##,
        )
        .expect("JSON");

        for red in ["css", "numbers"] {
            assert_eq!(color(&label, red, WHITE), Color([1.0, 0.0, 0.0, 1.0]), "{red}");
        }
        assert_eq!(color(&label, "null", WHITE), WHITE);
        for other in ["text", "number", "boolean", "three numbers"] {
            assert_eq!(color(&label, other, WHITE), Color([0.0, 0.0, 0.0, 1.0]), "{other}");
        }
        assert_eq!(color(&label, "absent", WHITE), Color([0.0; 4]));
    }

    #[test]
    fn a_label_with_its_icon_both_flagged_the_icon_box_and_scale_kept_its_quads_under_the_glyphs() {
        let icon = r#"{"image": "poi", "size": [[10, 1], [14, 2]], "color": [0, 0, 0, 1]}"#;
        let labels = labels(
            &format!(
                r#"[{{"points": [[1, 0]], "parts": [{{"text": "ab"}}], "icon": {icon}}},
                    {{"points": [[2, 0]], "parts": [{{"text": ""}}], "icon": {icon}}},
                    {{"points": [[3, 0]], "parts": [{{"text": "c"}}]}}]"#
            ),
            r#"{"poi": {"x": 0, "y": 0, "width": 20, "height": 10, "pixelRatio": 2}}"#,
        );
        let styles = &labels.styles;
        let flags: Vec<f32> = (0..3).map(|i| styles[i * LABEL + 9]).collect();
        let quads = labels.quads.as_chunks::<QUAD_FLOATS>().0;

        // Three labels: with its icon, the icon alone, the text alone; text 64, icon 128
        assert_eq!(flags, [192.0, 128.0, 64.0]);
        // The icon's box: 10 × 5 CSS pixels at its largest size (2), with 2 px of room
        assert_eq!(styles[20..24], [-12.0, -7.0, 12.0, 7.0]);
        // Its scale: half its largest size at zoom 10; its color; on the ground
        assert_eq!(styles[28..36], [10.0, 14.0, 14.0, 14.0, 0.5, 1.0, 1.0, 1.0]);
        assert_eq!(styles[24..28], [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(styles[36], 0.0);
        // The text box of the icon alone is empty
        assert_eq!(labels.boxes[4..8], [0.0; 4]);
        // Two icon quads first (a negative scale), then the three glyphs
        assert_eq!(
            quads.iter().map(|q| q[9] < 0.0).collect::<Vec<_>>(),
            [true, true, false, false, false]
        );
        assert_eq!([quads[0][0], quads[1][0]], [0.0, 1.0]);
    }

    #[test]
    fn a_shield_stretched_around_its_text_turning_with_it_along_its_line() {
        let labels = labels(
            r#"[{"lines": [[[0, 0], [1, 1]]], "parts": [{"text": "A6"}], "alongLine": true, "overlap": "allow",
                 "size": 12, "icon": {"image": "shield", "fit": "both", "padding": [1, 2, 1, 2], "overlap": "ignore",
                 "optional": true, "withMap": true}}]"#,
            r#"{"shield": {"x": 0, "y": 0, "width": 10, "height": 10}}"#,
        );
        let (styles, quad) = (&labels.styles, &labels.quads);

        // text, icon, text allowed to overlap 1, icon ignored 8, icon optional 32, along its line 256 and 512, upright
        // 1024
        assert_eq!(styles[9], (64 | 128 | 1 | 8 | 32 | 256 | 512 | 1024) as f32);
        assert!(styles[10] != 0.0 || styles[11] != 0.0);
        // The icon frames the text (its layout box and the padding): two advances of 6 px and 4 px of padding across
        assert!((quad[3] - (12.0 + 4.0)).abs() < 1e-5);
        assert!((quad[4] - (1.2 * 12.0 + 2.0)).abs() < 1e-5);
        // Scaled as the text
        assert_eq!(styles[28..36], styles[12..20]);
    }

    #[test]
    fn an_icon_turning_with_the_map_at_a_point_takes_the_east_as_its_direction() {
        let labels = labels(
            r#"[{"points": [[1, 0]], "parts": [{"text": ""}], "icon": {"image": "arrow", "rotate": 90, "withMap": true}}]"#,
            r#"{"arrow": {"x": 0, "y": 0, "width": 4, "height": 4}}"#,
        );

        assert_eq!(labels.styles[9], (128 | 512) as f32);
        assert_eq!(labels.styles[10..12], [1.0, 0.0]);
        assert!((labels.quads[10] - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
    }

    #[test]
    fn a_line_is_labelled_once_at_the_middle_of_its_longest_line() {
        let Labelling::Labelled(labels) = labelled(
            r#"[{"lines": [[[0, 0], [1, 0]], [[0, 1], [4, 1]]], "parts": [{"text": "A"}], "alongLine": true}]"#,
            &fonts(),
            &mut GlyphAtlas::default(),
        ) else {
            panic!("labelled");
        };
        let middle = mercator(2.0, 1.0);

        assert_eq!(labels.anchors.len(), 2);
        assert!((labels.anchors[0] - middle.x).abs() < 1e-12);
        assert!((labels.anchors[1] - middle.y).abs() < 1e-12);
        // Its text follows the line: 3 points, the anchor the second
        assert_eq!(labels.paths[..2], [3.0, 1.0]);
    }
}
