//! The URL of a tile from its source's template: `{z}`, `{x}`, `{y}` (WMTS, XYZ) or `{bbox}` (a WMS `GetMap` in
//! EPSG:3857, an `ArcGIS` `exportImage`), a file of tiles' URL (`pmtiles://`, `mbtiles://`), and a value put in it as
//! JavaScript's `encodeURIComponent` puts it

use super::archive::Kind;
use isard_geodesy::body::Body;

/// The URL of tile `z/x/y` from `template`: `{z}`, `{x}`, `{y}`, or `{bbox}` in the Mercator metres of `body`; a
/// file's URL (`pmtiles://<file>`, `mbtiles://<file>`) names its tiles `<file>/{z}/{x}/{y}`, as MapLibre's protocol
#[must_use]
pub fn tile_url(template: &str, (z, x, y): (u8, u32, u32), body: &Body) -> String {
    if Kind::of_url(template).is_some() && !template.contains("{z}") {
        return format!("{template}/{z}/{x}/{y}");
    }

    let url = template
        .replace("{z}", &z.to_string())
        .replace("{x}", &x.to_string())
        .replace("{y}", &y.to_string());

    if url.contains("{bbox}") {
        url.replace("{bbox}", &bbox((z, x, y), body))
    } else {
        url
    }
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
