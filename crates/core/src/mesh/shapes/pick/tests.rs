use super::*;

#[test]
fn prisms_reach_through_the_relief_of_the_body() {
    // The Earth's from under the Dead Sea to above Everest; Mars's from under Hellas to above Olympus Mons
    assert_eq!(prism_range(&Body::EARTH), (-3250.0, 9400.0));

    let (bottom, top) = prism_range(&Body::MARS);

    assert!(bottom < -8201.0 - 2000.0 && top > 21_241.0, "{bottom} {top}");
}

#[test]
fn polygons_hold_their_inside_holes_cut_out() {
    let square = |o: f64, s: f64| {
        vec![
            DVec2::new(o, o),
            DVec2::new(o + s, o),
            DVec2::new(o + s, o + s),
            DVec2::new(o, o + s),
        ]
    };
    let rings = [square(0.0, 1.0), square(0.25, 0.5)];
    let inside = |p: DVec2| contains(rings.iter().map(Vec::as_slice), p);

    assert!(inside(DVec2::new(0.1, 0.1)));
    assert!(!inside(DVec2::new(0.5, 0.5)));
    assert!(!inside(DVec2::new(1.5, 0.5)));
}

#[test]
fn malformed_polygons_keep_only_the_rings_there_are() {
    let points = [DVec2::ZERO, DVec2::X, DVec2::ONE, DVec2::Y];
    // Polygon 0 claims every ring there could be, polygon 1 starts past the rings, polygons 2 and 3 run backwards
    // or start inside polygon 0: no ring is shared
    let polygons = Polygons {
        points: &points,
        ring_start: &[0, 4, u32::MAX],
        polygon_start: &[0, u32::MAX, 1, 0, u32::MAX],
    };
    let picks = picks_of(&polygons, &[3]);

    assert_eq!(picks.len(), 4);
    assert_eq!(picks[0].rings, 0..2);

    let rings: Vec<&[DVec2]> = polygons.rings(0..2).collect();

    assert!(rings[1].is_empty(), "the ring past the points is empty");
    assert!(contains(rings.into_iter(), DVec2::splat(0.5)));
    assert_eq!((picks[0].feature, picks[1].feature), (3, u32::MAX));
    for pick in &picks[1..] {
        assert!(pick.rings.is_empty() && !pick.min.is_finite());
    }

    let empty = Polygons {
        points: &[],
        ring_start: &[],
        polygon_start: &[],
    };

    assert!(picks_of(&empty, &[]).is_empty());
}
