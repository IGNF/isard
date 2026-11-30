//! CSS colors, as a style writes them: `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()` and `rgba()`, `hsl()` and
//! `hsla()` (comma or space syntax, `/` before the alpha, percentages), the CSS named colors and `transparent`.

/// Red, green, blue and alpha from 0 to 1, not premultiplied
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color(pub [f64; 4]);

impl Color {
    /// As CSS (`rgba(r,g,b,a)`, the channels rounded to whole numbers of 255)
    #[must_use]
    pub fn css(self) -> String {
        let [r, g, b, a] = self.0;
        let channel = |c: f64| (c * 255.0).round();

        format!("rgba({},{},{},{a})", channel(r), channel(g), channel(b))
    }

    /// Mixed with `other`, `t` of the way to it (each channel, not premultiplied, as MapLibre interpolates in RGB)
    #[must_use]
    pub fn mix(self, other: Self, t: f64) -> Self {
        let (a, b) = (self.0, other.0);

        Self([0, 1, 2, 3].map(|i| a[i] + (b[i] - a[i]) * t))
    }

    /// As 32-bit floats
    #[must_use]
    pub fn rgba(self) -> [f32; 4] {
        self.0.map(|c| c as f32)
    }
}

/// The CSS named colors, as name and `rrggbb` pairs
const NAMES: &str = "aliceblue f0f8ff antiquewhite faebd7 aqua 00ffff aquamarine 7fffd4 azure f0ffff beige f5f5dc \
bisque ffe4c4 black 000000 blanchedalmond ffebcd blue 0000ff blueviolet 8a2be2 brown a52a2a burlywood deb887 \
cadetblue 5f9ea0 chartreuse 7fff00 chocolate d2691e coral ff7f50 cornflowerblue 6495ed cornsilk fff8dc crimson dc143c \
cyan 00ffff darkblue 00008b darkcyan 008b8b darkgoldenrod b8860b darkgray a9a9a9 darkgreen 006400 darkgrey a9a9a9 \
darkkhaki bdb76b darkmagenta 8b008b darkolivegreen 556b2f darkorange ff8c00 darkorchid 9932cc darkred 8b0000 \
darksalmon e9967a darkseagreen 8fbc8f darkslateblue 483d8b darkslategray 2f4f4f darkslategrey 2f4f4f \
darkturquoise 00ced1 darkviolet 9400d3 deeppink ff1493 deepskyblue 00bfff dimgray 696969 dimgrey 696969 \
dodgerblue 1e90ff firebrick b22222 floralwhite fffaf0 forestgreen 228b22 fuchsia ff00ff gainsboro dcdcdc \
ghostwhite f8f8ff gold ffd700 goldenrod daa520 gray 808080 green 008000 greenyellow adff2f grey 808080 \
honeydew f0fff0 hotpink ff69b4 indianred cd5c5c indigo 4b0082 ivory fffff0 khaki f0e68c lavender e6e6fa \
lavenderblush fff0f5 lawngreen 7cfc00 lemonchiffon fffacd lightblue add8e6 lightcoral f08080 lightcyan e0ffff \
lightgoldenrodyellow fafad2 lightgray d3d3d3 lightgreen 90ee90 lightgrey d3d3d3 lightpink ffb6c1 \
lightsalmon ffa07a lightseagreen 20b2aa lightskyblue 87cefa lightslategray 778899 lightslategrey 778899 \
lightsteelblue b0c4de lightyellow ffffe0 lime 00ff00 limegreen 32cd32 linen faf0e6 magenta ff00ff maroon 800000 \
mediumaquamarine 66cdaa mediumblue 0000cd mediumorchid ba55d3 mediumpurple 9370db mediumseagreen 3cb371 \
mediumslateblue 7b68ee mediumspringgreen 00fa9a mediumturquoise 48d1cc mediumvioletred c71585 \
midnightblue 191970 mintcream f5fffa mistyrose ffe4e1 moccasin ffe4b5 navajowhite ffdead navy 000080 \
oldlace fdf5e6 olive 808000 olivedrab 6b8e23 orange ffa500 orangered ff4500 orchid da70d6 palegoldenrod eee8aa \
palegreen 98fb98 paleturquoise afeeee palevioletred db7093 papayawhip ffefd5 peachpuff ffdab9 peru cd853f \
pink ffc0cb plum dda0dd powderblue b0e0e6 purple 800080 rebeccapurple 663399 red ff0000 rosybrown bc8f8f \
royalblue 4169e1 saddlebrown 8b4513 salmon fa8072 sandybrown f4a460 seagreen 2e8b57 seashell fff5ee \
sienna a0522d silver c0c0c0 skyblue 87ceeb slateblue 6a5acd slategray 708090 slategrey 708090 snow fffafa \
springgreen 00ff7f steelblue 4682b4 tan d2b48c teal 008080 thistle d8bfd8 tomato ff6347 turquoise 40e0d0 \
violet ee82ee wheat f5deb3 white ffffff whitesmoke f5f5f5 yellow ffff00 yellowgreen 9acd32";

