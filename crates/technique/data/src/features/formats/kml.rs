//! KML's placemarks read into columns: a feature per placemark, its points, lines (`LineString`, `LinearRing`,
//! `gx:Track`), polygons (with their holes) and `MultiGeometry` written into the layer's kind as GeoJSON's are
//! (`geojson`); its `name`, `description`, `address`, `styleUrl`, `TimeStamp` (as `time`), extended data (`Data`,
//! `SimpleData`) and the colors of its style (inline, or shared through `styleUrl` and `StyleMap`) as properties, with
//! simplestyle's names as togeojson gives them: `stroke`, `stroke-opacity`, `stroke-width`, `fill`, `fill-opacity`,
//! `marker-color` (the icon's color, `icon-color` for togeojson). `altitudeMode` is not read: every altitude given is
//! kept. A placemark's `id` is its id. Positions in longitudes and latitudes, as KML's always are.

use super::xml::{self, Element};
use crate::features::geometry::Position;
use crate::features::{Features, FeaturesWriter, Kind, PropertyValue};
use std::collections::HashMap;

/// How deep a `styleUrl` is followed through style maps
const STYLE_MAP_DEPTH: usize = 4;

/// KML's bytes in columns, its geometry read in one kind
///
/// # Errors
/// When the bytes are not well-formed XML
pub fn read(bytes: &[u8], kind: Kind) -> Result<Features, String> {
    let root = xml::parse(bytes)?;
    let mut styles = HashMap::new();
    let mut maps = HashMap::new();
    let mut found = Vec::new();

    root.descendants("Style", &mut found);
    for style in found.drain(..) {
        if let Some(id) = style.attribute("id") {
            styles.insert(id.to_owned(), style);
        }
    }
    root.descendants("StyleMap", &mut found);
    for map in found.drain(..) {
        let normal = map.children("Pair").find(|p| p.child_text("key") == Some("normal"));

        if let (Some(id), Some(url)) = (map.attribute("id"), normal.and_then(|p| p.child_text("styleUrl"))) {
            maps.insert(id.to_owned(), url.to_owned());
        }
    }

    // The style of a `styleUrl` in this document (`#id`), through its style maps
    let shared = |url: Option<&str>| {
        let mut url = url?.to_owned();

        for _ in 0..=STYLE_MAP_DEPTH {
            let id = url.split_once('#').map_or(url.as_str(), |(_, id)| id).to_owned();

            if let Some(&style) = styles.get(&id) {
                return Some(style);
            }
            url.clone_from(maps.get(&id)?);
        }

        None
    };
    let mut writer = FeaturesWriter::new(kind);

    root.descendants("Placemark", &mut found);
    for placemark in found {
        writer.feature();

        let mut polygons = Vec::new();

        placemark.descendants("Polygon", &mut polygons);
        for style in [shared(placemark.child_text("styleUrl")), placemark.child("Style")] {
            style_properties(&mut writer, style, !polygons.is_empty());
        }
        for key in ["name", "description", "address", "styleUrl"] {
            if let Some(value) = placemark.child_text(key) {
                writer.set(key.to_owned(), PropertyValue::Text(value.to_owned()));
            }
        }
        if let Some(time) = placemark.child("TimeStamp").and_then(|t| t.child_text("when")) {
            writer.set("time".to_owned(), PropertyValue::Text(time.to_owned()));
        }
        if let Some(extended) = placemark.child("ExtendedData") {
            for data in extended.children("Data") {
                if let Some(name) = data.attribute("name").filter(|n| !n.is_empty()) {
                    let value = data.child_text("value").unwrap_or_default();

                    writer.set(name.to_owned(), PropertyValue::Text(value.to_owned()));
                }
            }
            for data in extended.children("SchemaData").flat_map(|s| s.children("SimpleData")) {
                if let Some(name) = data.attribute("name").filter(|n| !n.is_empty()) {
                    writer.set(name.to_owned(), PropertyValue::Text(data.text.trim().to_owned()));
                }
            }
        }
        if let Some(id) = placemark.attribute("id") {
            writer.set_id(PropertyValue::Text(id.to_owned()));
        }
        geometries(&mut writer, placemark);
    }

    Ok(writer.finish())
}

/// A position of numbers: two or more, all finite (the fourth on left out)
fn position(values: &[f64]) -> Option<Position> {
    match values {
        [x, y, rest @ ..] if values.iter().all(|v| v.is_finite()) => Some((*x, *y, rest.first().copied())),
        _ => None,
    }
}

