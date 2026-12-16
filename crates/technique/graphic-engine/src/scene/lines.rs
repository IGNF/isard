//! Places along a tile's lines (tile units): points every so far along a line, the part of a line between two
//! distances along it, and lines of the same text joined end to start, as `MapLibre` places the labels along lines
//! (`getAnchors`, `mergeLines`). Pure geometry: the labels place their texts by it.

use glam::DVec2;
use std::collections::HashMap;

/// A point along a line: where it is, the segment it lies on, how far along the line
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Along {
    /// The point
    pub at: DVec2,
    /// The start and end of its segment
    pub segment: [DVec2; 2],
    /// Its distance from the line's start, along the line
    pub distance: f64,
}

/// A line's length
#[must_use]
pub fn length(line: &[DVec2]) -> f64 {
    line.windows(2).map(|s| s[0].distance(s[1])).sum()
}

/// Points every `spacing` along a line, the first `first` in (by default half a spacing, or the middle of a line
/// shorter than a spacing). None on a line without length or with no spacing
#[must_use]
pub fn every(line: &[DVec2], spacing: f64, first: Option<f64>) -> Vec<Along> {
    let total = length(line);
    let mut out = Vec::new();

    if !(total > 0.0 && spacing > 0.0) {
        return out;
    }

    let mut next = first.unwrap_or_else(|| (spacing / 2.0).min(total / 2.0));
    let mut walked = 0.0;

    for segment in line.windows(2) {
        let (a, b) = (segment[0], segment[1]);
        let d = a.distance(b);

        while d > 0.0 && next <= walked + d {
            out.push(Along {
                at: a + (b - a) * ((next - walked) / d),
                segment: [a, b],
                distance: next,
            });
            next += spacing;
        }
        walked += d;
    }

    out
}

/// The part of a line from `from` to `to` along it (distances from its start)
#[must_use]
pub fn between(line: &[DVec2], from: f64, to: f64) -> Vec<DVec2> {
    let mut out = Vec::new();
    let mut walked = 0.0;

    for segment in line.windows(2) {
        let (a, b) = (segment[0], segment[1]);
        let d = a.distance(b);
        let (start, end) = (walked, walked + d);

        walked = end;
        if d <= 0.0 || end < from || start > to {
            continue;
        }

        let at = |s: f64| a + (b - a) * ((s - start) / d);

        if out.is_empty() {
            out.push(at(from.max(start)));
        }
        out.push(at(to.min(end)));
    }

    out
}

/// A line to join with the others of the same text, and what the caller labels it with
#[derive(Clone, Debug, PartialEq)]
pub struct Piece<Label> {
    /// Its text: only pieces of the same text join
    pub text: String,
    /// Its points
    pub line: Vec<DVec2>,
    /// What the caller keeps with it
    pub label: Label,
}

/// Where a line starts or ends, with its text: exact tile coordinates, as the pieces of a street cut at its crossings
/// share them
type End = (String, [u64; 2]);

fn end_of(text: &str, point: Option<&DVec2>) -> End {
    let point = point.copied().unwrap_or_default();

    (text.to_owned(), [point.x.to_bits(), point.y.to_bits()])
}

