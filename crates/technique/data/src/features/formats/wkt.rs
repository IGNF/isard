//! A Well-Known Text geometry (OGC 06-103r4; a CSV's `WKT` column) written into the current feature: `POINT`, `MULTIPOINT` (its
//! points with or without their own parentheses), `LINESTRING`, `MULTILINESTRING`, `POLYGON`, `MULTIPOLYGON` and
//! `GEOMETRYCOLLECTION` (its members one by one), in 2D, `Z`, `M` or `ZM`, apart or not (`POINT Z`, `POINTZ`; Z kept as
//! the height, M left out), an `SRID=…;` prefix (`PostGIS`'s EWKT) read past, `EMPTY` read as
//! no geometry. A kind takes what GeoJSON's reader takes (`geojson`).

use super::MAX_DEPTH;
use crate::features::geometry::{GeometryWriter, Position};

/// A list of the text, as nested as its parentheses: numbers at the leaves
enum Node {
    Numbers(Vec<f64>),
    List(Vec<Node>),
}

impl Node {
    /// A position of a leaf's numbers (or of a list holding one leaf: `MULTIPOINT ((1 2))`)
    fn position(&self, m: bool) -> Option<Position> {
        match self {
            Self::Numbers(n) if n.len() >= 2 => {
                let z = if m && n.len() < 4 { None } else { n.get(2).copied() };

                Some((n[0], n[1], z))
            }
            Self::List(l) if l.len() == 1 => l[0].position(m),
            _ => None,
        }
    }

    fn list(&self) -> &[Node] {
        match self {
            Self::List(l) => l,
            Self::Numbers(_) => &[],
        }
    }

    /// The positions of a list of leaves
    fn positions(&self, m: bool) -> Vec<Position> {
        self.list().iter().filter_map(|p| p.position(m)).collect()
    }

    /// The lists of positions of a list of lists
    fn lines(&self, m: bool) -> Vec<Vec<Position>> {
        self.list().iter().map(|l| l.positions(m)).collect()
    }
}

/// The nested lists of a WKT body, `((1 2, 3 4))`: a list per parenthesis, a leaf per comma-separated tuple
fn parse(body: &str) -> Option<Node> {
    let mut stack: Vec<Vec<Node>> = vec![Vec::new()];
    let mut tuple = String::new();
    let leaf = |tuple: &mut String, into: &mut Vec<Node>| -> Option<()> {
        // An empty member (`MULTIPOINT (EMPTY, 1 2)`) is left out
        if !tuple.trim().is_empty() && !tuple.trim().eq_ignore_ascii_case("EMPTY") {
            let numbers = tuple
                .split_whitespace()
                .map(str::parse)
                .collect::<Result<Vec<f64>, _>>()
                .ok()?;

            into.push(Node::Numbers(numbers));
        }
        tuple.clear();
        Some(())
    };

    for c in body.chars() {
        match c {
            '(' if stack.len() > MAX_DEPTH => return None,
            '(' => stack.push(Vec::new()),
            ')' | ',' => {
                leaf(&mut tuple, stack.last_mut()?)?;
                if c == ')' {
                    let list = stack.pop()?;

                    stack.last_mut()?.push(Node::List(list));
                }
            }
            _ => tuple.push(c),
        }
    }
    if stack.len() != 1 || !tuple.trim().is_empty() {
        return None;
    }

    stack.pop()?.pop()
}

/// The members of a collection's body, `(POINT (1 2), LINESTRING (0 0, 1 1))`: cut at the commas outside any other
/// parenthesis
fn members(body: &str) -> Vec<&str> {
    let Some(body) = body.trim().strip_prefix('(').and_then(|b| b.strip_suffix(')')) else {
        return Vec::new();
    };
    let mut depth = 0;

    body.split(|c| {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        c == ',' && depth == 0
    })
    .collect()
}

/// A WKT geometry written into the writer's current feature; false for one it does not read (or `EMPTY`), nothing
/// written then. Of a collection, the members it reads, false without any
pub fn write(text: &str, writer: &mut GeometryWriter) -> bool {
    write_nested(text, writer, 0)
}

