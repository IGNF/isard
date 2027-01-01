//! Domain · `tile_template` — the URL of a tile from its source's template: `{z}`, `{x}`, `{y}` (WMTS, XYZ), `{-y}` (TMS)
//! or `{bbox}` (a WMS `GetMap` in EPSG:3857, an `ArcGIS` `exportImage`), a file of tiles' URL (`pmtiles://`,
//! `mbtiles://`), and the template of a series at one of its times (`{time}`); does not know what the tiles hold, nor
//! how they are downloaded.

use isard_geodesy::body::Body;
use isard_geodesy::crs::is_north_first;
use isard_system::url::decoded;
use std::str::FromStr;

/// The kinds of files that hold tiles
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    /// A `PMTiles` archive (`pmtiles://`)
    Pmtiles,
    /// An `MBTiles` file (`mbtiles://`)
    Mbtiles,
    /// A `GeoPackage`'s tile tables (`gpkg://`)
    Geopackage,
    /// A Cloud-Optimized `GeoTIFF`: no URL of these names it, its tiles are read by `xyz::cog` (`cog://`)
    Cog,
}

impl FileKind {
    /// The kind of a URL `pmtiles://…`, `mbtiles://…` or `gpkg://…` and the file's URL after it; None for another URL
    #[must_use]
    pub fn of_url(url: &str) -> Option<(Self, &str)> {
        [
            ("pmtiles://", Self::Pmtiles),
            ("mbtiles://", Self::Mbtiles),
            ("gpkg://", Self::Geopackage),
        ]
        .into_iter()
        .find_map(|(scheme, kind)| url.strip_prefix(scheme).map(|file| (kind, file)))
    }
}

/// The URL of tile `z/x/y` from `template`: `{z}`, `{x}`, `{y}` (its row from the north) or `{-y}` (from the south, as a
/// TMS server counts them), or `{bbox}` in the Mercator metres of `body`; a
/// file's URL (`pmtiles://<file>`, `mbtiles://<file>`) names its tiles `<file>/{z}/{x}/{y}`, as MapLibre's protocol
#[must_use]
pub fn tile_url(template: &str, (z, x, y): (u8, u32, u32), body: &Body) -> String {
    if FileKind::of_url(template).is_some() && !template.contains("{z}") {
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

/// The file and the position (level, column, row) of the tile a URL `<scheme><file>/<level>/<column>/<row>` names; None
/// for another URL
pub(crate) fn tile_of_file<'a, Level: FromStr>(url: &'a str, scheme: &str) -> Option<(&'a str, (Level, u32, u32))> {
    let mut parts = url.strip_prefix(scheme)?.rsplitn(4, '/');
    let row = parts.next()?.parse().ok()?;
    let column = parts.next()?.parse().ok()?;
    let level = parts.next()?.parse().ok()?;
    let file = parts.next().filter(|file| !file.is_empty())?;

    Some((file, (level, column, row)))
}

/// The URL of a tile of a source in another grid (`xyz::reprojection`): `{z}` its matrix's identifier, `{x}` its column,
/// `{y}` its row from the north, `{bbox}` its box in the source's CRS (minimum x, minimum y, maximum x, maximum y; the
/// latitudes before the longitudes where WMS 1.3 wants them, `takes_latitude_first`), `{width}` and `{height}` its pixels, the numbers written as JavaScript writes them
#[must_use]
pub fn grid_tile_url(
    template: &str,
    matrix: &str,
    (col, row): (i64, i64),
    [x0, y0, x1, y1]: [f64; 4],
    (width, height): (f64, f64),
) -> String {
    let bbox = if takes_latitude_first(template) {
        [y0, x0, y1, x1]
    } else {
        [x0, y0, x1, y1]
    };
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

/// Whether a template's `{bbox}` is that of a WMS 1.3 `GetMap` in a CRS the authority writes latitude first (`EPSG:4326`,
/// `EPSG:4258`…): the standard puts the box in the CRS's own axis order (OGC 06-042, 6.7.2). WMS 1.1 always puts x
/// first, and so does 1.3 in `CRS:84`
fn takes_latitude_first(template: &str) -> bool {
    if !template.contains("{bbox}") {
        return false;
    }

    let parameter = |wanted: &str| {
        template
            .split(['?', '&'])
            .filter_map(|part| part.split_once('='))
            .find_map(|(name, value)| name.eq_ignore_ascii_case(wanted).then_some(value))
    };

    parameter("VERSION").is_some_and(|version| version.starts_with("1.3"))
        && parameter("CRS")
            .and_then(decoded)
            .is_some_and(|crs| is_north_first(&crs))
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
    fn a_wms_1_3_box_is_in_the_axis_order_of_its_crs() {
        // Around Paris: longitudes 2 to 3, latitudes 48 to 49
        let asked = |query: &str| {
            let template = format!("https://wms.test/?SERVICE=WMS&{query}&BBOX={{bbox}}");
            let url = grid_tile_url(&template, "0", (0, 0), [2.0, 48.0, 3.0, 49.0], (256.0, 256.0));

            url.rsplit_once('=').map(|(_, bbox)| bbox.to_owned()).expect("a box")
        };

        for crs in ["EPSG:4326", "EPSG:4258", "EPSG:4171", "EPSG%3A4258"] {
            assert_eq!(asked(&format!("VERSION=1.3.0&CRS={crs}")), "48,2,49,3", "{crs}");
        }
        assert_eq!(asked("version=1.3.0&crs=EPSG:4258"), "48,2,49,3");
        // x first: the CRSs written so, and WMS 1.1 whatever the CRS
        for query in [
            "VERSION=1.3.0&CRS=CRS:84",
            "VERSION=1.3.0&CRS=EPSG:2154",
            "VERSION=1.1.1&SRS=EPSG:4258",
        ] {
            assert_eq!(asked(query), "2,48,3,49", "{query}");
        }
    }
}
