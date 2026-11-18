use super::*;

const MS: f64 = 200.0;

#[test]
fn a_parent_fades_out_as_its_children_fade_in() {
    let mut fades = Fades::default();

    // The first tile fades in from nothing
    assert!(fades.update([0], |_| true, 0.0, MS));
    assert!(fades.weight(0) > 0.0 && fades.weight(0) < 1e-6);
    // The parent's fade in over
    assert!(!fades.update([0], |_| true, 1000.0, MS));
    assert!(fades.weight(0).abs() < f32::EPSILON);

    // Its children replace it
    assert!(fades.update([1, 2], |_| true, 1100.0, MS));
    fades.update([1, 2], |_| true, 1150.0, MS);
    assert!((fades.weight(1) - 0.25).abs() < 1e-6);
    assert!((fades.weight(0) + 0.25).abs() < 1e-6);
    assert_eq!(fades.leaving().collect::<Vec<_>>(), [0]);

    // Over: the children whole, the parent gone
    assert!(!fades.update([1, 2], |_| true, 1300.0, MS));
    assert_eq!(fades.weight(1), 0.0);
    assert_eq!(fades.leaving().count(), 0);
}

#[test]
fn a_tile_turning_back_goes_on_from_where_it_was() {
    let mut fades = Fades::default();

    fades.update([0], |_| true, 0.0, MS);
    fades.update([0], |_| true, 1000.0, MS);
    // Fading out a quarter of the way, then selected again: three quarters drawn, fading in from there
    fades.update([], |_| true, 1000.0, MS);
    fades.update([], |_| true, 1050.0, MS);
    fades.update([0], |_| true, 1050.0, MS);
    assert!((fades.weight(0) - 0.75).abs() < 1e-6);
}

#[test]
fn unloaded_tiles_and_no_fade_change_at_once() {
    let mut fades = Fades::default();

    fades.update([0], |_| false, 0.0, MS);
    fades.update([1], |_| false, 1000.0, MS);
    assert_eq!(fades.leaving().count(), 0);

    // `loading: 'immediate'`
    assert!(!fades.update([2], |_| true, 2000.0, 0.0));
    assert_eq!(fades.weight(2), 0.0);
    assert_eq!(fades.leaving().count(), 0);
}
