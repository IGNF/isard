//! The URL of a tile from its source's template: `{z}`, `{x}`, `{y}` (WMTS, XYZ), `{-y}` (TMS) or `{bbox}` (a WMS `GetMap` in
//! EPSG:3857, an `ArcGIS` `exportImage`), a file of tiles' URL (`pmtiles://`, `mbtiles://`), the template of a series
//! at one of its times (`{time}`), and a value put in it as JavaScript's `encodeURIComponent` puts it

use super::archive::Kind;
use isard_geodesy::body::Body;

/// The URL of tile `z/x/y` from `template`: `{z}`, `{x}`, `{y}` (its row from the north) or `{-y}` (from the south, as a
/// TMS server counts them), or `{bbox}` in the Mercator metres of `body`; a
/// file's URL (`pmtiles://<file>`, `mbtiles://<file>`) names its tiles `<file>/{z}/{x}/{y}`, as MapLibre's protocol
#[must_use]
pub fn tile_url(template: &str, (z, x, y): (u8, u32, u32), body: &Body) -> String {
    if Kind::of_url(template).is_some() && !template.contains("{z}") {
        return format!("{template}/{z}/{x}/{y}");
    }

    let url = template
        .replace("{z}", &z.to_string())
        .replace("{x}", &x.to_string())
        .replace("{y}", &y.to_string())
        .replace(
            "{-y}",
            &((1u64 << z.min(32)) - 1).saturating_sub(u64::from(y)).to_string(),
        );

    if url.contains("{bbox}") {
        url.replace("{bbox}", &bbox((z, x, y), body))
    } else {
        url
    }
}

/// The URL of a tile of a source in another grid (`reprojection`): `{z}` its matrix's identifier, `{x}` its column,
/// `{y}` its row from the north, `{bbox}` its box in the source's CRS (minimum x, minimum y, maximum x, maximum y),
/// `{width}` and `{height}` its pixels, the numbers written as JavaScript writes them
#[must_use]
pub fn grid_tile_url(
    template: &str,
    matrix: &str,
    (col, row): (i64, i64),
    bbox: [f64; 4],
    (width, height): (f64, f64),
) -> String {
    // `+ 0.0` writes a negative zero as 0, as JavaScript does
    let bbox = bbox.map(|v| (v + 0.0).to_string()).join(",");

    template
        .replace("{z}", matrix)
        .replace("{x}", &col.to_string())
        .replace("{y}", &row.to_string())
        .replace("{bbox}", &bbox)
        .replace("{width}", &width.to_string())
        .replace("{height}", &height.to_string())
}

/// The template of a series at one of its times: `{time}` (or `%7Btime%7D`, the template passed through a URL
/// encoder; either in any case) replaced by `time`, as the server takes it (`2024-06-01`, a year, a layer's name)
#[must_use]
pub fn at_time(template: &str, time: &str) -> String {
    const MARKS: [&[u8]; 2] = [b"{time}", b"%7btime%7d"];
    // Scanned as bytes, without `str::find` nor string slices: the map module's WebAssembly 4 KB smaller (gzipped)
    let mut rest = template.as_bytes();
    let mut url = Vec::with_capacity(template.len() + time.len());

    while let Some(&byte) = rest.first() {
        let mark = MARKS.iter().find(|mark| {
            rest.get(..mark.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(mark))
        });

        if let Some(mark) = mark {
            url.extend_from_slice(time.as_bytes());
            rest = rest.get(mark.len()..).unwrap_or_default();
        } else {
            url.push(byte);
            rest = rest.get(1..).unwrap_or_default();
        }
    }

    // Both strings are UTF-8 and the marks ASCII: the bytes are cut between characters only
    String::from_utf8(url).unwrap_or_default()
}

/// Box of a tile in the Mercator metres of the body (EPSG:3857 on the Earth), `west,south,east,north`, for a WMS
/// `GetMap` or an `ArcGIS` `exportImage`
#[must_use]
pub fn bbox((z, x, y): (u8, u32, u32), body: &Body) -> String {
    let half = body.half_world();
    let n = f64::from(1u32 << z.min(31));
    let (min, max) = (
        [f64::from(x) / n, f64::from(y) / n],
        [f64::from(x + 1) / n, f64::from(y + 1) / n],
    );
    let east = |m: f64| -half + m * 2.0 * half;
    let north = |m: f64| half - m * 2.0 * half;

    format!("{},{},{},{}", east(min[0]), north(max[1]), east(max[0]), north(min[1]))
}

