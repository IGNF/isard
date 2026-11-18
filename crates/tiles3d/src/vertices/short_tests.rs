use super::short_indices;

#[test]
fn indices_are_short_while_the_vertices_fit() {
    assert_eq!(short_indices(&[0, 65_535, 7], 65_536), Some(vec![0, 65_535, 7]));
    assert_eq!(short_indices(&[0, 65_536], 65_537), None);
}
