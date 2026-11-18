use super::*;

#[test]
fn the_field_is_read_between_its_points_and_round_the_world() {
    // 4 × 3 points round the world (0°, 90°, 180°, 270°), from 60° N to 60° S: u = the column, v = the row
    let u: Vec<f32> = (0..12).map(|i| (i % 4) as f32).collect();
    let v: Vec<f32> = (0..12).map(|i| (i / 4) as f32).collect();
    let field = Field::new(4, 3, u, v, &[0.0, -60.0, 270.0, 60.0]).unwrap();

    assert!(field.wraps);
    assert_eq!(field.at(45.0, 60.0), Some((0.5, 0.0)));
    assert_eq!(field.at(0.0, 0.0), Some((0.0, 1.0)));
    // Past the last column: towards the first again, and west of 0° the same as east of 270°
    assert_eq!(field.at(315.0, 60.0), Some((1.5, 0.0)));
    assert_eq!(field.at(-45.0, 60.0), field.at(315.0, 60.0));
    // Outside its latitudes: none
    assert_eq!(field.at(0.0, 70.0), None);

    // A field of a region: none outside, not a number is none
    let mut region = Field::new(
        2,
        2,
        vec![1.0, 1.0, 1.0, f32::NAN],
        vec![0.0; 4],
        &[2.0, 48.0, 3.0, 49.0],
    )
    .unwrap();

    assert!(!region.wraps);
    assert_eq!(region.at(2.0, 49.0), Some((1.0, 0.0)));
    assert_eq!(region.at(1.9, 48.5), None);
    assert_eq!(region.at(2.9, 48.1), None);
    region.u[3] = 1.0;
    assert_eq!(region.at(2.9, 48.1), Some((1.0, 0.0)));
    // Halfway to a next field
    region.next = Some((vec![3.0; 4], vec![2.0; 4]));
    region.weights = [0.5, 0.5];
    assert_eq!(region.at(2.0, 49.0), Some((2.0, 1.0)));
    // Any weights: 2 times the first plus 3 times the second (a wind from the flows of two of 1 m/s)
    region.weights = [2.0, 3.0];
    assert_eq!(region.at(2.0, 49.0), Some((11.0, 6.0)));
    // Arrays too short or bounds upside down: no field
    assert!(Field::new(3, 3, vec![0.0; 8], vec![0.0; 9], &[0.0, 0.0, 1.0, 1.0]).is_none());
    assert!(Field::new(2, 2, vec![0.0; 4], vec![0.0; 4], &[1.0, 0.0, 0.0, 1.0]).is_none());
}
