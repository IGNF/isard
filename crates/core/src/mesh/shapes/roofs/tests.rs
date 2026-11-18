use super::*;

/// A rectangle of `w` × `h` metres at the origin, one metre a Mercator unit
fn rectangle(w: f64, h: f64) -> Vec<DVec2> {
    vec![
        DVec2::new(0.0, 0.0),
        DVec2::new(w, 0.0),
        DVec2::new(w, h),
        DVec2::new(0.0, h),
    ]
}

#[test]
fn a_square_s_hipped_roof_is_a_pyramid() {
    let roof = roof(&rectangle(10.0, 10.0), RoofShape::Hipped, 1.0, None).expect("a roof");

    assert_eq!(roof.faces.len(), 4);
    assert_eq!(roof.gables.len(), 0);
    // 30° from 5 metres in
    assert!((roof.peak - 5.0 * HIPPED_SLOPE).abs() < 1e-9);
    // Each face a triangle up to the top at the center, its corners on the walls' top
    for face in &roof.faces {
        assert_eq!(face.points.len(), 3);
        assert!(
            face.points
                .iter()
                .any(|&(p, down)| p.distance(DVec2::splat(5.0)) < 1e-9 && down.abs() < 1e-9)
        );
        assert!(face.normal.z > 0.8);
    }
}

#[test]
fn a_long_gabled_roof_has_a_ridge_and_two_gables() {
    let roof = roof(&rectangle(20.0, 8.0), RoofShape::Gabled, 1.0, None).expect("a roof");

    assert_eq!((roof.faces.len(), roof.gables.len()), (2, 2));
    assert!((roof.peak - 4.0 * GABLED_SLOPE).abs() < 1e-9);
    // Each gable: its two corners on the walls' top, the ridge's end between them
    for gable in &roof.gables {
        assert_eq!(gable.points.len(), 3);
        assert!(gable.normal.z.abs() < 1e-12);
        let on_walls = gable.points.iter().filter(|&&(_, d)| (d - roof.peak).abs() < 1e-9);

        assert_eq!(on_walls.count(), 2);
    }
}

#[test]
fn a_mansard_caps_its_steep_slopes_with_a_flat_top() {
    let roof = roof(&rectangle(30.0, 20.0), RoofShape::Mansard, 1.0, None).expect("a roof");

    assert_eq!(roof.faces.len(), 5);
    assert!((roof.peak - MANSARD_HEIGHT).abs() < 1e-9);
    assert!(
        roof.faces
            .iter()
            .any(|f| f.normal.z > 0.999 && f.points.iter().all(|&(_, d)| d.abs() < 1e-9))
    );
}

#[test]
fn a_roof_takes_the_height_given_and_skips_what_it_cannot_cover() {
    let high = roof(&rectangle(10.0, 10.0), RoofShape::Pyramidal, 1.0, Some(6.0)).expect("a roof");

    assert!((high.peak - 6.0).abs() < 1e-9);
    // Flat, degenerate: none
    assert!(roof(&rectangle(10.0, 10.0), RoofShape::Flat, 1.0, None).is_none());
    assert!(roof(&[DVec2::ZERO, DVec2::X, DVec2::X * 2.0], RoofShape::Hipped, 1.0, None).is_none());
    // Clockwise or closed, the same roof
    let mut closed: Vec<DVec2> = rectangle(10.0, 10.0).into_iter().rev().collect();

    closed.push(closed[0]);
    assert_eq!(
        roof(&closed, RoofShape::Hipped, 1.0, None).map(|r| r.peak),
        Some(5.0 * HIPPED_SLOPE)
    );
}