/// A URL's component escaped as JavaScript's `encodeURIComponent` escapes it
#[must_use]
pub fn encode_component(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// A URL's component as it was before `encode_component` escaped it; none where an escape is cut short or the bytes
/// are not UTF-8
#[must_use]
pub fn decode_component(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();

    while let [first, after @ ..] = rest {
        if *first == b'%' {
            let (escape, after) = after.split_at_checked(2)?;

            bytes.push(u8::from_str_radix(std::str::from_utf8(escape).ok()?, 16).ok()?);
            rest = after;
        } else {
            bytes.push(*first);
            rest = after;
        }
    }

    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_from_the_south_is_the_mirror_of_the_one_from_the_north() {
        // TMS 1.0 (OSGeo): row 0 at the south, 2^3 rows at level 3
        for (y, row) in [(0, 7), (2, 5), (7, 0)] {
            assert_eq!(
                tile_url("https://t/{z}/{x}/{-y}.pbf", (3, 4, y), &Body::EARTH),
                format!("https://t/3/4/{row}.pbf")
            );
        }
    }

    #[test]
    fn a_file_s_tiles_are_named_after_it() {
        assert_eq!(
            tile_url("pmtiles://https://f/a.pmtiles", (3, 4, 2), &Body::EARTH),
            "pmtiles://https://f/a.pmtiles/3/4/2"
        );
        assert_eq!(
            tile_url("mbtiles://f.mbtiles/{z}/{x}/{y}", (3, 4, 2), &Body::EARTH),
            "mbtiles://f.mbtiles/3/4/2"
        );
    }

    #[test]
    fn a_series_template_takes_its_time_wherever_it_is_marked() {
        assert_eq!(
            at_time("https://t/{time}/{z}/{x}/{y}.png?t=%7BTime%7D", "2024-06-01"),
            "https://t/2024-06-01/{z}/{x}/{y}.png?t=2024-06-01"
        );
        assert_eq!(at_time("https://t/{TIME}/a", "2020"), "https://t/2020/a");
        assert_eq!(
            at_time("https://t/{z}/{x}/{y}.png", "2020"),
            "https://t/{z}/{x}/{y}.png"
        );
    }

    #[test]
    fn urls_fill_the_template() {
        assert_eq!(
            tile_url("https://t/{z}/{x}/{y}.png", (3, 4, 2), &Body::EARTH),
            "https://t/3/4/2.png"
        );
        // The whole world at level 0: EPSG:3857 on the Earth
        assert_eq!(
            bbox((0, 0, 0), &Body::EARTH),
            "-20037508.342789244,-20037508.342789244,20037508.342789244,20037508.342789244"
        );

        let v: Vec<f64> = bbox((3, 4, 2), &Body::EARTH)
            .split(',')
            .map(|s| s.parse().unwrap())
            .collect();

        assert!(v[0] < v[2] && v[1] < v[3]);

        // The Moon's Mercator metres: its half circumference
        let moon: Vec<f64> = bbox((1, 1, 0), &Body::MOON)
            .split(',')
            .map(|s| s.parse().unwrap())
            .collect();
        let half = std::f64::consts::PI * 1_737_400.0;

        assert!(moon[0].abs() < 1e-6 && moon[1].abs() < 1e-6, "{moon:?}");
        assert!(
            (moon[2] - half).abs() < 1e-6 && (moon[3] - half).abs() < 1e-6,
            "{moon:?}"
        );
    }

    #[test]
    fn a_component_decodes_to_what_was_encoded() {
        let text = r#"{"tiles":"https://s/{z}/{y}/{x}.pbf?clé=é"}"#;
        let encoded = encode_component(text);

        assert!(!encoded.contains(['/', '{', '"']));
        assert_eq!(decode_component(&encoded).as_deref(), Some(text));
        assert_eq!(decode_component("a%2"), None);
        assert_eq!(decode_component("%FF"), None);
    }
}
