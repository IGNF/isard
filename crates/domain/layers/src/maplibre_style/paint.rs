//! A style layer's paint values for one of its features, as the engine's style of its primitive
//! (`isard_data::style::FeatureStyle`): its two colors at the second and third of its tile's four zooms, its sizes at the
//! four, its pattern, as MapLibre would paint it at those zooms.
//!
//! A layer's opacity that follows the zoom only is the layer's, evaluated by the page at the camera's zoom; one that
//! varies per feature is folded into the feature's color.

use super::Drawn;
use super::compiled;
use super::expression::{Compiler, Context, Expression};
use super::json::Json;
use super::value::Value;
use isard_data::style::{Circle, Extrusion, FeatureStyle, Fill, Line, Primitive, Rgba};

/// What of a feature is painted: its body, or a fill's outline (a line of 1 pixel in its `fill-outline-color`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The feature as its layer draws it
    Body,
    /// A fill's outline
    Outline,
}

/// The paint values a layer's primitive reads, compiled (None: not set, the default)
#[derive(Debug)]
pub struct Paint {
    /// What the layer draws (a fill for a layer that draws nothing as vectors: never painted)
    drawn: Drawn,
    color: Option<Expression>,
    /// Its opacity, when it varies per feature (folded into the color)
    feature_opacity: Option<Expression>,
    outline_color: Option<Expression>,
    pattern: Option<Expression>,
    width: Option<Expression>,
    gap_width: Option<Expression>,
    offset: Option<Expression>,
    /// A line's `line-blur` (CSS pixels) or a circle's `circle-blur` (a share of the circle with its stroke)
    blur: Option<Expression>,
    radius: Option<Expression>,
    stroke_color: Option<Expression>,
    stroke_opacity: Option<Expression>,
    stroke_width: Option<Expression>,
    height: Option<Expression>,
    base: Option<Expression>,
    /// A fill's outline is drawn over it, a line of 1 pixel in its `fill-outline-color` (unless `fill-antialias` is
    /// false)
    pub outlined: bool,
}

impl Paint {
    /// The values a layer of type `kind` drawing `drawn` paints with, from its `paint`
    pub fn compile(kind: &str, drawn: Option<Drawn>, paint: Option<&Json>, compiler: &mut Compiler) -> Self {
        let own = |key: &str| format!("{kind}-{key}");
        // An image does not interpolate: a legacy function of it steps between its stops
        let pattern = paint
            .and_then(|p| p.get(&own("pattern")))
            .map(|v| compiler.property(v, false));
        let mut value = |key: &str| compiled(paint, key, compiler);
        let opacity = value(&own("opacity")).filter(Expression::reads_feature);
        let outlined = kind == "fill"
            && paint.and_then(|p| p.get("fill-outline-color")).is_some()
            && paint.and_then(|p| p.get("fill-antialias")) != Some(&Json::Bool(false));

        Self {
            drawn: drawn.unwrap_or(Drawn::Fill),
            color: value(&own("color")),
            feature_opacity: opacity,
            outline_color: value("fill-outline-color"),
            pattern,
            width: value("line-width"),
            gap_width: value("line-gap-width"),
            offset: value("line-offset"),
            blur: value(&own("blur")),
            radius: value("circle-radius"),
            stroke_color: value("circle-stroke-color"),
            stroke_opacity: value("circle-stroke-opacity"),
            stroke_width: value("circle-stroke-width"),
            height: value("fill-extrusion-height"),
            base: value("fill-extrusion-base"),
            outlined,
        }
    }

    /// Whether one of its values reads the feature (else every feature of a tile has the same style)
    #[must_use]
    pub fn reads_feature(&self) -> bool {
        self.expressions().any(Expression::reads_feature)
    }

    /// The last zoom at which its colors change (`color_values`), then the last at which another of its values does: 0
    /// when none reads the zoom, infinite when one reads it without stops (one mixing both, which MapLibre refuses, is
    /// taken at its stops)
    pub(super) fn last_stops(&self) -> [f64; 2] {
        let last = |values: &[&Option<Expression>]| {
            values
                .iter()
                .filter_map(|value| value.as_ref())
                .filter(|expression| expression.reads_zoom())
                .filter_map(|expression| expression.zoom_stops().last().copied())
                .map(|stop| if stop > 0.0 { stop } else { f64::INFINITY })
                .fold(0.0, f64::max)
        };

        [last(&self.color_values()), last(&self.other_values())]
    }

    /// The values it is made of
    fn expressions(&self) -> impl Iterator<Item = &Expression> {
        self.color_values().into_iter().chain(self.other_values()).flatten()
    }

    /// The values making the two colors the engine mixes over the zooms
    fn color_values(&self) -> [&Option<Expression>; 3] {
        [&self.color, &self.feature_opacity, &self.outline_color]
    }

    /// Its values other than `color_values`
    fn other_values(&self) -> [&Option<Expression>; 11] {
        [
            &self.pattern,
            &self.width,
            &self.gap_width,
            &self.offset,
            &self.blur,
            &self.radius,
            &self.stroke_color,
            &self.stroke_opacity,
            &self.stroke_width,
            &self.height,
            &self.base,
        ]
    }