/// A number as KML writes it, NaN for what is not one
fn number(text: &str) -> f64 {
    text.trim().parse().unwrap_or(f64::NAN)
}

/// The positions of a `coordinates` element: `lon,lat[,alt]` tuples separated by spaces
fn positions(element: Option<&Element>) -> Vec<Position> {
    let text = element.map_or("", |e| e.text.as_str());

    text.split_whitespace()
        .filter_map(|tuple| position(&tuple.split(',').map(number).collect::<Vec<_>>()))
        .collect()
}

/// The one position of a point: its first tuple, spaces after its commas or not
fn point(element: Option<&Element>) -> Option<Position> {
    let mut values = Vec::with_capacity(3);

    for part in element?.text.split(',').take(3) {
        let mut words = part.split_whitespace();

        values.push(number(words.next().unwrap_or("")));
        // Another tuple starts after a space
        if words.next().is_some() {
            break;
        }
    }

    position(&values)
}

/// A ring's positions, its first repeated at its end when the file leaves it out
fn ring(boundary: &Element) -> Vec<Position> {
    let mut ring = positions(boundary.child("LinearRing").and_then(|r| r.child("coordinates")));

    if let Some(&first) = ring.first().filter(|&first| ring.last() != Some(first)) {
        ring.push(first);
    }

    ring
}

/// The geometries of an element (a placemark, a `MultiGeometry`), written in order
fn geometries(writer: &mut FeaturesWriter, parent: &Element) {
    for g in &parent.children {
        match g.name.as_str() {
            "Point" => {
                if let Some(p) = point(g.child("coordinates")) {
                    writer.geometry.write_point(p);
                }
            }
            "LineString" | "LinearRing" => {
                let line = positions(g.child("coordinates"));

                if line.len() >= 2 {
                    writer.geometry.write_line(&line);
                }
            }
            "Polygon" => {
                let mut rings: Vec<Vec<Position>> = g.child("outerBoundaryIs").map(ring).into_iter().collect();

                rings.extend(g.children("innerBoundaryIs").map(ring));
                if rings.first().is_some_and(|r| r.len() >= 4) {
                    rings.retain(|r| r.len() >= 4);
                    writer.geometry.write_polygon(&rings);
                }
            }
            // gx:Track: its gx:coord, `lon lat alt`
            "Track" => {
                let line: Vec<Position> = g
                    .children("coord")
                    .filter_map(|c| position(&c.text.split_whitespace().map(number).collect::<Vec<_>>()))
                    .collect();

                if line.len() >= 2 {
                    writer.geometry.write_line(&line);
                }
            }
            "MultiGeometry" | "MultiTrack" => geometries(writer, g),
            _ => {}
        }
    }
}

/// A KML color (`aabbggrr`, hexadecimal) as a CSS color and an opacity (to three decimals)
fn color(element: Option<&Element>) -> Option<(String, f64)> {
    let value = element?.child_text("color")?;
    let value = value.strip_prefix('#').unwrap_or(value);

    if value.len() != 8 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }

    let alpha = f64::from(u8::from_str_radix(&value[0..2], 16).ok()?);
    let css = format!("#{}{}{}", &value[6..8], &value[4..6], &value[2..4]).to_lowercase();

    Some((css, (alpha / 255.0 * 1000.0).round() / 1000.0))
}

