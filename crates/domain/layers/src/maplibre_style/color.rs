//! CSS colors, as a style writes them: `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()` and `rgba()`, `hsl()` and
//! `hsla()` (comma or space syntax, `/` before the alpha, percentages), the CSS named colors and `transparent`.

use super::value::number_text;

/// Red, green, blue and alpha from 0 to 1, not premultiplied
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color(pub [f64; 4]);

impl Color {
    /// As CSS (`rgba(r,g,b,a)`, the channels rounded to whole numbers of 255)
    #[must_use]
    pub fn css(self) -> String {
        let [r, g, b, a] = self.0;
        let channel = |c: f64| (c * 255.0).round() as u8;

        format!("rgba({},{},{},{})", channel(r), channel(g), channel(b), number_text(a))
    }

    /// Mixed with `other`, `t` of the way to it (each channel, not premultiplied, as MapLibre interpolates in RGB)
    #[must_use]
    pub fn mix(self, other: Self, t: f64) -> Self {
        Self(lerp4(self.0, other.0, t))
    }

    /// Mixed with `other` in CIE Lab (`interpolate-lab`)
    #[must_use]
    pub fn mix_lab(self, other: Self, t: f64) -> Self {
        Self(lab_to_rgb(lerp4(rgb_to_lab(self.0), rgb_to_lab(other.0), t))).clamped()
    }

    /// Mixed with `other` in HCL, its hue the shorter way round (`interpolate-hcl`); a gray's hue is the other color's
    #[must_use]
    #[expect(
        clippy::float_cmp,
        reason = "MapLibre's own test: a lightness of exactly 0 or 1, black or white"
    )]
    pub fn mix_hcl(self, other: Self, t: f64) -> Self {
        let ([h0, c0, l0, a0], [h1, c1, l1, a1]) = (rgb_to_hcl(self.0), rgb_to_hcl(other.0));
        let (hue, chroma) = match (h0.is_nan(), h1.is_nan()) {
            (false, false) => {
                let mut dh = h1 - h0;

                if h1 > h0 && dh > 180.0 {
                    dh -= 360.0;
                } else if h1 < h0 && h0 - h1 > 180.0 {
                    dh += 360.0;
                }

                (h0 + t * dh, None)
            }
            (false, true) => (h0, (l1 == 1.0 || l1 == 0.0).then_some(c0)),
            (true, false) => (h1, (l0 == 1.0 || l0 == 0.0).then_some(c1)),
            (true, true) => (f64::NAN, None),
        };
        let chroma = chroma.unwrap_or(c0 + (c1 - c0) * t);

        Self(hcl_to_rgb([hue, chroma, l0 + (l1 - l0) * t, a0 + (a1 - a0) * t])).clamped()
    }

    /// Its channels within 0 and 1: a color mixed in Lab or HCL may fall outside sRGB
    fn clamped(self) -> Self {
        Self(self.0.map(|c| c.clamp(0.0, 1.0)))
    }
}

fn lerp4(a: [f64; 4], b: [f64; 4], t: f64) -> [f64; 4] {
    [0, 1, 2, 3].map(|i| a[i] + (b[i] - a[i]) * t)
}

// CIE Lab and HCL as MapLibre's `color_spaces.ts` computes them: sRGB through XYZ, white D50
const XN: f64 = 0.96422;
const YN: f64 = 1.0;
const ZN: f64 = 0.82521;
const T0: f64 = 4.0 / 29.0;
const T1: f64 = 6.0 / 29.0;
const T2: f64 = 3.0 * T1 * T1;
const T3: f64 = T1 * T1 * T1;

fn rgb_to_xyz(x: f64) -> f64 {
    if x.abs() <= 0.04045 {
        x / 12.92
    } else {
        x.signum() * ((x.abs() + 0.055) / 1.055).powf(2.4)
    }
}

fn xyz_to_lab(t: f64) -> f64 {
    if t > T3 { t.powf(1.0 / 3.0) } else { t / T2 + T0 }
}

