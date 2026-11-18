use super::*;
use crate::view::camera::lon_lat;

/// A square ring of longitudes and latitudes around a Mercator box
fn square(min: DVec2, max: DVec2) -> Vec<f64> {
    [min, DVec2::new(max.x, min.y), max, DVec2::new(min.x, max.y)]
        .iter()
        .flat_map(|&m| {
            let p = lon_lat(m);

            [p.x, p.y]
        })
        .collect()
}

#[test]
fn a_tile_within_the_polygon_is_kept_and_one_outside_cleared() {
    let tile = TileId::new(10, 512, 340);
    let (min, max) = tile.bounds();
    let side = max - min;
    let ring = square(min - side, max + side);
    let mask = Mask::new(&ring, &[4], &[1], false);

    assert_eq!(mask.cover(tile), Cover::Kept);
    assert_eq!(mask.cover(TileId::new(10, 600, 340)), Cover::Cleared);

    let outside = Mask::new(&ring, &[4], &[1], true);

    assert_eq!(outside.cover(tile), Cover::Cleared);
    assert_eq!(outside.cover(TileId::new(10, 600, 340)), Cover::Kept);
}

#[test]
fn a_hole_over_a_tile_clears_it() {
    let tile = TileId::new(10, 512, 340);
    let (min, max) = tile.bounds();
    let side = max - min;
    let ring = [
        square(min - side, max + side),
        square(min - side * 0.5, max + side * 0.5),
    ]
    .concat();

    assert_eq!(Mask::new(&ring, &[4, 4], &[2], false).cover(tile), Cover::Cleared);
}

#[test]
fn a_polygon_across_a_tile_cuts_it_along_its_edge() {
    let tile = TileId::new(10, 512, 340);
    let (min, max) = tile.bounds();
    let side = max - min;
    // The west half of the tile, and far past it on the other sides
    let ring = square(min - side, DVec2::new(min.x + side.x * 0.5, max.y + side.y));
    let Cover::Cut {
        vertices: triangles,
        counts,
    } = Mask::new(&ring, &[4], &[1], false).cover(tile)
    else {
        panic!("the tile is cut");
    };
    let xs: Vec<f32> = triangles.iter().map(|p| p[0]).collect();

    // One polygon: its triangles, then its box
    assert_eq!(counts.len(), 1);
    assert_eq!(counts[0] % 3, 0);
    assert_eq!(triangles.len(), counts[0] as usize + 6);
    // Its east edge through the middle of the tile, x 0 in its clip space; nothing past the margin
    assert!(xs.iter().any(|x| x.abs() < 1e-4));
    assert!(
        triangles
            .iter()
            .flatten()
            .all(|v| v.abs() <= 1.0 + MARGIN as f32 + 1e-5)
    );
}

#[test]
fn two_polygons_that_overlap_join() {
    let tile = TileId::new(10, 512, 340);
    let (min, max) = tile.bounds();
    let side = max - min;
    // Each holds the tile: as one ring of two, even-odd would leave it out
    let rings = [
        square(min - side, max + side),
        square(min - side * 2.0, max + side * 2.0),
    ]
    .concat();

    assert_eq!(Mask::new(&rings, &[4, 4], &[1, 1], false).cover(tile), Cover::Kept);
    assert_eq!(Mask::new(&rings, &[4, 4], &[1, 1], true).cover(tile), Cover::Cleared);
    // A polygon whose hole holds the tile, and another polygon holding it: kept
    let holed = [
        square(min - side * 2.0, max + side * 2.0),
        square(min - side, max + side),
        square(min - side * 0.5, max + side * 0.5),
    ]
    .concat();

    assert_eq!(Mask::new(&holed, &[4, 4, 4], &[2, 1], false).cover(tile), Cover::Kept);
}

#[test]
fn rings_of_fewer_than_three_points_are_left_out() {
    let mask = Mask::new(&[0.0, 0.0, 1.0, 1.0], &[2], &[1], false);

    assert_eq!(mask.cover(TileId::new(0, 0, 0)), Cover::Cleared);
}
