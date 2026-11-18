use super::*;
use std::f64::consts::{FRAC_PI_2, PI};

/// A curved label of three glyphs 10 pixels wide side by side, its anchor the middle of the second
fn curved(path_anchor: usize) -> Label {
    Label {
        merc: DVec2::ZERO,
        rect: [-15.0, -5.0, 15.0, 5.0],
        icon: [0.0; 4],
        flags: flag::TEXT | flag::TEXT_ALONG | flag::TEXT_CURVED,
        direction: DVec2::X,
        size: [[0.0; 4], [1.0; 4]],
        icon_size: [[0.0; 4], [1.0; 4]],
        height: 0.0,
        path: vec![DVec2::ZERO; 3],
        path_anchor,
        glyphs: vec![
            (0, [-15.0, -5.0, 10.0, 10.0]),
            (1, [-5.0, -5.0, 10.0, 10.0]),
            (2, [5.0, -5.0, 10.0, 10.0]),
        ],
    }
}

#[test]
fn a_curved_text_follows_its_line_and_is_read_left_to_right() {
    let mut grid = collision::Grid::new(800.0, 600.0);
    let (mut boxes, mut glyphs, mut changed) = (Vec::new(), vec![0f32; 12], false);
    // A line bending down by 30° at the anchor (100, 100)
    let bend = DVec2::new(100.0 + 50.0 * (PI / 6.0).cos(), 100.0 + 50.0 * (PI / 6.0).sin());
    let line = [DVec2::new(50.0, 100.0), DVec2::new(100.0, 100.0), bend];
    let at = DVec2::new(100.0, 100.0);
    let state = place_curved(
        &curved(1),
        (at, 1),
        1.0,
        (
            Some(&mut Room {
                grid: &mut grid,
                boxes: &mut boxes,
            }),
            false,
        ),
        &mut Curve {
            points: line.to_vec(),
            ..Curve::default()
        },
        (&mut glyphs, &mut changed),
    );

    assert_eq!(state.map(|s| s[0] as u32), Some(shown::TEXT | shown::CURVED));
    assert!(changed && boxes.len() == 3);
    // The first glyph 10 pixels before the anchor, flat; the last 10 after it, down the bend
    assert!((glyphs[0] + 10.0).abs() < 1e-4 && glyphs[1].abs() < 1e-4 && glyphs[2].abs() < 1e-6);
    assert!((f64::from(glyphs[10]) - PI / 6.0).abs() < 1e-6);
    assert!((f64::from(glyphs[8]) - 10.0 * (PI / 6.0).cos()).abs() < 1e-3);

    // The same line drawn right to left: read the other way, its glyphs upright
    let back = [line[2], line[1], line[0]];
    let mut grid = collision::Grid::new(800.0, 600.0);
    let mut glyphs = vec![0f32; 12];

    assert!(
        place_curved(
            &curved(1),
            (at, 1),
            1.0,
            (
                Some(&mut Room {
                    grid: &mut grid,
                    boxes: &mut boxes
                }),
                false
            ),
            &mut Curve {
                points: back.to_vec(),
                ..Curve::default()
            },
            (&mut glyphs, &mut changed)
        )
        .is_some()
    );
    assert!(glyphs[2].abs() < 1e-6 && (glyphs[0] + 10.0).abs() < 1e-4);
    assert!((f64::from(glyphs[10]) - PI / 6.0).abs() < 1e-6);
}

#[test]
fn a_curved_text_off_its_line_or_round_a_sharp_bend_does_not_show() {
    let mut boxes = Vec::new();
    let at = DVec2::new(100.0, 100.0);
    let place = |line: &[DVec2], scale: f64, boxes: &mut Vec<_>| {
        let mut grid = collision::Grid::new(800.0, 600.0);

        place_curved(
            &curved(1),
            (at, 1),
            scale,
            (Some(&mut Room { grid: &mut grid, boxes }), false),
            &mut Curve {
                points: line.to_vec(),
                ..Curve::default()
            },
            (&mut [0f32; 12], &mut false),
        )
    };
    let short = [DVec2::new(95.0, 100.0), at, DVec2::new(130.0, 100.0)];

    // Too long for its line before the anchor
    assert!(place(&short, 1.0, &mut boxes).is_none());
    // A right angle at the anchor
    let corner = [DVec2::new(50.0, 100.0), at, DVec2::new(100.0, 150.0)];

    assert!(place(&corner, 1.0, &mut boxes).is_none());
    // Smaller, it fits on the straight part
    assert!(place(&short, 0.4, &mut boxes).is_some());
}

