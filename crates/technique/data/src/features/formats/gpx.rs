//! GPX's waypoints, routes and tracks read into columns, in that order: a waypoint as a point (its `time` a
//! property), a route as a line, a track as its segments' lines (those of two points or more; a track without one is
//! left out); the altitude (`ele`) as the height; `name`, `cmt`, `desc`, `src`, `sym`, `type`, `number` and the
//! `link`'s address as properties, and the points' times as `times` (one list, or one per segment, as JSON text) when
//! every point has one. Positions in longitudes and latitudes, as GPX's always are.

use super::xml::{self, Element};
use crate::features::geometry::Position;
use crate::features::{Features, FeaturesWriter, Kind, PropertyValue};

/// The fields of a waypoint, route or track kept as properties when present
const FIELDS: [&str; 7] = ["name", "cmt", "desc", "src", "sym", "type", "number"];

/// GPX's bytes in columns, its geometry read in one kind
///
/// # Errors
/// When the bytes are not well-formed XML
pub fn read(bytes: &[u8], kind: Kind) -> Result<Features, String> {
    let document = xml::parse(bytes)?;
    let root = document.child("gpx").unwrap_or(&document);
    let mut writer = FeaturesWriter::new(kind);

    for wpt in root.children("wpt") {
        let Some((position, time)) = point(wpt) else {
            continue;
        };

        writer.feature();
        properties(&mut writer, wpt);
        if let Some(time) = time {
            writer.set("time".to_owned(), PropertyValue::Text(time.to_owned()));
        }
        writer.geometry.write_point(position);
    }
    for rte in root.children("rte") {
        let (line, times) = line(rte.children("rtept"));

        if line.len() >= 2 {
            writer.feature();
            properties(&mut writer, rte);
            if let Some(times) = times {
                writer.set("times".to_owned(), PropertyValue::Text(json(&times)));
            }
            writer.geometry.write_line(&line);
        }
    }
    for trk in root.children("trk") {
        let segments: Vec<_> = trk
            .children("trkseg")
            .map(|s| line(s.children("trkpt")))
            .filter(|(line, _)| line.len() >= 2)
            .collect();

        if segments.is_empty() {
            continue;
        }
        writer.feature();
        properties(&mut writer, trk);
        // One list of times for one segment, a list per segment for several, when every segment has them
        let times: Option<Vec<_>> = segments.iter().map(|(_, times)| times.as_ref()).collect();

        if let Some(times) = times {
            let text = match times.as_slice() {
                [one] => json(one),
                all => format!("[{}]", all.iter().map(|t| json(t)).collect::<Vec<_>>().join(",")),
            };

            writer.set("times".to_owned(), PropertyValue::Text(text));
        }
        for (line, _) in &segments {
            writer.geometry.write_line(line);
        }
    }

    Ok(writer.finish())
}

/// Texts as a JSON list
fn json(texts: &[&str]) -> String {
    serde_json::to_string(texts).unwrap_or_default()
}

/// The fields of a waypoint, route or track
fn properties(writer: &mut FeaturesWriter, element: &Element) {
    for key in FIELDS {
        if let Some(value) = element.child_text(key) {
            let value = if key == "number" {
                value.parse().map_or(PropertyValue::Null, PropertyValue::Number)
            } else {
                PropertyValue::Text(value.to_owned())
            };

            writer.set(key.to_owned(), value);
        }
    }
    if let Some(link) = element.child("link").and_then(|l| l.attribute("href")) {
        writer.set("link".to_owned(), PropertyValue::Text(link.to_owned()));
    }
}

/// A point of a GPX file (wpt, rtept, trkpt): its position, its altitude as its height, and its time
fn point(element: &Element) -> Option<(Position, Option<&str>)> {
    let lon: f64 = element.attribute("lon")?.trim().parse().ok()?;
    let lat: f64 = element.attribute("lat")?.trim().parse().ok()?;

    if !lon.is_finite() || !lat.is_finite() {
        return None;
    }

    let ele = element
        .child_text("ele")
        .and_then(|e| e.parse::<f64>().ok())
        .filter(|e| e.is_finite());

    Some(((lon, lat, ele), element.child_text("time")))
}

/// The positions of a line of points, and their times when every point has one
fn line<'a>(points: impl Iterator<Item = &'a Element>) -> (Vec<Position>, Option<Vec<&'a str>>) {
    let read: Vec<_> = points.filter_map(point).collect();
    let times: Option<Vec<&str>> = read.iter().map(|(_, time)| *time).collect();

    (
        read.iter().map(|(position, _)| *position).collect(),
        times.filter(|t| !t.is_empty()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waypoints_routes_and_tracks_with_their_times() {
        let gpx = br#"<gpx><wpt lat="45" lon="5"><ele>210</ele><name>Start</name><time>t0</time></wpt>
          <trk><name>Walk</name><trkseg><trkpt lat="45" lon="5"><time>t1</time></trkpt>
            <trkpt lat="45.1" lon="5.1"><time>t2</time></trkpt></trkseg>
          <trkseg><trkpt lat="1" lon="1"/></trkseg></trk></gpx>"#;
        let lines = read(gpx, Kind::Lines).unwrap();

        assert_eq!(lines.geometry.offsets, [vec![0, 0, 1], vec![0, 2]]);
        assert_eq!(
            lines.attributes.value("times", 1),
            PropertyValue::Text(r#"["t1","t2"]"#.into())
        );
        assert_eq!(lines.attributes.value("time", 0), PropertyValue::Text("t0".into()));

        let points = read(gpx, Kind::Points).unwrap();

        assert_eq!(points.geometry.heights, Some(vec![210.0]));
    }
}