/// A tile's lines of the same text joined where one ends and the next starts, as `MapLibre` does before placing texts
/// along them: a street cut at every crossing becomes one line, labelled every `symbol-spacing` along it instead of
/// once per piece. Lines join in their own direction only; a joined line keeps the label of its first piece, all of the
/// same text
#[must_use]
pub fn merge<Label>(pieces: Vec<Piece<Label>>) -> Vec<Piece<Label>> {
    let mut merged: Vec<Option<Piece<Label>>> = Vec::new();
    // Which joined line starts, or ends, at a point with a given text
    let mut starting_at: HashMap<End, usize> = HashMap::new();
    let mut ending_at: HashMap<End, usize> = HashMap::new();

    for piece in pieces {
        let start = end_of(&piece.text, piece.line.first());
        let end = end_of(&piece.text, piece.line.last());
        let before = ending_at.get(&start).copied().filter(|&i| merged[i].is_some());
        let after = starting_at.get(&end).copied().filter(|&i| merged[i].is_some());

        match (before, after) {
            (Some(before), Some(after)) if before != after => {
                // Between two lines: the three become the first one
                let next = merged[after].take().map(|p| p.line).unwrap_or_default();
                let last = end_of(&piece.text, next.last());

                if let Some(previous) = merged[before].as_mut() {
                    previous.line.extend_from_slice(piece.line.get(1..).unwrap_or_default());
                    previous.line.extend_from_slice(next.get(1..).unwrap_or_default());
                }
                ending_at.remove(&start);
                starting_at.remove(&end);
                ending_at.insert(last, before);
            }
            (Some(before), _) => {
                if let Some(previous) = merged[before].as_mut() {
                    previous.line.extend_from_slice(piece.line.get(1..).unwrap_or_default());
                }
                ending_at.remove(&start);
                ending_at.insert(end, before);
            }
            (None, Some(after)) => {
                if let Some(next) = merged[after].as_mut() {
                    let mut joined = piece.line;

                    joined.extend_from_slice(next.line.get(1..).unwrap_or_default());
                    next.line = joined;
                }
                starting_at.remove(&end);
                starting_at.insert(start, after);
            }
            (None, None) => {
                starting_at.insert(start, merged.len());
                ending_at.insert(end, merged.len());
                merged.push(Some(piece));
            }
        }
    }

    merged.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(points: &[[f64; 2]]) -> Vec<DVec2> {
        points.iter().map(|&p| DVec2::from(p)).collect()
    }

    #[test]
    fn points_every_spacing_from_half_a_spacing_on() {
        let anchors = every(&line(&[[0.0, 0.0], [100.0, 0.0]]), 30.0, None);
        let xs: Vec<f64> = anchors.iter().map(|a| a.at.x).collect();

        assert_eq!(xs, [15.0, 45.0, 75.0]);
        assert_eq!(anchors[1].distance, 45.0);
        // A line shorter than a spacing: its middle; a first place given
        assert_eq!(every(&line(&[[0.0, 0.0], [10.0, 0.0]]), 30.0, None)[0].at.x, 5.0);
        assert_eq!(every(&line(&[[0.0, 0.0], [100.0, 0.0]]), 60.0, Some(0.0)).len(), 2);
        // Across a bend, on the segment it lies on
        let bent = every(&line(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]), 100.0, Some(15.0));

        assert_eq!(bent[0].at, DVec2::new(10.0, 5.0));
        assert_eq!(bent[0].segment, [DVec2::new(10.0, 0.0), DVec2::new(10.0, 10.0)]);
        assert_eq!(every(&line(&[[1.0, 1.0], [1.0, 1.0]]), 10.0, None), []);
    }

    #[test]
    fn the_part_between_two_distances_follows_the_line() {
        let part = between(&line(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]), 5.0, 15.0);

        assert_eq!(part, line(&[[5.0, 0.0], [10.0, 0.0], [10.0, 5.0]]));
    }

    #[test]
    fn pieces_of_a_text_join_end_to_start() {
        let piece = |text: &str, points: &[[f64; 2]], label: u8| Piece {
            text: text.to_owned(),
            line: line(points),
            label,
        };
        let merged = merge(vec![
            piece("Rivoli", &[[0.0, 0.0], [10.0, 0.0]], 1),
            piece("Rivoli", &[[20.0, 0.0], [30.0, 0.0]], 2),
            // Between the two: the three joined
            piece("Rivoli", &[[10.0, 0.0], [20.0, 0.0]], 3),
            // Another text at the same point stays apart
            piece("Louvre", &[[30.0, 0.0], [40.0, 0.0]], 4),
            // Before a line: joined in front of it
            piece("Louvre", &[[25.0, 5.0], [30.0, 0.0]], 5),
        ]);

        assert_eq!(merged.len(), 2);
        assert_eq!(
            merged[0].line,
            line(&[[0.0, 0.0], [10.0, 0.0], [20.0, 0.0], [30.0, 0.0]])
        );
        assert_eq!(merged[0].label, 1);
        assert_eq!(merged[1].line, line(&[[25.0, 5.0], [30.0, 0.0], [40.0, 0.0]]));
        assert_eq!(merged[1].label, 4);
    }
}