#[test]
fn a_curved_text_projects_only_the_line_it_reaches() {
    let mut label = curved(3);

    // Points 10 apart on a straight line, the anchor the fourth
    label.path = (0..10).map(|i| DVec2::new(f64::from(i) * 10.0, 0.0)).collect();

    let projected = std::cell::Cell::new(0);
    let project = |m: DVec2| {
        projected.set(projected.get() + 1);

        Some(m)
    };
    let mut points = Vec::new();
    let k = line_on_screen(&label, 15.0, project, &mut points).unwrap();

    // Two points each way are enough for 15 pixels: 20 and 40 from the anchor at 30, 50
    assert_eq!(points, [10.0, 20.0, 30.0, 40.0, 50.0].map(|x| DVec2::new(x, 0.0)));
    assert_eq!((k, projected.get()), (2, 5));
    // A point behind the globe: none
    assert!(line_on_screen(&label, 15.0, |m: DVec2| (m.x < 45.0).then_some(m), &mut points).is_none());
}

#[test]
fn label_boxes_turn_with_the_text() {
    let at = DVec2::new(100.0, 50.0);
    let rect = [-20.0, -5.0, 20.0, 5.0];
    let flat = label_box(at, rect, 1.0, 0.0);

    assert_eq!(flat, [80.0, 45.0, 120.0, 55.0]);
    // Twice as large
    assert_eq!(label_box(at, rect, 2.0, 0.0), [60.0, 40.0, 140.0, 60.0]);

    // A quarter turn: the box stands up
    let turned = label_box(at, rect, 1.0, FRAC_PI_2);

    for (a, b) in turned.iter().zip([95.0, 30.0, 105.0, 70.0]) {
        assert!((a - b).abs() < 1e-9, "{turned:?}");
    }
}

#[test]
fn text_along_a_line_stays_upright() {
    let upright = |at, ahead| keep_upright(angle_of(at, ahead));
    let o = DVec2::ZERO;

    assert_eq!(upright(o, DVec2::new(1.0, 0.0)), 0.0);
    // Running right to left: turned half a turn, read left to right
    assert!(upright(o, DVec2::new(-1.0, 0.0)).abs() < 1e-12);
    assert!((upright(o, DVec2::new(1.0, 1.0)) - PI / 4.0).abs() < 1e-12);
    assert!((upright(o, DVec2::new(-1.0, -1.0)) - PI / 4.0).abs() < 1e-12);
    assert!(upright(o, DVec2::new(0.0, -1.0)).abs() <= FRAC_PI_2);
}

#[test]
fn text_and_icon_show_together_unless_optional() {
    use flag::{ICON, ICON_OPTIONAL, TEXT, TEXT_OPTIONAL};
    let both = TEXT | ICON;

    // Neither optional: both or nothing
    assert_eq!(decide(both, true, true), (true, true));
    assert_eq!(decide(both, true, false), (false, false));
    assert_eq!(decide(both, false, true), (false, false));
    // The text optional: the icon alone where the text does not fit, never the text alone
    assert_eq!(decide(both | TEXT_OPTIONAL, false, true), (false, true));
    assert_eq!(decide(both | TEXT_OPTIONAL, true, false), (false, false));
    // The icon optional: the text alone
    assert_eq!(decide(both | ICON_OPTIONAL, true, false), (true, false));
    assert_eq!(decide(both | ICON_OPTIONAL, false, true), (false, false));

    // Both optional: each on its own
    let either = both | TEXT_OPTIONAL | ICON_OPTIONAL;

    assert_eq!(decide(either, false, true), (false, true));
    assert_eq!(decide(either, true, false), (true, false));
    // Only a text, only an icon
    assert_eq!(decide(TEXT, true, false), (true, false));
    assert_eq!(decide(ICON, false, true), (false, true));
    assert_eq!(decide(ICON, true, false), (false, false));
    assert_eq!(decide(0, true, true), (false, false));
}

