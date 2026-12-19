//! A symbol's shapes filled and stroked into pixels, as a browser draws milsymbol's SVG: anti-aliased, the non-zero
//! fill rule, mitered joins. On `tiny-skia`, Skia's path rasterizer in Rust without a GPU or a system library, the
//! same in a browser's WebAssembly and natively.

use tiny_skia::{FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Stroke, StrokeDash, Transform};

use super::tables::{self, Outline, Shape, Text};

/// The shapes drawn into an image of `width` × `height` pixels whose top left corner is `origin`, `scale` pixels
/// per unit; its pixels as red, green, blue and opacity, not premultiplied. None for an image of no pixel
pub(super) fn draw(shapes: &[Shape], origin: [f64; 2], scale: f64, width: u32, height: u32) -> Option<Vec<u8>> {
    let mut pixmap = Pixmap::new(width, height)?;
    let view = Transform::from_scale(scale as f32, scale as f32).pre_translate(-origin[0] as f32, -origin[1] as f32);
    let paths = &tables::tables().paths;

    for shape in shapes {
        let path = match &shape.outline {
            Outline::Path(index) => {
                let mut builder = PathBuilder::new();

                outline(paths.get(*index)?, &mut builder, |x, y| (x, y));
                builder.finish()
            }
            Outline::Circle([x, y, radius]) => PathBuilder::from_circle(*x, *y, *radius),
            Outline::Text(written) => text(written),
        };
        // A shape without an outline (a text of spaces) draws nothing
        let Some(path) = path else { continue };
        let transform = shape.transform.map_or(view, |[a, b, c, d, e, f]| {
            view.pre_concat(Transform::from_row(a, b, c, d, e, f))
        });

        if let Some(color) = shape.fill.map(paint) {
            pixmap.fill_path(&path, &color, FillRule::Winding, transform, None);
        }
        if let Some(color) = shape.stroke.map(paint) {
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

/// An outline of the tables added to a path, each point through `place`: its commands are a byte (0 move, 1 line,
/// 2 quadratic, 3 cubic, 4 close) then their points' coordinates, `f32` little-endian
fn outline(mut commands: &[u8], builder: &mut PathBuilder, place: impl Fn(f32, f32) -> (f32, f32)) {
    while let Some((command, rest)) = commands.split_first() {
        commands = rest;

        let mut point = || {
            let mut number = || {
                let (bytes, rest) = commands.split_first_chunk().unwrap_or((&[0; 4], &[]));

                commands = rest;

                f32::from_le_bytes(*bytes)
            };

            place(number(), number())
        };

        match command {
            0 => {
                let (x, y) = point();

                builder.move_to(x, y);
            }
            1 => {
                let (x, y) = point();

                builder.line_to(x, y);
            }
            2 => {
                let ((cx, cy), (x, y)) = (point(), point());

                builder.quad_to(cx, cy, x, y);
            }
            3 => {
                let ((ax, ay), (bx, by), (x, y)) = (point(), point(), point());

                builder.cubic_to(ax, ay, bx, by, x, y);
            }
            _ => builder.close(),
        }
    }
}

/// A text's letters as one outline: each after the previous by its advance and the pair's kerning, the whole placed
/// by its anchor
fn text(text: &Text) -> Option<Path> {
    let font = tables::font();
    let weight = if text.bold { &font.bold } else { &font.regular };
    let scale = text.size / font.units_per_em;
    // The characters the font holds (another is left out), each with its outline and the room it takes before the
    // next one
    let characters: Vec<char> = text
        .string
        .chars()
        .filter(|character| weight.glyphs.contains_key(character))
        .collect();
    let letters: Vec<(&[u8], f32)> = characters
        .iter()
        .enumerate()
        .filter_map(|(index, character)| {
            let (advance, commands) = weight.glyphs.get(character)?;
            let kerning = characters
                .get(index + 1)
                .and_then(|next| weight.kerning.get(&(*character, *next)))
                .unwrap_or(&0.0);

            Some((*commands, (advance + kerning) * scale))
        })
        .collect();
    let width: f32 = letters.iter().map(|(_, room)| room).sum();
    let mut pen = match text.anchor {
        1 => text.x - width / 2.0,
        2 => text.x - width,
        _ => text.x,
    };
    // A text centered on its lower-case letters has its baseline half their height below
    let baseline = if text.centered {
        text.y + font.x_height * scale / 2.0
    } else {
        text.y
    };
    let mut builder = PathBuilder::new();

    for (commands, room) in letters {
        outline(commands, &mut builder, |x, y| (pen + x * scale, baseline - y * scale));
        pen += room;
    }

    builder.finish()
}

/// The paint of a color (red, green, blue, opacity)
fn paint([red, green, blue, opacity]: [u8; 4]) -> Paint<'static> {
    let mut paint = Paint::default();

    paint.set_color_rgba8(red, green, blue, opacity);
    paint.anti_alias = true;

    paint
}

/// A shape's stroke: its width, dashes and ends, SVG's defaults otherwise (butt caps, miter joins up to 4 widths)
fn stroke(shape: &Shape) -> Stroke {
    let (line_cap, line_join) = match shape.ends {
        1 => (LineCap::Round, LineJoin::Round),
        2 => (LineCap::Square, LineJoin::Miter),
        _ => (LineCap::Butt, LineJoin::Miter),
    };
    // An odd number of lengths is repeated to make dashes and gaps; no length, no dashes
    let repeats = 1 + shape.dashes.len() % 2;
    let dash = StrokeDash::new(shape.dashes.repeat(repeats), 0.0);

    Stroke {
        width: shape.width,
        miter_limit: 4.0,
        line_cap,
        line_join,
        dash,
    }
}
