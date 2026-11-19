//! Tests of the extruded blocks: their roofs and walls, their chunks by square, cut by a tile.

use super::*;

fn square_with_hole(size: f64) -> (Vec<DVec2>, Vec<u32>, Vec<u32>) {
    let o = DVec2::new(0.5, 0.33);
    let s = size;
    let points = vec![
        o,
        o + DVec2::new(s, 0.0),
        o + DVec2::new(s, s),
        o + DVec2::new(0.0, s),
        o,
        // The hole, the same way round (any way works)
        o + DVec2::new(s * 0.25, s * 0.25),
        o + DVec2::new(s * 0.75, s * 0.25),
        o + DVec2::new(s * 0.75, s * 0.75),
        o + DVec2::new(s * 0.25, s * 0.75),
    ];

    (points, vec![0, 5, 9], vec![0, 2])
}

#[test]
fn extruded_blocks_have_a_roof_and_walls() {
    let (points, ring_start, polygon_start) = square_with_hole(1e-4);
    let polygons = Polygons {
        points: &points,
        ring_start: &ring_start,
        polygon_start: &polygon_start,
    };
    let b = extrude(&polygons, DVec2::new(0.5, 0.33));

    // 8 roof triangles (a square ring around a hole), 8 walls of 2 triangles
    assert_eq!(b.indices.len(), 8 * 3 + 8 * 6);

    let walls: Vec<_> = b.vertices.iter().filter(|v| v.level == 0.0).collect();

    assert_eq!(walls.len(), 16);

    // The walls facing north and west are lit, the others not (outside and in the hole: 4 walls, 2 feet each)
    let lit = b.vertices.iter().filter(|v| v.level == 0.0 && v.shade > 0.75).count();

    assert_eq!(lit, 8);
}

#[test]
fn blocks_are_sorted_by_square_polygon_by_polygon() {
    // A row of 40 small squares 50 m apart, from east to west
    let step = 50.0 / 40_075_016.686;
    let (mut points, mut ring_start, mut polygon_start) = (Vec::new(), vec![0u32], vec![0u32]);

    for k in (0..40).rev() {
        let p = DVec2::new(0.5 + f64::from(k) * step, 0.33);
        let s = step * 0.4;

        points.extend([p, p + DVec2::new(s, 0.0), p + DVec2::new(s, s), p + DVec2::new(0.0, s)]);
        ring_start.push(points.len() as u32);
        polygon_start.push(ring_start.len() as u32 - 1);
    }

    let polygons = Polygons {
        points: &points,
        ring_start: &ring_start,
        polygon_start: &polygon_start,
    };
    let mut blocks = extrude(&polygons, DVec2::new(0.5, 0.33));
    let before = blocks.indices.clone();
    let chunks = chunk_blocks(&mut blocks);

    assert_eq!(chunks.start.len(), chunks.grid.len() + 1);
    assert_eq!(*chunks.start.last().unwrap() as usize, before.len());
    assert!(chunks.reach > 0.0 && chunks.reach < step);

    let mut a = before.as_chunks::<3>().0.to_vec();
    let mut b = blocks.indices.as_chunks::<3>().0.to_vec();

    a.sort_unstable();
    b.sort_unstable();
    assert_eq!(a, b);

    // West first now (the last polygons), each polygon in its square, its triangles together, in their order
    let feature_of = |i: u32| blocks.vertices[i as usize].feature;

    assert!(feature_of(blocks.indices[0]) >= 38);

    let mut seen = Vec::new();

    for s in 0..chunks.grid.len() {
        let range = chunks.start[s] as usize..chunks.start[s + 1] as usize;
        let mut features: Vec<u32> = blocks.indices[range].iter().map(|&i| feature_of(i)).collect();

        features.dedup();
        assert!(features.is_sorted(), "{features:?}");
        seen.extend(features);
    }
    seen.sort_unstable();
    assert_eq!(seen, (0..40).collect::<Vec<_>>());
}