#[test]
fn an_l_s_wings_take_a_roof_each_meeting_over_their_shared_edge() {
    let l = [
        DVec2::new(0.0, 0.0),
        DVec2::new(20.0, 0.0),
        DVec2::new(20.0, 8.0),
        DVec2::new(8.0, 8.0),
        DVec2::new(8.0, 20.0),
        DVec2::new(0.0, 20.0),
    ];
    let l_roof = roof(&l, RoofShape::Hipped, 1.0, None).expect("a roof");

    // Cut across where the wings meet: the wing closed by a gable there, the body's slope rising along the cut
    assert_eq!(l_roof.gables.len(), 1);
    // A wing 4 m wide on the body: its ridge 2 m in, lower than the body's by 2 m at 30° (its gable's top)
    let narrow = [
        DVec2::new(0.0, 0.0),
        DVec2::new(20.0, 0.0),
        DVec2::new(20.0, 8.0),
        DVec2::new(4.0, 8.0),
        DVec2::new(4.0, 20.0),
        DVec2::new(0.0, 20.0),
    ];
    let narrow_roof = roof(&narrow, RoofShape::Hipped, 1.0, None).expect("a roof");
    let gable_top = narrow_roof.gables[0].points.iter().fold(f64::MAX, |m, p| m.min(p.1));

    assert!((gable_top - 2.0 * HIPPED_SLOPE).abs() < 1e-9, "{gable_top}");
    // Both 8 m wide: their tops as high, 4 m in at 30°
    assert!((l_roof.peak - 4.0 * HIPPED_SLOPE).abs() < 1e-9);
    assert!(l_roof.faces.iter().all(|f| f.points.iter().all(|p| p.1 > -1e-9)));
    // A comb of many teeth: too ragged, flat
    let mut comb = vec![DVec2::new(0.0, 0.0), DVec2::new(40.0, 0.0), DVec2::new(40.0, 10.0)];

    for k in (0..10).rev() {
        let x = f64::from(k) * 4.0;

        comb.extend([
            DVec2::new(x + 3.0, 10.0),
            DVec2::new(x + 3.0, 15.0),
            DVec2::new(x + 1.0, 15.0),
            DVec2::new(x + 1.0, 10.0),
        ]);
    }
    comb.push(DVec2::new(0.0, 10.0));
    assert!(roof(&comb, RoofShape::Hipped, 1.0, None).is_none());
}

#[test]
fn an_outline_rounded_to_a_tile_s_grid_still_takes_its_roof() {
    // A rectangle with a wall bent by a few centimetres (a tile's rounding)
    let rounded = [
        DVec2::new(0.0, 0.0),
        DVec2::new(10.0, 0.0),
        DVec2::new(20.0, 0.05),
        DVec2::new(20.0, 10.0),
        DVec2::new(0.0, 10.0),
    ];

    assert_eq!(
        roof(&rounded, RoofShape::Hipped, 1.0, None).map(|r| r.faces.len()),
        Some(4)
    );
}

#[test]
fn a_nearly_convex_outline_takes_its_hull_s_roof() {
    // A rectangle with a small notch (1 m² of its 100)
    let notched = [
        DVec2::new(0.0, 0.0),
        DVec2::new(4.0, 0.0),
        DVec2::new(4.0, 1.0),
        DVec2::new(5.0, 1.0),
        DVec2::new(5.0, 0.0),
        DVec2::new(10.0, 0.0),
        DVec2::new(10.0, 10.0),
        DVec2::new(0.0, 10.0),
    ];

    assert_eq!(
        roof(&notched, RoofShape::Hipped, 1.0, None).map(|r| r.faces.len()),
        Some(4)
    );
}

#[test]
fn roofs_are_generated_by_size_and_shape() {
    assert_eq!(generated(&rectangle(15.0, 15.0), 1.0), RoofShape::Hipped);
    assert_eq!(generated(&rectangle(25.0, 10.0), 1.0), RoofShape::Gabled);
    assert_eq!(generated(&rectangle(40.0, 30.0), 1.0), RoofShape::Mansard);
    assert_eq!(generated(&rectangle(100.0, 80.0), 1.0), RoofShape::Flat);
    // Square metres from Mercator units
    assert_eq!(generated(&rectangle(0.015, 0.015), 1000.0), RoofShape::Hipped);
    assert_eq!(
        RoofShape::from_number(RoofShape::Gabled.number()),
        Some(RoofShape::Gabled)
    );
}
