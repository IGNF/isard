//! A symbol's shapes filled and stroked into pixels, as a browser draws milsymbol's SVG: anti-aliased, the non-zero
//! fill rule, mitered joins. On `tiny-skia`, Skia's path rasterizer in Rust without a GPU or a system library, the
//! same in a browser's WebAssembly and natively.

use tiny_skia::{FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Stroke, StrokeDash, Transform};

use super::tables::{self, Shape, Text};

/// The shapes drawn into an image of `width` × `height` pixels whose top left corner is `origin`, `scale` pixels
/// per unit; its pixels as red, green, blue and opacity, not premultiplied. None for an image of no pixel
pub(super) fn draw(shapes: &[Shape], origin: [f64; 2], scale: f64, width: u32, height: u32) -> Option<Vec<u8>> {
    let mut pixmap = Pixmap::new(width, height)?;
    let view = Transform::from_scale(scale as f32, scale as f32).pre_translate(-origin[0] as f32, -origin[1] as f32);
    let paths = &tables::tables().paths;

    for shape in shapes {
        let path = if let Some(index) = shape.path {
            let mut builder = PathBuilder::new();

            outline(paths.get(index)?, &mut builder, |x, y| (x, y));
            builder.finish()
        } else if let Some([x, y, radius]) = shape.circle {
            PathBuilder::from_circle(x as f32, y as f32, radius as f32)
        } else {
            shape.text.as_ref().and_then(text)
        };
        // A shape without an outline (a text of spaces) draws nothing
        let Some(path) = path else { continue };
        let transform = shape.transform.map_or(view, |[a, b, c, d, e, f]| {
            view.pre_concat(Transform::from_row(
                a as f32, b as f32, c as f32, d as f32, e as f32, f as f32,
            ))
        });

        if let Some(color) = shape.fill.as_deref().and_then(paint) {
            pixmap.fill_path(&path, &color, FillRule::Winding, transform, None);
        }
        if let Some(color) = shape.stroke.as_deref().and_then(paint) {
            pixmap.stroke_path(&path, &color, &stroke(shape), transform, None);
        }
    }

    Some(
        pixmap
            .pixels()
            .iter()
            .flat_map(|pixel| {
                let color = pixel.demultiply();

                [color.red(), color.green(), color.blue(), color.alpha()]
            })
            .collect(),
    )
}

/// An outline of the tables (`M x y`, `L x y`, `Q` and `C` with their control points, `Z`) added to a path, each
/// point through `place`
fn outline(commands: &str, builder: &mut PathBuilder, place: impl Fn(f64, f64) -> (f64, f64)) {
    let mut tokens = commands.split_ascii_whitespace();

    while let Some(command) = tokens.next() {
        let mut point = || {
            let mut number = || tokens.next().and_then(|token| token.parse().ok()).unwrap_or(0.0);
            let (x, y) = place(number(), number());

            (x as f32, y as f32)
        };

        match command {
            "M" => {
                let (x, y) = point();

                builder.move_to(x, y);
            }
            "L" => {
                let (x, y) = point();

                builder.line_to(x, y);
            }
            "Q" => {
                let ((cx, cy), (x, y)) = (point(), point());

                builder.quad_to(cx, cy, x, y);
            }
            "C" => {
                let ((ax, ay), (bx, by), (x, y)) = (point(), point(), point());

                builder.cubic_to(ax, ay, bx, by, x, y);
            }
            _ => builder.close(),
        }
    }
}

/// A text's letters as one outline: each after the previous by its advance, the whole placed by its anchor
fn text(Text(string, x, y, size, bold, anchor, centered): &Text) -> Option<Path> {
    let font = tables::font();
    let glyphs = if *bold == 1 { &font.bold } else { &font.regular };
    let scale = size / font.units_per_em;
    let advance: f64 = string
        .chars()
        .filter_map(|character| glyphs.get(&character))
        .map(|(advance, _)| advance * scale)
        .sum();
    let mut pen = match anchor {
        1 => x - advance / 2.0,
        2 => x - advance,
        _ => *x,
    };
    // A text centered on its lower-case letters has its baseline half their height below
    let baseline = if *centered == 1 {
        y + font.x_height * scale / 2.0
    } else {
        *y
    };
    let mut builder = PathBuilder::new();

    for character in string.chars() {
        // A character the font does not hold is left out
        let Some((advance, commands)) = glyphs.get(&character) else {
            continue;
        };

        outline(commands, &mut builder, |gx, gy| {
            (pen + gx * scale, baseline - gy * scale)
        });
        pen += advance * scale;
    }

    builder.finish()
}

/// The paint of a color written `rrggbb` or `rrggbbaa`
fn paint(color: &str) -> Option<Paint<'static>> {
    let channel = |index: usize| u8::from_str_radix(color.get(index * 2..index * 2 + 2)?, 16).ok();
    let mut paint = Paint::default();

    paint.set_color_rgba8(channel(0)?, channel(1)?, channel(2)?, channel(3).unwrap_or(255));
    paint.anti_alias = true;

    Some(paint)
}

/// A shape's stroke: its width, dashes and ends, SVG's defaults otherwise (butt caps, miter joins up to 4 widths)
fn stroke(shape: &Shape) -> Stroke {
    let (line_cap, line_join) = match shape.ends {
        Some(1) => (LineCap::Round, LineJoin::Round),
        Some(2) => (LineCap::Square, LineJoin::Miter),
        _ => (LineCap::Butt, LineJoin::Miter),
    };
    let dash = shape.dashes.as_ref().and_then(|dashes| {
        let lengths: Vec<f32> = dashes.iter().map(|length| *length as f32).collect();

        // An odd number of lengths is repeated to make dashes and gaps
        StrokeDash::new(
            if lengths.len() % 2 == 1 {
                lengths.repeat(2)
            } else {
                lengths
            },
            0.0,
        )
    });

    Stroke {
        width: shape.width.unwrap_or(1.0) as f32,
        miter_limit: 4.0,
        line_cap,
        line_join,
        dash,
    }
}