/// A style's colors as simplestyle's properties; `polygon` whether the placemark has one, whose outline the style of the
/// polygons may leave out (a line sharing that style keeps its own)
fn style_properties(writer: &mut FeaturesWriter, style: Option<&Element>, polygon: bool) {
    let Some(style) = style else {
        return;
    };
    let mut set = |name: &str, value: PropertyValue| writer.set(name.to_owned(), value);
    let line = style.child("LineStyle");

    if let Some((css, opacity)) = color(line) {
        set("stroke", PropertyValue::Text(css));
        set("stroke-opacity", PropertyValue::Number(opacity));
    }
    if let Some(width) = line
        .and_then(|l| l.child_text("width"))
        .map(number)
        .filter(|w| w.is_finite())
    {
        set("stroke-width", PropertyValue::Number(width));
    }

    let poly = style.child("PolyStyle");

    if let Some((css, opacity)) = color(poly) {
        set("fill", PropertyValue::Text(css));
        set("fill-opacity", PropertyValue::Number(opacity));
    }
    if poly.and_then(|p| p.child_text("fill")) == Some("0") {
        set("fill-opacity", PropertyValue::Number(0.0));
    }
    if polygon && poly.and_then(|p| p.child_text("outline")) == Some("0") {
        set("stroke-opacity", PropertyValue::Number(0.0));
    }
    if let Some((css, _)) = color(style.child("IconStyle")) {
        set("marker-color", PropertyValue::Text(css));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KML: &[u8] = br#"<kml xmlns:gx="http://www.google.com/kml/ext/2.2"><Document>
      <Style id="red"><LineStyle><color>ff0000ff</color><width>3</width></LineStyle></Style>
      <StyleMap id="map"><Pair><key>normal</key><styleUrl>#red</styleUrl></Pair></StyleMap>
      <Placemark id="a"><name>Walk</name><styleUrl>#map</styleUrl>
        <MultiGeometry><Point><coordinates>1,2</coordinates></Point>
          <LineString><coordinates>0,0,5 1,1,6</coordinates></LineString></MultiGeometry></Placemark>
      <Placemark><Polygon><outerBoundaryIs><LinearRing><coordinates>0,0 1,0 1,1 0,0</coordinates></LinearRing>
        </outerBoundaryIs></Polygon></Placemark>
    </Document></kml>"#;

    #[test]
    fn a_point_with_spaces_after_its_commas_and_a_ring_left_open_are_read() {
        let kml = br"<kml><Placemark><Point><coordinates> 2.5, 48.5, 30 </coordinates></Point></Placemark>
          <Placemark><Polygon><outerBoundaryIs><LinearRing><coordinates>0,0 1,0 1,1</coordinates></LinearRing>
          </outerBoundaryIs></Polygon></Placemark></kml>";
        let points = read(kml, Kind::Points).unwrap().geometry;

        assert_eq!((points.positions, points.heights), (vec![2.5, 48.5], Some(vec![30.0])));
        assert_eq!(
            read(kml, Kind::Polygons).unwrap().geometry.positions,
            [0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 0.0]
        );
    }

    #[test]
    fn a_point_of_two_tuples_is_its_first() {
        let kml = br"<kml><Placemark><Point><coordinates>2.5,48.5 3,49</coordinates></Point></Placemark></kml>";
        let points = read(kml, Kind::Points).unwrap().geometry;

        assert_eq!((points.positions, points.heights), (vec![2.5, 48.5], None));
    }

    #[test]
    fn placemarks_in_each_kind_with_their_shared_style() {
        let lines = read(KML, Kind::Lines).unwrap();

        assert_eq!(lines.geometry.offsets, [vec![0, 1, 2], vec![0, 2, 6]]);
        assert_eq!(
            lines.attributes.value("stroke", 0),
            PropertyValue::Text("#ff0000".into())
        );
        assert_eq!(lines.attributes.value("stroke-width", 0), PropertyValue::Number(3.0));
        assert_eq!(lines.attributes.value("name", 1), PropertyValue::Null);
        assert_eq!(
            lines.ids,
            Some(vec![PropertyValue::Text("a".into()), PropertyValue::Null])
        );

        let points = read(KML, Kind::Points).unwrap();

        assert_eq!(points.geometry.positions, [1.0, 2.0]);
        assert_eq!(read(KML, Kind::Polygons).unwrap().geometry.offsets[2], [0, 4]);
    }

    #[test]
    fn a_style_without_outline_hides_the_polygons_not_the_lines() {
        let kml = br#"<kml><Document>
          <Style id="s"><LineStyle><color>ff0000ff</color></LineStyle><PolyStyle><outline>0</outline></PolyStyle></Style>
          <Placemark><styleUrl>#s</styleUrl><LineString><coordinates>0,0 1,1</coordinates></LineString></Placemark>
          <Placemark><styleUrl>#s</styleUrl><MultiGeometry><Polygon><outerBoundaryIs><LinearRing>
            <coordinates>0,0 1,0 1,1 0,0</coordinates></LinearRing></outerBoundaryIs></Polygon></MultiGeometry></Placemark>
        </Document></kml>"#;
        let lines = read(kml, Kind::Lines).unwrap();
        let opacity = |feature: usize| lines.attributes.value("stroke-opacity", feature);

        assert_eq!(opacity(0), PropertyValue::Number(1.0));
        assert_eq!(opacity(1), PropertyValue::Number(0.0));
    }
}
