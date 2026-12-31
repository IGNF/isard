//! CSV read into columns: a feature per row, a point from its longitude and latitude columns (a decimal comma read as
//! a point, as French files separated by semicolons write them), or the geometry of its WKT column (`wkt`); the other
//! columns as properties. A column has one type: numbers when every filled cell reads as one, an empty cell null; else
//! texts, an empty cell an empty text. So a column of
//! commune codes stays text as soon as one has a leading zero (`01053`), which no number has: `75056` beside it is a
//! text too. A row without a position has no geometry. Quoted fields hold separators, line breaks and doubled quotes
//! (RFC 4180). A CSV does not say its encoding: UTF-8 when it reads as such, else Windows-1252, as a Shapefile's
//! attributes (Excel's "CSV" on a French Windows). The positions stay in the file's CRS: the layer says which
//! (`CsvOptions::crs` in the API).

use super::encoding::Encoding;
use super::wkt;
use crate::features::{Features, FeaturesWriter, Kind, PropertyValue};
use std::borrow::Cow;

/// Which columns hold the positions, and the separator: each found from the header when not given
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// The column of the longitudes (or x), default the first named lon, lng, long, longitude or x
    pub lon: Option<String>,
    /// The column of the latitudes (or y), default the first named lat, latitude or y
    pub lat: Option<String>,
    /// A column of WKT geometries, over `lon` and `lat`; default the first named wkt, geometry, geom or `the_geom`
    pub wkt: Option<String>,
    /// The separator, default the one of `,`, `;` and tab the first line has most of
    pub delimiter: Option<char>,
}

/// The text of a CSV without its byte order mark. One that has the mark is UTF-8, even with a damaged byte
fn text_of(bytes: &[u8]) -> Cow<'_, str> {
    if let Some(marked) = bytes.strip_prefix(b"\xef\xbb\xbf") {
        return String::from_utf8_lossy(marked);
    }

    match std::str::from_utf8(bytes) {
        Ok(text) => Cow::Borrowed(text),
        Err(_) => Cow::Owned(Encoding::Windows1252.decode(bytes)),
    }
}

/// The rows of a CSV text, those with only empty fields left out
fn rows(text: &str, delimiter: char) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();

    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' && chars.peek() == Some(&'"') {
                field.push('"');
                chars.next();
            } else if c == '"' {
                quoted = false;
            } else {
                field.push(c);
            }
        } else if c == '"' && field.is_empty() {
            quoted = true;
        } else if c == delimiter {
            row.push(std::mem::take(&mut field));
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut field));
            out.push(std::mem::take(&mut row));
        } else {
            field.push(c);
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        out.push(row);
    }
    out.retain(|r: &Vec<String>| r.iter().any(|f| !f.is_empty()));

    out
}

/// Whether a text reads as one of JSON's numbers (RFC 8259, section 6): `-?(0|[1-9]\d*)(\.\d+)?([eE][-+]?\d+)?`
fn reads_as_number(text: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let unsigned = text.strip_prefix('-').unwrap_or(text);
    let (mantissa, exponent) = match unsigned.find(['e', 'E']) {
        Some(at) => (&unsigned[..at], Some(&unsigned[at + 1..])),
        None => (unsigned, None),
    };
    let (integer, fraction) = match mantissa.split_once('.') {
        Some((integer, fraction)) => (integer, Some(fraction)),
        None => (mantissa, None),
    };

    digits(integer)
        && (integer == "0" || !integer.starts_with('0'))
        && fraction.is_none_or(digits)
        && exponent.is_none_or(|e| digits(e.strip_prefix(['-', '+']).unwrap_or(e)))
}

/// Whether a column holds numbers: some cell filled, and every filled one reads as a number
fn holds_numbers(rows: &[Vec<String>], column: usize) -> bool {
    let mut filled = rows
        .iter()
        .filter_map(|row| row.get(column))
        .map(|field| field.trim())
        .filter(|field| !field.is_empty())
        .peekable();

    filled.peek().is_some() && filled.all(reads_as_number)
}

/// A field's value in a column of numbers (null when empty) or of texts
fn value(field: &str, numbers: bool) -> PropertyValue {
    if numbers {
        field.trim().parse().map_or(PropertyValue::Null, PropertyValue::Number)
    } else {
        PropertyValue::Text(field.to_owned())
    }
}

/// A coordinate, a decimal comma read as a point; NaN for none
fn coordinate(field: Option<&String>) -> f64 {
    field
        .map(|f| f.trim().replacen(',', ".", 1))
        .filter(|f| !f.is_empty())
        .and_then(|f| f.parse().ok())
        .unwrap_or(f64::NAN)
}

/// The column given, else the first header among `names` (case aside)
fn column(header: &[String], names: &[&str], given: Option<&String>) -> Option<usize> {
    match given {
        Some(given) => header.iter().position(|h| h.trim() == given.trim()),
        None => header
            .iter()
            .position(|h| names.contains(&h.trim().to_lowercase().as_str())),
    }
}

