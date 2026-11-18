use super::*;

#[test]
fn observers_from_numbers() {
    let s = Settings::new(
        &[
            2.0,
            48.0,
            f64::NAN,
            500.0,
            90.0,
            10.0,
            60.0,
            40.0,
            3.0,
            47.0,
            2.0,
            100.0,
            f64::NAN,
            0.0,
            0.0,
            0.0,
        ],
        &[0.0, 1.0, 0.0],
        &[2.0],
        f32::NAN,
        &[],
    );

    assert_eq!(s.observers.len(), 2);
    assert!((s.observers[0].height - 1.7).abs() < 1e-12);
    assert!(s.observers[0].cone.is_some() && s.observers[1].cone.is_none());
    assert_eq!(s.hidden, [1.0, 0.0, 0.0]);
    assert!((s.opacity - 0.5).abs() < 1e-6 && s.outline.is_none());
}

#[test]
fn a_cone_looks_along_its_heading() {
    let cone = Cone {
        heading: 90.0,
        tilt: 0.0,
        across: 90.0,
        up: 40.0,
    };
    let [right, up, forward] = cone.axes();

    // East, then the right is south (y), up is up
    assert!((forward - DVec3::X).length() < 1e-9);
    assert!((right - DVec3::Y).length() < 1e-9);
    assert!((up - DVec3::Z).length() < 1e-9 || (up + DVec3::Z).length() < 1e-9);
    assert!((cone.tangents().0 - 1.0).abs() < 1e-9);

    let mut segments = Vec::new();

    cone.outline(DVec3::ZERO, 10.0, &mut segments);
    assert_eq!(segments.len(), 3 + STEPS);
    assert!(segments.iter().flatten().all(|p| p.length() <= 10.0 + 1e-9));
}

fn radar(range: f64) -> Observer {
    Observer {
        position: DVec2::new(5.904, 45.1261),
        height: 15.0,
        range,
        cone: None,
    }
}

#[test]
fn the_relief_round_an_observer_is_finer_near_it_and_covers_its_range() {
    let circumference = 40_075_016.7;
    let (tiles, heights) = relief_tiles([Reach::from(&radar(40_000.0))], circumference, 15);
    let here = mercator(5.904, 45.1261);
    let holding = |m: DVec2| {
        tiles.iter().find(|t| {
            let (min, max) = t.bounds();

            (min.x..max.x).contains(&m.x) && (min.y..max.y).contains(&m.y)
        })
    };

    assert!(tiles.len() <= RELIEF_TILES);
    // At the observer the finest level (past the elevation's), 30 km away a coarse one, 100 km away none
    assert_eq!(holding(here).map(|t| t.z), Some(17));
    assert!(heights.iter().all(|t| t.z <= 15) && heights.len() < tiles.len());
    assert!(
        holding(here + DVec2::new(30_000.0 / (circumference * 45.1261_f64.to_radians().cos()), 0.0))
            .is_some_and(|t| t.z < 12)
    );
    assert!(holding(here + DVec2::new(100_000.0 / (circumference * 45.1261_f64.to_radians().cos()), 0.0)).is_none());
}

#[test]
fn the_tiles_do_not_overlap() {
    let (tiles, _) = relief_tiles([&radar(40_000.0), &radar(5_000.0)].map(Reach::from), 40_075_016.7, 15);
    let overlap = tiles.iter().any(|a| {
        tiles
            .iter()
            .any(|b| a != b && a.z < b.z && (b.x >> (b.z - a.z)) == a.x && (b.y >> (b.z - a.z)) == a.y)
    });

    assert!(!overlap);
}

#[test]
fn a_segment_is_as_far_from_a_box_as_its_nearest_point() {
    let (min, max) = (DVec2::ZERO, DVec2::ONE);

    // Across, ending inside, past a corner, along a side
    assert!(segment_to_box(DVec2::new(-1.0, 0.5), DVec2::new(2.0, 0.5), min, max).abs() < 1e-12);
    assert!(segment_to_box(DVec2::new(0.5, 0.5), DVec2::new(3.0, 3.0), min, max).abs() < 1e-12);
    assert!((segment_to_box(DVec2::new(2.0, 1.0), DVec2::new(1.0, 2.0), min, max) - 0.5_f64.sqrt()).abs() < 1e-12);
    assert!((segment_to_box(DVec2::new(-1.0, 2.0), DVec2::new(3.0, 2.0), min, max) - 1.0).abs() < 1e-12);
    // A point
    assert!((segment_to_box(DVec2::new(3.0, 0.5), DVec2::new(3.0, 0.5), min, max) - 2.0).abs() < 1e-12);
}

#[test]
fn the_relief_along_a_line_of_sight_is_fine_all_along_it() {
    let circumference = 40_075_016.7;
    // From the Aiguille du Midi to Courmayeur, 13 km
    let (from, to) = (DVec2::new(6.8873, 45.8786), DVec2::new(6.9681, 45.7915));
    let (tiles, _) = relief_tiles([Reach { from, to, range: 100.0 }], circumference, 15);
    let holding = |at: DVec2| {
        let m = mercator(at.x, at.y);

        tiles.iter().find(|t| {
            let (min, max) = t.bounds();

            (min.x..max.x).contains(&m.x) && (min.y..max.y).contains(&m.y)
        })
    };

    assert!(tiles.len() <= RELIEF_TILES);
    // Its ends and its middle at the elevation's level or finer, 5 km aside nothing
    assert!(
        [from, to, (from + to) / 2.0]
            .into_iter()
            .all(|at| holding(at).is_some_and(|t| t.z >= 15))
    );
    assert!(holding((from + to) / 2.0 + DVec2::new(0.07, 0.0)).is_none());
}
