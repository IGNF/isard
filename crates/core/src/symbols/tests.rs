use super::*;

/// A label at a Mercator point, its text box `wide` pixels across, along a line or not
fn label(x: f64, wide: f32, along: bool) -> Label {
    Label {
        merc: DVec2::new(x, 0.5),
        rect: [-wide / 2.0, -5.0, wide / 2.0, 5.0],
        icon: [0.0; 4],
        flags: flag::TEXT,
        direction: if along { DVec2::X } else { DVec2::ZERO },
        size: [[0.0; 4], [1.0; 4]],
        icon_size: [[0.0; 4], [1.0; 4]],
        height: 0.0,
        path: Vec::new(),
        path_anchor: 0,
        glyphs: Vec::new(),
    }
}

#[test]
fn a_label_of_a_tile_of_another_level_keeps_its_opacity() {
    let mut labels = Labels::default();

    labels.set(vec![label(0.5, 40.0, false), label(0.6, 30.0, true)], 2, 0);
    labels.fade = vec![[1.0; 4], [0.8; 4]];

    // A level up: the point a few metres apart, the line's middle some hundreds of metres along; another text
    // (another box) at the first's place fades in
    labels.set(
        vec![
            label(0.5 + 3e-7, 40.0, false),
            label(0.6 + 1e-5, 30.0, true),
            label(0.5, 50.0, false),
        ],
        3,
        0,
    );

    assert_eq!(labels.fade, vec![[1.0; 4], [0.8; 4], [0.0; 4]]);

    // Too far to be the same: faded in
    labels.set(vec![label(0.5 + 1e-5, 40.0, false)], 1, 0);

    assert_eq!(labels.fade, vec![[0.0; 4]]);
}

#[test]
fn a_label_is_matched_across_the_squares_it_is_looked_for_in() {
    let mut labels = Labels::default();

    // Just before a square's edge (2e-6 wide for a point), then just past it, on either side
    labels.set(
        vec![label(0.5 - 2e-7, 40.0, false), label(0.7 + 2e-7, 40.0, false)],
        2,
        0,
    );
    labels.fade = vec![[1.0; 4], [0.6; 4]];
    labels.set(
        vec![label(0.5 + 3e-7, 40.0, false), label(0.7 - 3e-7, 40.0, false)],
        2,
        0,
    );

    assert_eq!(labels.fade, vec![[1.0; 4], [0.6; 4]]);
}

#[test]
fn a_label_matched_keeps_what_the_placement_showed_of_it() {
    let mut labels = Labels::default();

    labels.set(vec![label(0.5, 40.0, false), label(0.6, 30.0, false)], 2, 0);
    labels.fade = vec![[1.0; 4], [0.0; 4]];
    labels.targets = vec![[true, false], [false; 2]];

    // The first again a tile of another level, a new one: held until placed, the new one not shown yet
    labels.set(vec![label(0.5 + 3e-7, 40.0, false), label(0.7, 30.0, false)], 2, 0);

    assert_eq!(labels.targets, vec![[true, false], [false; 2]]);
}

#[test]
fn a_label_shown_is_held_while_the_camera_moves_only() {
    let mut camera = Camera::new(2.35, 48.85, 16.0);

    camera.width = 800.0;
    camera.height = 600.0;

    // A label at the center of the screen: its box [380, 295, 420, 305]
    let mut labels = Labels::default();

    labels.set(
        vec![Label {
            merc: camera.center,
            ..label(0.0, 40.0, false)
        }],
        1,
        0,
    );

    let mut place = |camera: &Camera, taken: Option<collision::Rect>| {
        let view = camera.view();
        let scene = Scene {
            camera,
            view: &view,
            relief: None,
            copies: &[],
        };
        let mut grid = collision::Grid::new(camera.width, camera.height);

        if let Some(r) = taken {
            grid.insert(r);
        }
        labels.place(&scene, &mut grid, true);

        labels.targets[0][0]
    };

    assert!(place(&camera, None));

    // The camera a little further, a box 3 pixels over it taken by a layer above: shown, held
    camera.center.x += 1e-12;

    assert!(place(&camera, Some([300.0, 280.0, 500.0, 298.0])));

    // The camera still, another box as far over it: placed at its size, hidden
    assert!(!place(&camera, Some([310.0, 280.0, 500.0, 298.0])));
}