fn lab_to_xyz(t: f64) -> f64 {
    if t > T1 { t * t * t } else { T2 * (t - T0) }
}

fn xyz_to_rgb(x: f64) -> f64 {
    if x.abs() <= 0.00304 {
        12.92 * x
    } else {
        x.signum() * (1.055 * x.abs().powf(1.0 / 2.4) - 0.055)
    }
}

#[expect(
    clippy::float_cmp,
    reason = "MapLibre's own test: a gray, its three channels the same"
)]
fn rgb_to_lab([r, g, b, alpha]: [f64; 4]) -> [f64; 4] {
    let (r, g, b) = (rgb_to_xyz(r), rgb_to_xyz(g), rgb_to_xyz(b));
    let y = xyz_to_lab((0.222_504_5 * r + 0.716_878_6 * g + 0.060_616_9 * b) / YN);
    let (x, z) = if r == g && g == b {
        (y, y)
    } else {
        (
            xyz_to_lab((0.436_074_7 * r + 0.385_064_9 * g + 0.143_080_4 * b) / XN),
            xyz_to_lab((0.013_932_2 * r + 0.097_104_5 * g + 0.714_173_3 * b) / ZN),
        )
    };

    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z), alpha]
}

fn lab_to_rgb([l, a, b, alpha]: [f64; 4]) -> [f64; 4] {
    let y = (l + 16.0) / 116.0;
    let x = if a.is_nan() { y } else { y + a / 500.0 };
    let z = if b.is_nan() { y } else { y - b / 200.0 };
    let (x, y, z) = (XN * lab_to_xyz(x), YN * lab_to_xyz(y), ZN * lab_to_xyz(z));

    [
        xyz_to_rgb(3.133_856_1 * x - 1.616_866_7 * y - 0.490_614_6 * z),
        xyz_to_rgb(-0.978_768_4 * x + 1.916_141_5 * y + 0.033_454 * z),
        xyz_to_rgb(0.071_945_3 * x - 0.228_991_4 * y + 1.405_242_7 * z),
        alpha,
    ]
}

/// Hue (degrees, NaN for a gray), chroma, lightness, alpha
fn rgb_to_hcl(rgba: [f64; 4]) -> [f64; 4] {
    let [l, a, b, alpha] = rgb_to_lab(rgba);
    let c = a.hypot(b);
    let hue = if (c * 1e4).round() == 0.0 {
        f64::NAN
    } else {
        b.atan2(a).to_degrees().rem_euclid(360.0)
    };

    [hue, c, l, alpha]
}

