use super::*;

fn assert_near(a: Attitude, b: Attitude) {
    let turn = |d: f64| d - 360.0 * (d / 360.0).round();

    assert!(
        turn(a.heading - b.heading).abs() < 1e-9
            && (a.pitch - b.pitch).abs() < 1e-9
            && turn(a.roll - b.roll).abs() < 1e-9,
        "{a:?} {b:?}"
    );
}

#[test]
fn an_attitude_from_its_rotation() {
    for attitude in [
        Attitude {
            heading: 0.0,
            pitch: 0.0,
            roll: 0.0,
        },
        Attitude {
            heading: 123.4,
            pitch: 2.5,
            roll: -1.25,
        },
        Attitude {
            heading: -170.0,
            pitch: -30.0,
            roll: 60.0,
        },
    ] {
        assert_near(Attitude::from_rotation(attitude.rotation()), attitude);
    }
}

#[test]
fn level_the_heading_turns_by_the_convergence() {
    // The grid's north 1.5° clockwise from the true north: a heading of 90° in the grid is 91.5° from the true north
    let level = Attitude {
        heading: 90.0,
        pitch: 0.0,
        roll: 0.0,
    };

    assert_near(
        level.true_north(1.5f64.to_radians()),
        Attitude { heading: 91.5, ..level },
    );
}

#[test]
fn tilted_the_frame_turns_whole() {
    // Pitch and roll: the frame turned about the up axis, as the SDK's panoramas turn it on the fly
    let attitude = Attitude {
        heading: 30.0,
        pitch: 4.0,
        roll: -3.0,
    };
    let gamma = (-2.0f64).to_radians();
    let turned = attitude.true_north(gamma);
    let expected = DMat3::from_rotation_z(-gamma) * attitude.rotation();

    assert!(turned.rotation().abs_diff_eq(expected, 1e-12));
    assert!((turned.heading - 28.0).abs() < 0.2, "{turned:?}");
}