#[test]
fn walls_count_their_distances_along_their_line_wherever_they_are_cut() {
    // The same building, whole and cut at x = 0.50003 (as a tile's edge cuts it): its south wall (y = 0.33002)
    let blocks = |points: Vec<DVec2>| {
        let ring_start = [0, points.len() as u32];
        let polygon_start = [0, 1];

        extrude(
            &Polygons {
                points: &points,
                ring_start: &ring_start,
                polygon_start: &polygon_start,
            },
            DVec2::new(0.5, 0.33),
        )
    };
    let (x0, x1, cut, y0, y1) = (0.50001, 0.50005, 0.50003, 0.33, 0.33002);
    let whole = blocks(vec![
        DVec2::new(x0, y1),
        DVec2::new(x1, y1),
        DVec2::new(x1, y0),
        DVec2::new(x0, y0),
    ]);
    let part = blocks(vec![
        DVec2::new(cut, y1),
        DVec2::new(x1, y1),
        DVec2::new(x1, y0),
        DVec2::new(cut, y0),
    ]);
    // The along distance of the foot of the south wall at x, its first vertex in each
    let foot = |b: &Blocks, x: f64| {
        b.vertices
            .iter()
            .find(|v| v.level < 0.5 && (f64::from(v.offset[0]) + 0.5 - x).abs() < 1e-9 && v.offset[1] > 0.0)
            .map(|v| f64::from(v.along))
    };
    let (Some(a), Some(c)) = (foot(&whole, x0), foot(&part, cut)) else {
        panic!("no south wall");
    };

    // The roofs at 0; small numbers, the cut wall's start the same distance along its line as on the whole wall
    assert!(
        whole
            .vertices
            .iter()
            .filter(|v| v.shade > 0.95)
            .all(|v| v.along.abs() < f32::EPSILON)
    );
    assert!((0.0..ALONG_STEP).contains(&a));
    assert!(((c - a) - (cut - x0)).abs() < 1e-9, "{a} {c}");
}

#[test]
fn no_wall_rises_along_the_edges_of_the_tile_a_building_is_cut_to() {
    // A building cut at the west edge of its tile (x = 0.5): three walls, not four
    let points = [
        DVec2::new(0.5, 0.33002),
        DVec2::new(0.50004, 0.33002),
        DVec2::new(0.50004, 0.33),
        DVec2::new(0.5, 0.33),
    ];
    let polygons = Polygons {
        points: &points,
        ring_start: &[0, 4],
        polygon_start: &[0, 1],
    };
    let walls = |b: &Blocks| b.vertices.iter().filter(|v| v.shade < 0.95).count() / 4;
    let tile = [DVec2::new(0.5, 0.32), DVec2::new(0.51, 0.34)];

    assert_eq!(walls(&extrude(&polygons, DVec2::ZERO)), 4);
    assert_eq!(
        walls(&extrude_in(&polygons, DVec2::ZERO, Some(tile), Roofs::default())),
        3
    );
}

#[test]
fn blocks_take_their_roofs_flat_where_a_tile_cuts_them() {
    // A square of some 10 m at 48° north, its roof hipped; the same cut by a tile's edge along its west side
    let side = 10.0 / 26_800_000.0;
    let square = |x: f64| {
        vec![
            DVec2::new(x, 0.35),
            DVec2::new(x + side, 0.35),
            DVec2::new(x + side, 0.35 + side),
            DVec2::new(x, 0.35 + side),
        ]
    };
    let blocks = |points: Vec<DVec2>, tile: Option<[DVec2; 2]>, whole: &[DVec2]| {
        let (ring_start, polygon_start) = ([0, points.len() as u32], [0, 1]);
        let polygons = Polygons {
            points: &points,
            ring_start: &ring_start,
            polygon_start: &polygon_start,
        };
        let roofs = Roofs {
            shapes: &[RoofShape::Hipped.number()],
            heights: &[f32::NAN],
            outlines: whole,
            outline_start: &[0, whole.len() as u32],
            metres: 26_800_000.0,
        };

        extrude_in(&polygons, DVec2::new(0.5, 0.35), tile, roofs)
    };
    let is_level = |v: &Block, level: f32| (v.level - level).abs() < 0.5;
    let whole = blocks(square(0.5), None, &[]);
    let roof: Vec<&Block> = whole.vertices.iter().filter(|v| is_level(v, 2.0)).collect();

    // Four slopes of three points, their top at the roof's height (depth 0), their foot on the walls' top
    assert_eq!(roof.len(), 12);
    assert!(roof.iter().any(|v| v.roof[0].abs() < 1e-6) && roof.iter().all(|v| v.roof[1] > 2.0));
    assert!(
        whole
            .vertices
            .iter()
            .filter(|v| is_level(v, 1.0))
            .all(|v| (v.roof[0] - v.roof[1]).abs() < 1e-6)
    );
    // Cut at its west side by a tile: flat, at the building's height
    let tile = [DVec2::new(0.5, 0.0), DVec2::new(1.0, 1.0)];
    let cut = blocks(square(0.5), Some(tile), &[]);

    assert!(cut.vertices.iter().all(|v| v.roof[0].abs() + v.roof[1].abs() < 1e-6));
    assert_eq!(cut.vertices.iter().filter(|v| is_level(v, 2.0)).count(), 4);
    // Its east half in a tile, its whole outline given: the hipped roof over the whole building, cut down the middle
    // (its top on the tile's edge), as high as the whole one
    let middle = 0.5 + side / 2.0;
    let half = vec![
        DVec2::new(middle, 0.35),
        DVec2::new(0.5 + side, 0.35),
        DVec2::new(0.5 + side, 0.35 + side),
        DVec2::new(middle, 0.35 + side),
    ];
    let east = blocks(
        half,
        Some([DVec2::new(middle, 0.0), DVec2::new(1.0, 1.0)]),
        &square(0.5),
    );
    let peak = |b: &Blocks| b.vertices.iter().map(|v| v.roof[1]).fold(0.0, f32::max);

    assert!((peak(&east) - peak(&whole)).abs() < 1e-3);
    assert!(
        east.vertices
            .iter()
            .filter(|v| is_level(v, 2.0))
            .all(|v| f64::from(v.offset[0]) >= side / 2.0 - 1e-9)
    );
    assert!(east.vertices.iter().any(|v| is_level(v, 2.0) && v.roof[0].abs() < 1e-3));
}