fn hcl_to_rgb([h, c, l, alpha]: [f64; 4]) -> [f64; 4] {
    let h = if h.is_nan() { 0.0 } else { h.to_radians() };

    lab_to_rgb([l, h.cos() * c, h.sin() * c, alpha])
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

/// A CSS color, in the forms of MapLibre's `parseCssColor`: a name, `#`, `rgb()` and `hsl()`; None if the text is not
/// one. `oklch()`, `oklab()` and `color(display-p3 …)`, which it reads too, are not read here
#[must_use]
pub fn parse_css_color(text: &str) -> Option<Color> {
    let c = text.trim().to_ascii_lowercase();

    if let Some(digits) = c.strip_prefix('#') {
        return hex(digits);
    }
    if c == "transparent" {
        return Some(Color([0.0; 4]));
    }

    let Some((function, inside)) = c.strip_suffix(')').and_then(|c| c.split_once('(')) else {
        return named(&c).and_then(hex);
    };
    let parts = color_parts(inside)?;
    // MapLibre reads a hue in degrees only: in turns, radians or gradians, the text is not a color
    let is_hsl = function.starts_with("hsl");
    let is_number = |(i, part): (usize, &&str)| {
        let number = part.strip_suffix(if is_hsl && i == 0 { "deg" } else { "%" });

        !leading_number(part).is_nan() && number_and_rest(number.unwrap_or(part)).1.is_empty()
    };

    if !parts.iter().enumerate().all(is_number) {
        return None;
    }

    // The channels are all percentages or all numbers; a saturation and a lightness are percentages
    let percentages = parts[..3].iter().filter(|part| part.ends_with('%')).count();
    let is_consistent = if is_hsl {
        percentages == 2
    } else {
        percentages == 0 || percentages == 3
    };

    if !is_consistent {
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

/// The CSS color `option` is given
///
/// # Errors
///
/// `css` is not a CSS color: the error names the option and what it was given
pub fn css_color(option: &str, css: &str) -> Result<Color, String> {
    parse_css_color(css).ok_or_else(|| format!("{option}: \"{css}\" is not a CSS color"))
}

/// The three channels of a color function, then its alpha if any, from what is between its parentheses: commas between
/// all of them, or spaces between the channels and a slash before the alpha; None for a mix of the two
fn color_parts(inside: &str) -> Option<Vec<&str>> {
    let parts: Vec<&str> = if inside.contains(',') {
        inside.split(',').map(str::trim).collect()
    } else {
        let (channels, alpha) = inside
            .split_once('/')
            .map_or((inside, None), |(channels, alpha)| (channels, Some(alpha.trim())));
        let channels: Vec<&str> = channels.split_whitespace().collect();

        if channels.len() != 3 {
            return None;
        }

        channels.into_iter().chain(alpha).collect()
    };

    (3..=4).contains(&parts.len()).then_some(parts)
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
    let digits: Vec<u32> = digits.chars().map(|h| h.to_digit(16)).collect::<Option<_>>()?;
    let bytes: Vec<u32> = match digits.len() {
        3 | 4 => digits.iter().map(|d| d * 17).collect(),
        6 | 8 => digits
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[high, low]| high * 16 + low)
            .collect(),
        _ => return None,
    };
    let channel = |i: usize| bytes.get(i).map_or(1.0, |&byte| f64::from(byte) / 255.0);

    Some(Color([0, 1, 2, 3].map(channel)))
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

/// The number a text starts with (`12%` is 12); NaN without one
fn leading_number(text: &str) -> f64 {
    number_and_rest(text).0
}

/// The number a text starts with, as JavaScript's `parseFloat` reads it, exact to 15 digits (NaN without one), and what
/// follows it. Not the standard library's `parse`: its tables add 14 KB to the map module, which every page downloads
/// before its first image
fn number_and_rest(text: &str) -> (f64, &str) {
    let (sign, text) = signed(text);
    let (whole, whole_digits, text) = digits(text);
    let (decimals, decimal_digits, text) = text.strip_prefix('.').map_or((0.0, 0, text), digits);

    if whole_digits + decimal_digits == 0 {
        return (f64::NAN, text);
    }

    let (exponent_sign, exponent) = text.strip_prefix('e').map_or((1.0, ""), signed);
    let (exponent, exponent_digits, after) = digits(exponent);
    let rest = if exponent_digits > 0 { after } else { text };
    // Past 400, more than any f64 has
    let exponent = (exponent_sign * exponent).clamp(-400.0, 400.0) as i32;
    let power = exponent - decimal_digits;
    let number = whole * 10f64.powi(decimal_digits) + decimals;

    // Divided by a whole power of ten, which is exact, rather than multiplied by a tenth, which is not
    let number = if power < 0 {
        number / 10f64.powi(-power)
    } else {
        number * 10f64.powi(power)
    };

    (sign * number, rest)
}

/// The sign a text starts with, 1 or -1, and what follows it
fn signed(text: &str) -> (f64, &str) {
    match text.strip_prefix('-') {
        Some(rest) => (-1.0, rest),
        None => (1.0, text.strip_prefix('+').unwrap_or(text)),
    }
}

/// The whole number a text starts with, how many digits it has, and what follows it
fn digits(text: &str) -> (f64, i32, &str) {
    let rest = text.trim_start_matches(|c: char| c.is_ascii_digit());
    let count = text.len() - rest.len();
    let number = text
        .bytes()
        .take(count)
        .fold(0.0, |n, d| n * 10.0 + f64::from(d - b'0'));

    (number, count as i32, rest)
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
        assert_eq!(
            parse_css_color("#1a2b3c80"),
            Some(Color([26.0, 43.0, 60.0, 128.0].map(|c| c / 255.0)))
        );
        assert_eq!(parse_css_color("#8421"), parse_css_color("#88442211"));

        let [r, g, b, _] = parse_css_color("hsl(35, 8%, 85%)").expect("a color").0;

        assert!((r - 0.862).abs() < 1e-9 && (g - 0.852).abs() < 1e-9 && (b - 0.838).abs() < 1e-9);
        assert_eq!(parse_css_color("not a color"), None);
        assert_eq!(parse_css_color("#12345"), None);
        assert_eq!(parse_css_color("rgb(1, 2)"), None);
    }

    #[test]
    fn a_color_with_a_part_that_is_not_one_is_none() {
        // As MapLibre's `parseCssColor`: a hue in degrees only, an alpha that is a number or a percentage
        for text in [
            "hsl(0.5turn 100% 50%)",
            "hsl(3.14rad, 100%, 50%)",
            "hsl(200grad 100% 50%)",
            "rgb(255 0 0 / half)",
            "rgba(255, 0, 0, 0.5x)",
            "rgb(1, 2, 3, 4, 5)",
            "rgb(1.2.3, 2, 3)",
        ] {
            assert_eq!(parse_css_color(text), None, "{text}");
        }
        for text in ["hsla(120deg, 100%, 50%, .5)", "hsl(12e1 100% 50% / 50%)"] {
            let Color(green) = parse_css_color(text).expect(text);

            assert!(
                green
                    .iter()
                    .zip([0.0, 1.0, 0.0, 0.5])
                    .all(|(a, b)| (a - b).abs() < 1e-12),
                "{text}: {green:?}"
            );
        }
    }

    #[test]
    fn a_color_mixing_two_ways_of_writing_is_none() {
        // The forms `parseCssColor` refuses: commas and spaces together, a percentage beside a number, a saturation
        // and a lightness that are no percentages, an alpha after a space or after the other form's separator
        for text in [
            "rgb(1, 2 3)",
            "rgb(1 2, 3)",
            "rgb(10%, 20, 30)",
            "hsl(120, 100, 50)",
            "hsl(120%, 100%, 50%)",
            "rgb(1 2 3 0.5)",
            "rgb(1 2 3, 0.5)",
            "rgb(1, 2, 3 / 0.5)",
            "rgb(1,, 2, 3)",
        ] {
            assert_eq!(parse_css_color(text), None, "{text}");
        }
        for text in [
            "rgb(255,0,0)",
            "rgb( 100% 0% 0% )",
            "rgba(255 0 0/1)",
            "rgba(255, 0, 0, 100%)",
        ] {
            assert_eq!(parse_css_color(text), Some(Color([1.0, 0.0, 0.0, 1.0])), "{text}");
        }
    }

    #[test]
    fn a_number_is_read_as_parse_float_reads_it() {
        for (text, number) in [
            ("12%", 12.0),
            ("-.5", -0.5),
            ("+3.", 3.0),
            ("0.123456789", 0.123_456_789),
            ("1.2.3", 1.2),
            ("2e1%", 20.0),
            ("2em", 2.0),
            ("1e5px", 1e5),
            ("0.30196078431372", 0.301_960_784_313_72),
            ("1e2deg", 100.0),
            ("1d2e3", 1.0),
            ("1e-7", 1e-7),
        ] {
            assert_eq!(leading_number(text), number, "{text}");
        }
        assert!((leading_number("1e-7") - 1e-7).abs() < 1e-20);
        // As the standard library reads the channels and alphas of a color
        for thousandths in 0..=1000 {
            let text = format!("{}", f64::from(thousandths) / 1000.0);

            assert_eq!(Ok(leading_number(&text)), text.parse(), "{text}");
        }
        for text in ["", "-", ".", "e2", "none"] {
            assert!(leading_number(text).is_nan(), "{text}");
        }
    }
}