#[test]
fn a_label_and_its_icon_collide_as_two_boxes() {
    // A point of interest: its icon at the anchor, its text below; another label's text over the first's text
    let mut grid = collision::Grid::new(800.0, 600.0);
    let at = DVec2::new(400.0, 300.0);
    let icon = label_box(at, [-8.0, -8.0, 8.0, 8.0], 1.0, 0.0);
    let text = label_box(at, [-30.0, 10.0, 30.0, 24.0], 1.0, 0.0);
    let (t, i) = decide(flag::TEXT | flag::ICON, !grid.collides(&text), !grid.collides(&icon));

    assert!(t && i);
    grid.insert(text);
    grid.insert(icon);

    // Its text over the first text, its icon clear of both: with an optional text, its icon alone shows
    let other = DVec2::new(410.0, 345.0);
    let icon2 = label_box(other, [-8.0, -8.0, 8.0, 8.0], 1.0, 0.0);
    let text2 = label_box(other, [-30.0, -30.0, 30.0, -16.0], 1.0, 0.0);

    assert!(grid.collides(&text2) && !grid.collides(&icon2));

    let flags = flag::TEXT | flag::ICON | flag::TEXT_OPTIONAL;

    assert_eq!(decide(flags, false, true), (false, true));
    // A box between the icon and the text of the first label is free: they are not one box
    assert!(!grid.collides(&[440.0, 290.0, 450.0, 300.0]));

    // An icon twice as large, turned with its line: its box scales and turns
    let turned = label_box(at, [-10.0, -2.0, 10.0, 2.0], 2.0, FRAC_PI_2);

    for (a, b) in turned.iter().zip([396.0, 280.0, 404.0, 320.0]) {
        assert!((a - b).abs() < 1e-9, "{turned:?}");
    }
}

#[test]
fn icons_turn_with_their_line_and_texts_stay_upright() {
    let label = |flags| Label {
        merc: DVec2::ZERO,
        rect: [-20.0, -5.0, 20.0, 5.0],
        icon: [-4.0, -3.0, 4.0, 3.0],
        flags,
        direction: DVec2::X,
        size: [[0.0; 4], [1.0; 4]],
        icon_size: [[0.0; 4], [1.0; 4]],
        height: 0.0,
        path: Vec::new(),
        path_anchor: 0,
        glyphs: Vec::new(),
    };
    let at = DVec2::new(100.0, 100.0);
    let mut boxes = Vec::new();
    // A one-way arrow on a line running down to the left: the arrow points along it, flipped from upright
    let mut grid = collision::Grid::new(800.0, 600.0);
    let arrow = label(flag::ICON | flag::ICON_ALONG);
    let line = 0.75 * PI;
    let state = place_label(
        &arrow,
        at,
        (1.0, 1.0),
        Some(line),
        Some(&mut Room {
            grid: &mut grid,
            boxes: &mut boxes,
        }),
        [false; 2],
    )
    .unwrap();
    let bits = state[0] as u32;

    assert_eq!(bits, shown::ICON | shown::TURN_ICON | shown::FLIP);
    assert!((f64::from(state[1]) + PI / 4.0).abs() < 1e-6);

    // A shield stretched around its text turns with it, upright
    let mut grid = collision::Grid::new(800.0, 600.0);
    let shield = label(flag::TEXT | flag::ICON | flag::TEXT_ALONG | flag::ICON_ALONG | flag::ICON_UPRIGHT);
    let state = place_label(
        &shield,
        at,
        (1.0, 1.0),
        Some(line),
        Some(&mut Room {
            grid: &mut grid,
            boxes: &mut boxes,
        }),
        [false; 2],
    )
    .unwrap();

    assert_eq!(
        state[0] as u32,
        shown::TEXT | shown::ICON | shown::TURN_TEXT | shown::TURN_ICON
    );

    // A horizontal label: nothing turns; its icon ignoring the placement takes no room, its text does
    let mut grid = collision::Grid::new(800.0, 600.0);

    boxes.clear();

    let poi = label(flag::TEXT | flag::ICON | flag::ICON_IGNORE_PLACEMENT);
    let state = place_label(
        &poi,
        at,
        (1.0, 2.0),
        None,
        Some(&mut Room {
            grid: &mut grid,
            boxes: &mut boxes,
        }),
        [false; 2],
    )
    .unwrap();

    assert_eq!(state, [(shown::TEXT | shown::ICON) as f32, 0.0, 1.0, 2.0]);
    assert_eq!(boxes, [[80.0, 95.0, 120.0, 105.0]]);
    // The same label again over it: its text does not fit, and its icon needs its text
    assert!(
        place_label(
            &poi,
            at,
            (1.0, 2.0),
            None,
            Some(&mut Room {
                grid: &mut grid,
                boxes: &mut boxes
            }),
            [false; 2]
        )
        .is_none()
    );
    // Following the camera, without a room: it shows, taking nothing
    assert!(place_label(&poi, at, (1.0, 2.0), None, None, [false; 2]).is_some());
    assert_eq!(boxes.len(), 1);

    // Shrunk to nothing, the text is none: the icon shows alone
    let mut grid = collision::Grid::new(800.0, 600.0);
    let state = place_label(
        &poi,
        at,
        (0.0, 2.0),
        None,
        Some(&mut Room {
            grid: &mut grid,
            boxes: &mut boxes,
        }),
        [false; 2],
    )
    .unwrap();

    assert_eq!(state[0] as u32, shown::ICON);
}