#[test]
fn a_placement_over_several_frames_is_the_placement_at_once_shown_when_whole() {
    let mut camera = Camera::new(2.35, 48.85, 16.0);

    camera.width = 800.0;
    camera.height = 600.0;

    // 300 labels over the screen, many over each other (a pixel some 3e-8 of Mercator at zoom 16)
    let pixel = 1.0 / (512.0 * 2f64.powi(16));
    let set = || {
        (0..300)
            .map(|i| {
                let (x, y) = (f64::from((i * 37) % 700) - 350.0, f64::from((i * 53) % 500) - 250.0);

                Label {
                    merc: camera.center + DVec2::new(x, y) * pixel,
                    ..label(0.0, 20.0 + f32::from(u8::try_from(i % 40).unwrap_or(0)), i % 3 == 0)
                }
            })
            .collect::<Vec<_>>()
    };
    let view = camera.view();
    let scene = Scene {
        camera: &camera,
        view: &view,
        relief: None,
        copies: &[],
    };
    let (mut at_once, mut stepped) = (Labels::default(), Labels::default());

    at_once.set(set(), 300, 0);
    stepped.set(set(), 300, 0);
    at_once.place(&scene, &mut collision::Grid::new(800.0, 600.0), true);

    // Out of time at every look: a few labels a step, nothing shown before the end
    let mut grid = collision::Grid::new(800.0, 600.0);
    let mut steps = 1;

    while !stepped.place_step(&scene, &mut grid, &mut || true) {
        assert!(stepped.visible.iter().all(|&v| v == 0.0));
        steps += 1;
    }
    stepped.commit();

    assert!(steps > 5);
    assert!(at_once.targets.iter().any(|t| t[0]) && at_once.targets.iter().any(|t| !t[0]));
    assert_eq!(stepped.targets, at_once.targets);
    assert_eq!(stepped.visible, at_once.visible);
    assert_eq!(stepped.glyph_state, at_once.glyph_state);

    // Nothing changed since: the same boxes taken again, nothing to work out
    let mut again = collision::Grid::new(800.0, 600.0);

    assert!(stepped.place_step(&scene, &mut again, &mut || true));
    stepped.commit();
    assert_eq!(again.fingerprint(), grid.fingerprint());
    assert_eq!(stepped.visible, at_once.visible);
}

#[test]
fn new_labels_while_the_camera_moves_keep_what_showed_of_those_there_already() {
    let mut camera = Camera::new(2.35, 48.85, 16.0);

    camera.width = 800.0;
    camera.height = 600.0;

    let pixel = 1.0 / (512.0 * 2f64.powi(16));
    let at = |x: f64| Label {
        merc: camera.center + DVec2::new(x, 0.0) * pixel,
        ..label(0.0, 40.0, false)
    };
    let view = camera.view();
    let scene = Scene {
        camera: &camera,
        view: &view,
        relief: None,
        copies: &[],
    };
    let mut labels = Labels::default();

    labels.set(vec![at(-100.0)], 1, 0);
    labels.place(&scene, &mut collision::Grid::new(800.0, 600.0), true);
    assert!(labels.targets[0][0]);

    // A tile's new labels: the one there already shows as it did, following the camera; the new one waits for the
    // next placement
    labels.set(vec![at(-100.0), at(100.0)], 2, 0);
    labels.place(&scene, &mut collision::Grid::new(800.0, 600.0), false);
    assert_ne!(labels.visible[0], 0.0);
    assert_eq!(labels.visible[4], 0.0);

    // The next placement places both, the camera as it was
    labels.place(&scene, &mut collision::Grid::new(800.0, 600.0), true);
    assert!(labels.targets[0][0] && labels.targets[1][0]);
}