    /// The style of a feature's `part` (its context's zoom unread), over a tile styled at `zooms`, shown over
    /// `zoom_range` (its filter's). A pattern's name is listed in `patterns` if it is not yet
    #[must_use]
    pub fn feature_style<'a>(
        &'a self,
        part: Part,
        feature: &Context<'a>,
        zooms: [f64; 4],
        zoom_range: [f32; 2],
        patterns: &mut Vec<String>,
    ) -> FeatureStyle {
        let outline = part == Part::Outline;
        let at = |e: &'a Option<Expression>, zoom: f64| -> Option<Value<'a>> {
            let e = e.as_ref()?;
            let v = e.evaluate(&Context { zoom, ..*feature });

            (!v.is_null()).then_some(v)
        };
        // A number as JavaScript reads it, NaN as 0
        let number = |e: &'a Option<Expression>, zoom: f64, fallback: f64| {
            let n = at(e, zoom).map_or(fallback, |v| v.number());

            if n.is_nan() { 0.0 } else { n }
        };
        let rgba = |e: &'a Option<Expression>, zoom: f64| -> [f64; 4] {
            at(e, zoom)
                .and_then(|v| v.color())
                .map_or([0.0, 0.0, 0.0, 1.0], |c| c.0)
        };
        // The color at a zoom, its opacity of the features folded in
        let paint_at = |zoom: f64| -> Rgba {
            let [r, g, b, a] = rgba(if outline { &self.outline_color } else { &self.color }, zoom);
            let opacity = self
                .feature_opacity
                .as_ref()
                .map_or(1.0, |_| number(&self.feature_opacity, zoom, 1.0));

            [r, g, b, a * opacity].map(|c| c as f32)
        };
        // The colors at the tile's own level and the next, or two past it for the deepest of a style still changing (its
        // second and third zooms, whole levels): the engine mixes the two between them, the zooms its pages are mostly
        // drawn at, and holds them past. Taken at the first and the last of the four zooms instead, a color's stops
        // between them would be read as one line (a path came out a third lighter at zoom 16)
        let (color_start, color_end) = (zooms[1], zooms[2]);
        // What the engine holds one value of (a pattern, a blur, a circle's colors) is taken at the tile's own level
        let level = color_start;
        // Its pattern: its name's index in the tile's list
        let mut pattern = || {
            if outline {
                return None;
            }

            let Some(Value::String(name)) = at(&self.pattern, level) else {
                return None;
            };

            if name.is_empty() {
                return None;
            }

            let index = patterns.iter().position(|p| *p == *name).unwrap_or_else(|| {
                patterns.push(name.into_owned());
                patterns.len() - 1
            });

            Some(index as u32)
        };
        let each = |f: &dyn Fn(f64) -> f64| zooms.map(|z| f(z) as f32);
        let positive = |e: &'a Option<Expression>, fallback: f64| each(&|z| number(e, z, fallback).max(0.0));
        let primitive = match self.drawn {
            _ if outline => Primitive::Line(Line {
                color: paint_at(color_start),
                end_color: paint_at(color_end),
                // One pixel wide, as MapLibre draws it
                width: [1.0; 4],
                offset: [0.0; 4],
                blur: 0.0,
                pattern: None,
            }),
            Drawn::Fill | Drawn::Background => Primitive::Fill(Fill {
                color: paint_at(color_start),
                end_color: paint_at(color_end),
                pattern: pattern(),
            }),
            Drawn::Line => Primitive::Line(Line {
                color: paint_at(color_start),
                end_color: paint_at(color_end),
                // A casing: one line as wide as the gap and a width each side. Its middle is filled, where MapLibre
                // leaves the gap empty: the road drawn over it hides it
                width: each(&|z| {
                    let (width, gap) = (number(&self.width, z, 1.0), number(&self.gap_width, z, 0.0));

                    (if gap > 0.0 { gap + 2.0 * width } else { width }).max(0.0)
                }),
                offset: each(&|z| number(&self.offset, z, 0.0)),
                blur: number(&self.blur, level, 0.0).max(0.0) as f32,
                pattern: pattern(),
            }),
            Drawn::Circle => {
                let [r, g, b, a] = rgba(&self.stroke_color, level);

                Primitive::Circle(Circle {
                    color: paint_at(level),
                    stroke_color: [r, g, b, a * number(&self.stroke_opacity, level, 1.0)].map(|c| c as f32),
                    radius: positive(&self.radius, 5.0),
                    stroke_width: positive(&self.stroke_width, 0.0),
                    // Negative, sharp: MapLibre fades over the larger of its blur and a pixel
                    blur: number(&self.blur, level, 0.0).max(0.0) as f32,
                })
            }
            Drawn::Extrusion => Primitive::Extrusion(Extrusion {
                color: paint_at(color_start),
                end_color: paint_at(color_end),
                height: positive(&self.height, 0.0),
                base: positive(&self.base, 0.0),
                pattern: pattern(),
                landmark: false,
            }),
        };

        FeatureStyle { zoom_range, primitive }
    }
}
