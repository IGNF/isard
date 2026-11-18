use super::*;

#[test]
fn points_not_numbers_are_left_out() {
    let points = [
        0.5,
        0.5,
        f64::INFINITY,
        0.5,
        0.25,
        f64::NAN,
        0.5001,
        0.5002,
        -f64::INFINITY,
        1e308,
    ];
    let sorted = sort(&points, &[0, 1, 2, 3, 4]);

    assert_eq!(sorted.data.len(), 2);
    assert!(sorted.grid.len() <= 33 * 33, "{}", sorted.grid.len());
    assert_eq!(*sorted.start.last().unwrap(), 2);

    let mut features: Vec<u32> = sorted.data.iter().map(|p| p.feature).collect();

    features.sort_unstable();
    assert_eq!(features, [0, 3]);
    assert!(sorted.max.x - sorted.min.x < 1e-3);
    // Fewer features than points: the points without one are left out; none at all
    assert_eq!(sort(&points, &[0]).data.len(), 1);

    let none = sort(&[], &[]);

    assert!(none.data.is_empty() && none.grid.len() == 1 && none.start == [0, 0]);
}