#[test]
fn a_part_shown_before_keeps_its_place_against_one_it_only_just_overlaps() {
    let text = Label {
        merc: DVec2::ZERO,
        rect: [-20.0, -5.0, 20.0, 5.0],
        icon: [0.0; 4],
        flags: flag::TEXT,
        direction: DVec2::ZERO,
        size: [[0.0; 4], [1.0; 4]],
        icon_size: [[0.0; 4], [1.0; 4]],
        height: 0.0,
        path: Vec::new(),
        path_anchor: 0,
        glyphs: Vec::new(),
    };
    let at = DVec2::new(100.0, 100.0);
    // Its box [80, 95, 120, 105] under another taken before, by `overlap` pixels
    let place = |overlap: f64, held| {
        let mut grid = collision::Grid::new(800.0, 600.0);
        let mut boxes = Vec::new();

        grid.insert([50.0, 80.0, 150.0, 95.0 + overlap]);

        let state = place_label(
            &text,
            at,
            (1.0, 1.0),
            None,
            Some(&mut Room {
                grid: &mut grid,
                boxes: &mut boxes,
            }),
            [held, false],
        );

        (state.is_some(), boxes)
    };

    // Not shown before: a pixel over is too many; shown: kept up to `HELD`, taking its whole box
    assert!(!place(1.0, false).0);
    assert_eq!(place(3.0, true), (true, vec![[80.0, 95.0, 120.0, 105.0]]));
    assert!(!place(HELD + 1.0, true).0);

    // The glyphs of a curved text the same: its line at y = 100, its glyphs 10 pixels high
    let line = [DVec2::new(50.0, 100.0), at, DVec2::new(150.0, 100.0)];
    let curved_under = |held| {
        let mut grid = collision::Grid::new(800.0, 600.0);
        let mut boxes = Vec::new();

        grid.insert([0.0, 80.0, 800.0, 98.0]);

        place_curved(
            &curved(1),
            (at, 1),
            1.0,
            (
                Some(&mut Room {
                    grid: &mut grid,
                    boxes: &mut boxes,
                }),
                held,
            ),
            &mut Curve {
                points: line.to_vec(),
                ..Curve::default()
            },
            (&mut [0f32; 12], &mut false),
        )
        .is_some()
    };

    assert!(!curved_under(false) && curved_under(true));
    // A box narrower than twice `HELD` is held down to its middle
    assert_eq!(tested([0.0, 0.0, 4.0, 20.0], true), [2.0, 5.0, 2.0, 15.0]);
    assert_eq!(tested([0.0, 0.0, 4.0, 20.0], false), [0.0, 0.0, 4.0, 20.0]);
}
