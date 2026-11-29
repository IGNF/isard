//! A source tile's polygons cut to the tile drawn, as the browser's basemap workers cut theirs (the SDK's
//! `cartography/clip.ts` and `decoding/basemap/geometry.ts`): in the units of a tile `d` levels deeper than the
//! source's (overzoom, as `MapLibre` does past the source's deepest level), each ring cut to the tile's square
//! (Sutherland–Hodgman), a polygon lying across the tile's edge keeping its part along the edge.

use crate::mesh::shapes;
use glam::DVec2;

/// A part's points in the units of the tile `d` levels deeper at column and row `offset` among the `2^d × 2^d` the
/// source tile holds; None if none of it lies in that tile (its points' bounds outside it or along its edge)
#[must_use]
pub fn overzoomed(part: &[[i32; 2]], extent: f64, d: u32, offset: (u32, u32)) -> Option<Vec<DVec2>> {
    let scale = f64::from(1u32 << d.min(24));
    let origin = DVec2::new(f64::from(offset.0), f64::from(offset.1)) * extent;
    let points: Vec<DVec2> = part
        .iter()
        .map(|&[x, y]| DVec2::new(f64::from(x), f64::from(y)) * scale - origin)
        .collect();
    let (min, max) = points
        .iter()
        .fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(lo, hi), &p| {
            (lo.min(p), hi.max(p))
        });

    (max.x > 0.0 && max.y > 0.0 && min.x < extent && min.y < extent).then_some(points)
}

/// A feature's polygons cut to the tile `d` levels deeper at `offset` (`overzoomed`): each polygon its outline then
/// its holes, in that tile's units, each ring cut to its square [0, `extent`] and unclosed. A ring is an outline when
/// it turns clockwise on screen (`MapLibre`'s), a hole otherwise; the holes of an outline cut away go with it, and so
/// does a ring with no area
#[must_use]
pub fn polygons<'a>(
    parts: impl IntoIterator<Item = &'a [[i32; 2]]>,
    extent: f64,
    d: u32,
    offset: (u32, u32),
) -> Vec<Vec<Vec<DVec2>>> {
    let mut polygons: Vec<Vec<Vec<DVec2>>> = Vec::new();
    let mut outline = false;

    for part in parts {
        let Some(ring) = overzoomed(part, extent, d, offset) else {
            continue;
        };
        let area = shapes::area(&ring);

        if area == 0.0 || (area < 0.0 && !outline) {
            continue;
        }

        let clipped = shapes::clip_to_box(ring.into_iter(), DVec2::ZERO, DVec2::splat(extent));
        let kept = clipped.len() >= 3;

        if area > 0.0 {
            outline = kept;
            if kept {
                polygons.push(Vec::new());
            }
        }
        if let Some(polygon) = polygons.last_mut().filter(|_| kept) {
            polygon.push(clipped);
        }
    }

    polygons
}

/// The zooms a tile of level `z` is styled at (the SDK's `styleZooms`): the range it is drawn over, and deeper for the
/// `deepest` level cut, which the map stretches past it
#[must_use]
pub fn style_zooms(z: f64, deepest: f64) -> [f64; 4] {
    if z >= deepest {
        [z - 0.5, z + 1.0, z + 3.0, z + 6.0]
    } else {
        [z - 0.5, z - 1.0 / 6.0, z + 1.0 / 6.0, z + 0.5]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A square ring of tile units from `lo` to `hi`, clockwise on screen (an outline) or not (a hole)
    fn square(lo: i32, hi: i32, outline: bool) -> Vec<[i32; 2]> {
        let ring = vec![[lo, lo], [hi, lo], [hi, hi], [lo, hi]];

        if outline {
            ring
        } else {
            ring.into_iter().rev().collect()
        }
    }

    fn area_of(polygon: &[Vec<DVec2>]) -> f64 {
        polygon.iter().map(|ring| shapes::area(ring) / 2.0).sum()
    }

    #[test]
    fn a_polygon_across_the_edge_keeps_its_part_inside() {
        // A square from -10 to 10: its quarter inside [0, 100]
        let cut = polygons([square(-10, 10, true).as_slice()], 100.0, 0, (0, 0));

        assert_eq!(cut.len(), 1);
        assert!((area_of(&cut[0]) - 100.0).abs() < 1e-9, "{cut:?}");
        assert!(cut[0][0].iter().all(|p| p.x >= 0.0 && p.y >= 0.0));
    }

    #[test]
    fn a_polygon_outside_is_dropped_and_one_inside_unchanged() {
        assert_eq!(
            polygons([square(200, 300, true).as_slice()], 100.0, 0, (0, 0)),
            Vec::<Vec<Vec<DVec2>>>::new()
        );

        let cut = polygons([square(10, 20, true).as_slice()], 100.0, 0, (0, 0));

        assert_eq!(cut[0][0][0], DVec2::new(10.0, 10.0));
        assert_eq!(cut[0][0].len(), 4);
    }

    #[test]
    fn holes_follow_their_outline_and_go_with_it() {
        // An outline with its hole, a polygon outside the tile with its hole, then another polygon
        let parts = [
            square(10, 60, true),
            square(20, 30, false),
            square(200, 300, true),
            square(210, 220, false),
            square(70, 90, true),
        ];
        let cut = polygons(parts.iter().map(Vec::as_slice), 100.0, 0, (0, 0));

        assert_eq!(cut.iter().map(Vec::len).collect::<Vec<_>>(), [2, 1]);
        assert!((area_of(&cut[0]) - (2500.0 - 100.0)).abs() < 1e-9);
        // A hole without an outline first is dropped
        assert_eq!(
            polygons([square(20, 30, false).as_slice()], 100.0, 0, (0, 0)),
            Vec::<Vec<Vec<DVec2>>>::new()
        );
    }

    #[test]
    fn overzoom_scales_to_the_deeper_tile_and_drops_what_is_outside() {
        // One level deeper, the south-east quarter: (3000, 3000) of 4096 lands at (1904, 1904)
        let part = [[3000, 3000], [3100, 3000], [3100, 3100]];
        let points = overzoomed(&part, 4096.0, 1, (1, 1)).expect("in the south-east quarter");

        assert_eq!(points[0], DVec2::new(1904.0, 1904.0));
        assert!(overzoomed(&part, 4096.0, 1, (0, 0)).is_none());
    }

    #[test]
    fn tiles_are_styled_over_their_zooms_and_the_deepest_past_it() {
        assert_eq!(
            style_zooms(15.0, 18.0),
            [14.5, 15.0 - 1.0 / 6.0, 15.0 + 1.0 / 6.0, 15.5]
        );
        assert_eq!(style_zooms(18.0, 18.0), [17.5, 19.0, 21.0, 24.0]);
    }
}