/// CSV's bytes in columns, its geometry read in one kind
///
/// # Errors
/// When the file has neither coordinate columns nor a WKT column
pub fn read(bytes: &[u8], options: &Options, kind: Kind) -> Result<Features, String> {
    let text = text_of(bytes);
    let first_line = text.lines().next().unwrap_or_default();
    let delimiter = options.delimiter.unwrap_or_else(|| {
        [',', ';', '\t'].into_iter().fold(',', |best, d| {
            if first_line.matches(d).count() > first_line.matches(best).count() {
                d
            } else {
                best
            }
        })
    });
    let mut rows = rows(&text, delimiter);
    let header = if rows.is_empty() { Vec::new() } else { rows.remove(0) };
    let wkt = column(&header, &["wkt", "geometry", "geom", "the_geom"], options.wkt.as_ref());
    let lon = column(&header, &["lon", "lng", "long", "longitude", "x"], options.lon.as_ref());
    let lat = column(&header, &["lat", "latitude", "y"], options.lat.as_ref());

    if wkt.is_none() && (lon.is_none() || lat.is_none()) {
        return Err(format!(
            "no coordinates in the CSV's columns ({}): name them in {{ lon, lat }} or {{ wkt }}",
            header.join(", ")
        ));
    }

    let mut writer = FeaturesWriter::new(kind);
    // Each header's column and whether it holds numbers, once: not a name hashed per cell
    let columns: Vec<(usize, usize, bool)> = header
        .iter()
        .enumerate()
        .filter(|&(i, _)| Some(i) != wkt)
        .map(|(i, name)| (i, writer.column(name), holds_numbers(&rows, i)))
        .collect();

    for row in rows {
        writer.feature();
        for &(i, column, numbers) in &columns {
            writer.set_at(column, value(row.get(i).map_or("", String::as_str), numbers));
        }
        if let Some(wkt) = wkt {
            wkt::write(row.get(wkt).map_or("", String::as_str), &mut writer.geometry);
        } else if let (Some(lon), Some(lat)) = (lon, lat) {
            let (x, y) = (coordinate(row.get(lon)), coordinate(row.get(lat)));

            if x.is_finite() && y.is_finite() {
                writer.geometry.write_point((x, y, None));
            }
        }
    }

    Ok(writer.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_from_french_semicolons_and_quoted_fields() {
        let csv =
            "\u{feff}code;nom;x;y\r\n01053;\"Bourg; centre\";5,2257;46,2052\r\n;;;\r\n02000;\"dit \"\"Laon\"\"\";;\r\n";
        let features = read(csv.as_bytes(), &Options::default(), Kind::Points).unwrap();

        assert_eq!(features.geometry.offsets, [vec![0, 1, 1]]);
        assert_eq!(features.geometry.positions, [5.2257, 46.2052]);
        assert_eq!(
            features.attributes.value("code", 0),
            PropertyValue::Text("01053".into())
        );
        assert_eq!(
            features.attributes.value("nom", 1),
            PropertyValue::Text("dit \"Laon\"".into())
        );
        assert_eq!(features.attributes.value("x", 0), PropertyValue::Text("5,2257".into()));
        assert_eq!(value("-0.5e3", true), PropertyValue::Number(-500.0));
        assert!(reads_as_number("-0.5e3") && !reads_as_number("01053") && !reads_as_number("2A004"));
        assert!(read(b"a,b\n1,2\n", &Options::default(), Kind::Points).is_err());
    }

    #[test]
    fn a_csv_that_is_not_utf8_is_windows_1252() {
        let name = |csv: &[u8]| {
            read(csv, &Options::default(), Kind::Points)
                .unwrap()
                .attributes
                .value("nom", 0)
        };
        let text = |text: &str| PropertyValue::Text(text.to_owned());

        assert_eq!(name(b"nom;lon;lat\nOrl\xe9ans \x80;1.9;47.9"), text("Orléans €"));
        assert_eq!(name("nom;lon;lat\nOrléans;1.9;47.9".as_bytes()), text("Orléans"));
        // The byte order mark says UTF-8: the damaged byte alone is lost
        assert_eq!(
            name(b"\xef\xbb\xbfnom;lon;lat\nOrl\xc3\xa9ans \xff;1.9;47.9"),
            text("Orléans \u{fffd}")
        );
    }

    #[test]
    fn a_column_has_one_type() {
        let csv =
            b"insee,population,lon,lat,note\n75056,2133111,2.35,48.85,\n01053,,5.22,46.2,\n2A004,71361,8.73,41.92,\n";
        let attributes = read(csv, &Options::default(), Kind::Points).unwrap().attributes;
        let texts = |name: &str| [0, 1, 2].map(|row| attributes.value(name, row));

        assert_eq!(
            texts("insee"),
            ["75056", "01053", "2A004"].map(|code| PropertyValue::Text(code.into()))
        );
        assert_eq!(
            texts("population"),
            [
                PropertyValue::Number(2_133_111.0),
                PropertyValue::Null,
                PropertyValue::Number(71_361.0)
            ]
        );
        // Nothing says what an empty column holds
        assert_eq!(texts("note"), [""; 3].map(|text| PropertyValue::Text(text.into())));
    }
}