/// `write`, inside `depth` collections
fn write_nested(text: &str, writer: &mut GeometryWriter, depth: usize) -> bool {
    let text = text.trim_start();
    // EWKT's SRID, read past
    let text = match text.split_once(';') {
        Some((srid, rest)) if srid.to_ascii_uppercase().starts_with("SRID=") => rest.trim_start(),
        _ => text,
    };
    let end = text.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(text.len());
    let (name, rest) = text.split_at(end);
    let rest = rest.trim_start();
    let tag_end = rest.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(rest.len());
    let (tag, body) = rest.split_at(tag_end);
    let (mut name, mut tag) = (name.to_ascii_uppercase(), tag.to_ascii_uppercase());

    // The dimensions stuck to the name, as some writers have it (`POINTZ`): no type's own name ends so
    if tag.is_empty()
        && let Some(stuck) = ["ZM", "Z", "M"].into_iter().find(|&t| name.ends_with(t))
    {
        name.truncate(name.len() - stuck.len());
        stuck.clone_into(&mut tag);
    }

    let m = tag == "M";

    if !matches!(tag.as_str(), "" | "Z" | "M" | "ZM") {
        return false;
    }

    if name == "GEOMETRYCOLLECTION" {
        return depth < MAX_DEPTH
            && members(body)
                .into_iter()
                .filter(|member| write_nested(member, writer, depth + 1))
                .count()
                > 0;
    }

    let Some(node) = parse(body.trim()) else {
        return false;
    };

    match name.as_str() {
        "POINT" => match node.position(m) {
            Some(p) => writer.write_point(p),
            None => return false,
        },
        "MULTIPOINT" => {
            for p in node.positions(m) {
                writer.write_point(p);
            }
        }
        "LINESTRING" => writer.write_line(&node.positions(m)),
        "MULTILINESTRING" => {
            for line in node.lines(m) {
                writer.write_line(&line);
            }
        }
        "POLYGON" => writer.write_polygon(&node.lines(m)),
        "MULTIPOLYGON" => {
            for polygon in node.list() {
                writer.write_polygon(&polygon.lines(m));
            }
        }
        _ => return false,
    }

    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::Kind;

    fn read(text: &str, kind: Kind) -> Option<crate::features::Geometry> {
        let mut writer = GeometryWriter::new(kind);

        writer.feature();
        write(text, &mut writer).then(|| writer.finish())
    }

    #[test]
    fn points_lines_and_polygons_with_their_heights() {
        let point = read("SRID=2154;POINT Z (700000 6600000 35)", Kind::Points).unwrap();

        assert_eq!(point.positions, [700_000.0, 6_600_000.0]);
        assert_eq!(point.heights, Some(vec![35.0]));
        assert_eq!(
            read("MULTIPOINT ((1 2), (3 4))", Kind::Points).unwrap().positions,
            [1.0, 2.0, 3.0, 4.0]
        );
        assert_eq!(
            read("MULTIPOINT (1 2, 3 4)", Kind::Points).unwrap().positions,
            [1.0, 2.0, 3.0, 4.0]
        );
        assert_eq!(read("POINT M (1 2 9)", Kind::Points).unwrap().heights, None);

        let polygons = read(
            "MULTIPOLYGON (((0 0, 1 0, 1 1, 0 0)), ((5 5, 6 5, 6 6, 5 5), (5.2 5.2, 5.4 5.2, 5.4 5.4, 5.2 5.2)))",
            Kind::Polygons,
        )
        .unwrap();

        assert_eq!(polygons.offsets, [vec![0, 2], vec![0, 1, 3], vec![0, 4, 8, 12]]);
        assert!(read("POINT EMPTY", Kind::Points).is_none());
        assert!(read("CIRCLE (1 2)", Kind::Points).is_none());
        assert!(read("LINESTRING (1 2, 3 x)", Kind::Lines).is_none());
    }

    #[test]
    fn dimensions_stuck_to_the_name_and_collections() {
        let point = read("POINTZ(1 2 35)", Kind::Points).unwrap();

        assert_eq!((point.positions, point.heights), (vec![1.0, 2.0], Some(vec![35.0])));
        assert_eq!(read("PointM (1 2 9)", Kind::Points).unwrap().heights, None);

        let text =
            "GEOMETRYCOLLECTION (POINT (1 2), GEOMETRYCOLLECTION (LINESTRING (0 0, 1 1), POINT (3 4)), POINT EMPTY)";

        assert_eq!(read(text, Kind::Points).unwrap().positions, [1.0, 2.0, 3.0, 4.0]);
        assert_eq!(read(text, Kind::Lines).unwrap().offsets, [vec![0, 1], vec![0, 2]]);
        assert!(read("GEOMETRYCOLLECTION EMPTY", Kind::Points).is_none());
    }

    #[test]
    fn nesting_past_the_limit_is_not_read() {
        assert!(read(&format!("POINT {}", "(".repeat(1_000_000)), Kind::Points).is_none());
        assert!(read(&"GEOMETRYCOLLECTION (".repeat(1_000), Kind::Points).is_none());
    }
}
