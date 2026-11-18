use super::*;

/// A path north, then east: three points at 0, 10 and 20 s
fn north_then_east() -> Path {
    Path::parse(
        &[0.0, 10_000.0, 20_000.0],
        &[2.0, 48.0, 0.0, 2.0, 48.01, 10.0, 2.01, 48.01, 10.0],
        &[3],
    )
    .remove(0)
}

#[test]
fn an_instance_between_its_points_at_their_times() {
    let path = north_then_east();
    let half = path.at(5_000.0).unwrap();

    assert!((half.lat - 48.005).abs() < 1e-9 && (half.lon - 2.0).abs() < 1e-9);
    assert!((half.altitude - 5.0).abs() < 1e-9);
    assert!(half.heading.abs() < 1e-6);
    // On the second segment, heading east
    assert!((path.at(15_000.0).unwrap().heading - 90.0).abs() < 1e-6);
    // Before it starts and after it ends: at its ends
    assert_eq!(path.at(-1.0).unwrap().lat, 48.0);
    assert!((path.at(99_000.0).unwrap().lon - 2.01).abs() < 1e-9);
}

#[test]
fn it_turns_smoothly_into_the_next_segment() {
    let path = north_then_east();
    let before = path.at(8_000.0).unwrap().heading;
    let turning = path.at(9_500.0).unwrap().heading;
    let after = path.at(10_500.0).unwrap().heading;

    assert!(before.abs() < 1e-6);
    assert!(turning > 0.0 && turning < 45.0);
    assert!(after > 45.0 && after < 90.0);
    // Halfway at the point, from either side
    assert!((path.at(10_000.0).unwrap().heading - 45.0).abs() < 1e-6);
}

#[test]
fn at_a_stop_it_keeps_its_heading_and_points_out_of_order_are_left_out() {
    // East, then a stop at the same place
    let path = Path::parse(
        &[0.0, 10.0, 20.0, 5.0],
        &[2.0, 48.0, 0.0, 2.01, 48.0, 0.0, 2.01, 48.0, 0.0, 9.0, 9.0, 0.0],
        &[4],
    )
    .remove(0);

    assert!((path.at(15.0).unwrap().heading - 90.0).abs() < 1e-6);
    assert_eq!(path.times.len(), 3);
    assert_eq!(Path::parse(&[], &[], &[0])[0].at(0.0), None);
}