/// A CSS color; None if the text is not one
#[must_use]
pub fn parse_css_color(text: &str) -> Option<Color> {
    let c = text.trim().to_ascii_lowercase();

    if let Some(digits) = c.strip_prefix('#') {
        return hex(digits);
    }
    if c == "transparent" {
        return Some(Color([0.0; 4]));
    }
    if let Some(digits) = named(&c) {
        return hex(digits);
    }

    let (function, inside) = c.strip_suffix(')')?.split_once('(')?;
    let parts: Vec<&str> = inside
        .split(|ch: char| ch.is_whitespace() || ch == ',' || ch == '/')
        .filter(|p| !p.is_empty())
        .collect();

    if parts.len() < 3 || parts[..3].iter().any(|p| leading_number(p).is_nan()) {
        return None;
    }

    let a = parts.get(3).map_or(1.0, |p| unit(fraction(p, 1.0)));

    match function {
        "rgb" | "rgba" => {
            let channel = |p: &str| unit(fraction(p, 255.0));

            Some(Color([channel(parts[0]), channel(parts[1]), channel(parts[2]), a]))
        }
        "hsl" | "hsla" => {
            let h = leading_number(parts[0]) / 360.0;
            let [r, g, b] = hsl(
                h,
                unit(leading_number(parts[1]) / 100.0),
                unit(leading_number(parts[2]) / 100.0),
            );

            Some(Color([r, g, b, a]))
        }
        _ => None,
    }
}

/// The `rrggbb` of a named color
fn named(name: &str) -> Option<&'static str> {
    let mut words = NAMES.split(' ');

    while let (Some(n), Some(digits)) = (words.next(), words.next()) {
        if n == name {
            return Some(digits);
        }
    }

    None
}

fn hex(digits: &str) -> Option<Color> {
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) || ![3, 4, 6, 8].contains(&digits.len()) {
        return None;
    }

    let full: String = if digits.len() <= 4 {
        digits.chars().flat_map(|h| [h, h]).collect()
    } else {
        digits.to_owned()
    };
    let byte = |i: usize| f64::from(u8::from_str_radix(&full[i..i + 2], 16).unwrap_or(0)) / 255.0;

    Some(Color([
        byte(0),
        byte(2),
        byte(4),
        if full.len() == 8 { byte(6) } else { 1.0 },
    ]))
}

/// A channel in [0, 1], 0 if not a number
fn unit(v: f64) -> f64 {
    if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 }
}

/// A part over `whole`, or a percentage of 1
fn fraction(p: &str, whole: f64) -> f64 {
    if p.ends_with('%') {
        leading_number(p) / 100.0
    } else {
        leading_number(p) / whole
    }
}

/// The number a text starts with, as JavaScript's `parseFloat` reads it (`12%` is 12); NaN without one
fn leading_number(p: &str) -> f64 {
    let end = p
        .char_indices()
        .take_while(|&(i, ch)| ch.is_ascii_digit() || ch == '.' || ((ch == '-' || ch == '+') && i == 0) || ch == 'e')
        .map(|(i, ch)| i + ch.len_utf8())
        .last()
        .unwrap_or(0);

    // The longest start that reads (an exponent without its digits left out)
    (1..=end).rev().find_map(|n| p[..n].parse().ok()).unwrap_or(f64::NAN)
}

fn hsl(h: f64, s: f64, l: f64) -> [f64; 3] {
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let hue = |t: f64| {
        let u = ((t % 1.0) + 1.0) % 1.0;

        if u < 1.0 / 6.0 {
            p + (q - p) * 6.0 * u
        } else if u < 0.5 {
            q
        } else if u < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - u) * 6.0
        } else {
            p
        }
    };

    [hue(h + 1.0 / 3.0), hue(h), hue(h - 1.0 / 3.0)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_colors_are_read() {
        assert_eq!(parse_css_color("#ff0000"), Some(Color([1.0, 0.0, 0.0, 1.0])));
        assert_eq!(parse_css_color(" #F00 "), Some(Color([1.0, 0.0, 0.0, 1.0])));
        assert_eq!(parse_css_color("navy").map(|c| c.0[2]), Some(128.0 / 255.0));
        assert_eq!(
            parse_css_color("rgba(255, 0, 0, 50%)"),
            Some(Color([1.0, 0.0, 0.0, 0.5]))
        );
        assert_eq!(
            parse_css_color("rgb(255 0 0 / 0.25)"),
            Some(Color([1.0, 0.0, 0.0, 0.25]))
        );
        assert_eq!(parse_css_color("transparent"), Some(Color([0.0; 4])));

        let [r, g, b, _] = parse_css_color("hsl(35, 8%, 85%)").expect("a color").0;

        assert!((r - 0.862).abs() < 1e-9 && (g - 0.852).abs() < 1e-9 && (b - 0.838).abs() < 1e-9);
        assert_eq!(parse_css_color("not a color"), None);
        assert_eq!(parse_css_color("#12345"), None);
        assert_eq!(parse_css_color("rgb(1, 2)"), None);
    }
}
