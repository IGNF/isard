use super::*;

#[test]
fn overlapping_boxes_are_refused_in_order() {
    let mut g = Grid::new(800.0, 600.0);

    assert!(g.place([10.0, 10.0, 110.0, 30.0]));
    // Overlaps the first: refused, and takes nothing
    assert!(!g.place([100.0, 20.0, 200.0, 40.0]));
    assert!(g.place([111.0, 10.0, 200.0, 30.0]));
    // Across many cells, and off the screen
    assert!(g.place([300.0, 100.0, 700.0, 500.0]));
    assert!(!g.place([650.0, 450.0, 900.0, 700.0]));
    assert!(g.place([-50.0, -50.0, 5.0, 5.0]));
}

#[test]
fn a_reset_grid_is_empty_and_resized() {
    let mut g = Grid::new(800.0, 600.0);
    let empty = g.fingerprint();

    assert!(g.place([10.0, 10.0, 110.0, 30.0]));

    let one = g.fingerprint();

    assert_ne!(one, empty);
    // A refused box takes nothing: the fingerprint holds
    assert!(!g.place([20.0, 20.0, 30.0, 25.0]));
    assert_eq!(g.fingerprint(), one);
    g.reset(1920.0, 1080.0);
    assert_eq!(g.fingerprint(), empty);
    assert!(g.place([20.0, 20.0, 30.0, 25.0]));
    assert!(g.place([1800.0, 1000.0, 1900.0, 1070.0]));
    assert!(!g.place([1850.0, 1050.0, 1860.0, 1060.0]));
    // Smaller again: the cells beyond are dropped, the boxes too
    g.reset(100.0, 100.0);
    assert!(g.place([1850.0, 1050.0, 1860.0, 1060.0]));
}