#[test]
fn overlapping_polygons_make_one_part() {
    // 10,000 polygons each claiming all 10,000 rings: each ring goes to one polygon only
    let points = [DVec2::ZERO, DVec2::X * 1e-6, DVec2::ONE * 1e-6];
    let ring_start: Vec<u32> = (0..=10_000).map(|_| 0).chain([3]).collect();
    let polygon_start: Vec<u32> = (0..=10_000).map(|p| if p % 2 == 0 { 0 } else { u32::MAX }).collect();
    let polygons = Polygons {
        points: &points,
        ring_start: &ring_start,
        polygon_start: &polygon_start,
    };

    assert_eq!(extrude(&polygons, DVec2::ZERO).parts.len(), 1);
}

#[test]
fn malformed_polygons_do_not_panic_or_hang() {
    let huge = DVec2::new(1e300, 1e300);
    let points = [
        DVec2::ZERO,
        huge,
        DVec2::new(0.0, 1e300),
        DVec2::new(f64::NAN, 0.0),
        DVec2::new(f64::INFINITY, 1.0),
        DVec2::new(0.1, 0.1),
    ];

    // A huge triangle, a ring with NaN and infinity, rings whose starts point past the points
    for (ring_start, polygon_start) in [
        (vec![0, 3], vec![0, 1]),
        (vec![2, 6], vec![0, 1]),
        (vec![10, 4], vec![0, 1]),
        (vec![9, 20], vec![0, 1]),
        (vec![0, 3], vec![0, 5]),
        // Polygons claiming every ring there could be, or running backwards
        (vec![0, 3, u32::MAX], vec![0, u32::MAX, 0]),
        (vec![0, 3, 6], vec![0, 2, 0, 2, 1]),
        (vec![0, 3], vec![u32::MAX, 0, u32::MAX]),
    ] {
        let polygons = Polygons {
            points: &points,
            ring_start: &ring_start,
            polygon_start: &polygon_start,
        };
        let _ = extrude(&polygons, DVec2::ZERO);
    }
}

#[test]
fn offsets_running_backwards_read_each_point_once() {
    // One square, its ring claimed again and again as holes (as the fuzzer's slow input): the square alone
    let points = [
        DVec2::new(0.5, 0.33),
        DVec2::new(0.5001, 0.33),
        DVec2::new(0.5001, 0.3301),
        DVec2::new(0.5, 0.3301),
    ];
    let polygons = Polygons {
        points: &points,
        ring_start: &[0, 4, 0, 4, 1, 4, 0, 4],
        polygon_start: &[0, 7],
    };
    let once = Polygons {
        points: &points,
        ring_start: &[0, 4],
        polygon_start: &[0, 1],
    };

    assert_eq!(
        extrude(&polygons, points[0]).indices.len(),
        extrude(&once, points[0]).indices.len()
    );
}
