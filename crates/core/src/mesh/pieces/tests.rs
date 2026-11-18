#[test]
fn items_by_square_are_laid_out_again_by_the_bucket_of_their_parts() {
    // Two squares: items 0 to 2, then 3 and 4
    let items = [0, 1, 2, 3, 4];
    let (out, starts) = by_parts(&items, &[1, 3, 1, 8, 2], Laid::BySquare(&[0, 3, 5]));

    assert_eq!(out, vec![0, 2, 4, 1, 3]);
    // Bucket 1: both squares' ones; 2 parts: the second square's; 4: the first's; 8: the second's
    assert_eq!(starts[0], vec![0, 2, 2]);
    assert_eq!(starts[1], vec![2, 2, 3]);
    assert_eq!(starts[2], vec![3, 4, 4]);
    assert_eq!(starts[3], vec![4, 4, 5]);

    let mut ranges = Vec::new();

    ranges_into(&[0, 1], &starts[0], &mut ranges);
    assert_eq!(ranges, vec![(0, 2)]);

    // Sorted again from their buckets, the relief changed (parts where they lie): item 4 now in 8 parts, 3 in 1
    let (again, starts) = by_parts(&out, &[1, 1, 8, 3, 1], Laid::ByBucket(&starts));

    assert_eq!(again, vec![0, 2, 3, 1, 4]);
    assert_eq!(starts[0], vec![0, 2, 3]);
    assert_eq!(starts[1], vec![3, 3, 3]);
    assert_eq!(starts[2], vec![3, 4, 4]);
    assert_eq!(starts[3], vec![4, 4, 5]);
}

use super::*;
use crate::view::camera::{Camera, mercator};

#[test]
fn diamond_angles_go_round_the_square() {
    let at = |x: f64, y: f64| diamond(DVec2::new(x, y));

    assert_eq!(
        [at(1.0, 0.0), at(0.0, 2.0), at(-3.0, 0.0), at(0.0, -1.0)],
        [0.0, 1.0, 2.0, 3.0]
    );
    assert_eq!(
        [at(1.0, 1.0), at(-1.0, 1.0), at(-1.0, -1.0), at(1.0, -1.0)],
        [0.5, 1.5, 2.5, 3.5]
    );
    // Towards 4 just under the x axis
    assert!(at(1.0, -1e-9) > 3.99);
}

#[test]
fn bent_pieces_know_the_directions_around_them() {
    // South: a diamond angle of 1
    const SOUTH: f32 = 1.0;

    // East, a point repeated, then south (y grows towards the south), as one line
    let points = [
        DVec2::new(0.1, 0.1),
        DVec2::new(0.2, 0.1),
        DVec2::new(0.2, 0.1),
        DVec2::new(0.2, 0.2),
    ];
    let lines = Lines {
        start: &[0, 4],
        points: &points,
    };
    let nodes = [points[0], points[3]];
    let (built, bends) = build_bent(&nodes, &[0, 1], Some(&lines), DVec2::ZERO);

    assert_eq!(bends.len(), built.pieces.len());

    let at = |east: bool| {
        built
            .pieces
            .iter()
            .zip(&bends)
            .filter(|(p, _)| {
                let (dx, dy) = ((p.to[0] - p.from[0]).abs(), (p.to[1] - p.from[1]).abs());

                dx + dy > 0.0 && (dx > dy) == east
            })
            .map(|(_, b)| *b)
            .collect::<Vec<_>>()
    };
    let (east, south) = (at(true), at(false));

    // The east pieces go on south at the corner (only the last one), the south ones come from the east
    assert!(east.iter().all(|b| b[0] == 0.0) && east.iter().any(|b| (b[1] - SOUTH).abs() < 1e-6));
    assert_eq!(east.iter().filter(|b| b[1] > 0.0).count(), 1);
    assert!(south.iter().any(|b| b[0] == 0.0) && south.iter().all(|b| (b[1] - SOUTH).abs() < 1e-6));
    // Without bends, the same pieces
    assert_eq!(build(&nodes, &[0, 1], Some(&lines), DVec2::ZERO).pieces, built.pieces);
}

fn middle(q: &Piece) -> DVec2 {
    DVec2::new(f64::from(q.from[0] + q.to[0]), f64::from(q.from[1] + q.to[1])) / 2.0
}

/// A grid of streets south-east of Paris, `n` × `n` nodes 100 m apart
fn town(n: u32) -> (Vec<DVec2>, Vec<u32>) {
    let o = mercator(2.35, 48.85);
    let step = 100.0 / 40_075_016.686 / 48.85f64.to_radians().cos();
    let nodes = (0..n * n)
        .map(|k| o + DVec2::new(f64::from(k % n), f64::from(k / n)) * step)
        .collect();
    let mut edges = Vec::new();

    for k in 0..n * n {
        if k % n + 1 < n {
            edges.extend([k, k + 1]);
        }

        if k / n + 1 < n {
            edges.extend([k, k + n]);
        }
    }

    (nodes, edges)
}

#[test]
fn every_piece_lies_in_its_square() {
    let (nodes, edges) = town(200);
    let p = build(&nodes, &edges, None, DVec2::ZERO);

    assert_eq!(p.pieces.len(), edges.len() / 2);

    for s in 0..(p.grid.cols * p.grid.rows) as usize {
        for piece in &p.pieces[p.start[s] as usize..p.start[s + 1] as usize] {
            assert_eq!(p.grid.square(middle(piece)) as usize, s);
        }
    }
}

#[test]
fn lines_give_pieces_and_fractions() {
    // One edge A → B bent through a middle point: two pieces, halves of its length
    // (shorter than a square, so not split further)
    let nodes = [DVec2::new(0.5, 0.3), DVec2::new(0.500_002, 0.3)];
    let points = [nodes[0], DVec2::new(0.500_001, 0.300_001), nodes[1]];
    let lines = Lines {
        start: &[0, 3],
        points: &points,
    };
    let p = build(&nodes, &[0, 1], Some(&lines), DVec2::new(0.5, 0.3));

    assert_eq!(p.pieces.len(), 2);

    let mut fractions: Vec<_> = p.pieces.iter().map(|q| q.fractions).collect();

    fractions.sort_by(|a, b| a[0].total_cmp(&b[0]));
    assert!(fractions[0][0].abs() < 1e-6 && (fractions[0][1] - 0.5).abs() < 1e-6);
    assert!((fractions[1][1] - 1.0).abs() < 1e-6);
    assert!(p.pieces.iter().all(|q| q.edge == 0));
}

#[test]
fn long_edges_are_split() {
    // A 50 km straight edge: split to the square size, fractions continuous
    let nodes = [mercator(2.0, 48.0), mercator(2.7, 48.0)];
    let p = build(&nodes, &[0, 1], None, nodes[0]);

    assert!(p.pieces.len() > 50, "{}", p.pieces.len());

    let length = |q: &Piece| f64::from((q.to[0] - q.from[0]).hypot(q.to[1] - q.from[1]));

    assert!(p.pieces.iter().all(|q| length(q) <= p.grid.size * 1.001));
}

#[test]
fn items_sorted_by_square_keep_their_order() {
    let (order, start) = sort_by_square(&[2, 0, 2, 1, 0], 3);

    assert_eq!(order, [1, 4, 3, 0, 2]);
    assert_eq!(start, [0, 2, 3, 5]);
    // Consecutive squares merge, empty ones are skipped
    assert_eq!(ranges(&[0, 1, 2], &start), [(0, 5)]);
    assert_eq!(ranges(&[0, 2], &start), [(0, 2), (3, 5)]);
    assert_eq!(ranges(&[0, 7], &[0, 0, 4]), Vec::new());

    let grid = Grid::over(DVec2::ZERO, DVec2::new(1.0, 0.5), 0.25);

    assert_eq!((grid.cols, grid.rows, grid.len()), (5, 3, 15));
    assert_eq!(grid.square(DVec2::new(0.3, 0.3)), 6);
    assert_eq!(grid.square(DVec2::new(-1.0, 9.0)), 10);
}

#[test]
fn a_margin_widens_the_squares_in_view() {
    // Squares of 100 m around a point: a view next to them sees them only with a margin
    let o = mercator(2.35, 48.85);
    let size = 100.0 / 40_075_016.686;
    let grid = Grid::over(o, o + DVec2::splat(size * 4.0), size);
    let mut c = Camera::new(2.35, 48.85, 18.0);

    c.width = 400.0;
    c.height = 400.0;
    c.center = o + DVec2::new(size * 6.5, size * 2.0);

    let view = c.view();

    assert_eq!(
        squares_in_view(&grid, &view, (0.0, 0.0), 0.0, 0.0, true),
        Vec::<u32>::new()
    );

    let wide = squares_in_view(&grid, &view, (0.0, 0.0), 0.0, size * 2.0, true);

    assert!(!wide.is_empty() && wide.is_sorted());
}

#[test]
fn a_grid_in_view_whole_gives_all_its_squares() {
    // 64 × 64 squares of 100 m, seen from above from far enough to hold them all: every one, without going down
    // to each
    let o = mercator(2.35, 48.85);
    let size = 100.0 / 40_075_016.686;
    let grid = Grid::over(o, o + DVec2::splat(size * 63.5), size);
    let mut c = Camera::new(2.35, 48.85, 12.0);

    c.width = 800.0;
    c.height = 800.0;
    c.center = o + DVec2::splat(size * 32.0);

    let all = squares_in_view(&grid, &c.view(), (0.0, 0.0), 0.0, 0.0, true);

    assert_eq!(grid.len(), 64 * 64);
    assert_eq!(all, (0..64 * 64).collect::<Vec<u32>>());

    // Closer and tilted, part of them, at least those a square by square test finds
    c.zoom = 16.0;
    c.pitch = 60.0;

    let view = c.view();
    let some = squares_in_view(&grid, &view, (0.0, 0.0), 0.0, 0.0, true);
    let one_by_one: Vec<u32> = (0..grid.rows)
        .flat_map(|y| (0..grid.cols).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let mut found = Vec::new();

            visit(
                &grid,
                &view,
                ((0.0, 0.0), 0.0, 0.5, ALL_PLANES),
                (x, y, x + 1, y + 1),
                &mut found,
            );

            !found.is_empty()
        })
        .map(|(x, y)| y * grid.cols + x)
        .collect();

    assert!(!some.is_empty() && some.len() < all.len());
    assert!(one_by_one.iter().all(|s| some.contains(s)), "a square in view left out");
}

#[test]
fn only_squares_in_view() {
    // 20 km × 20 km of streets, a view of a few hundred metres inside it
    let (nodes, edges) = town(200);
    let p = build(&nodes, &edges, None, DVec2::ZERO);
    let mut c = Camera::new(2.45, 48.78, 16.0);

    c.width = 1200.0;
    c.height = 800.0;

    let view = c.view();
    let ranges = p.visible(&view, (0.0, 0.0), 0.0);
    let drawn: u32 = ranges.iter().map(|(a, b)| b - a).sum();

    assert!(
        drawn > 0 && (drawn as usize) < p.pieces.len() / 50,
        "{drawn} of {}",
        p.pieces.len()
    );

    // Every piece on screen is drawn
    let center = c.center;
    let on_screen = p
        .pieces
        .iter()
        .enumerate()
        .filter(|(_, q)| middle(q).distance(center) * view.world_size < 300.0)
        .map(|(k, _)| k as u32);

    for k in on_screen {
        assert!(ranges.iter().any(|(a, b)| (*a..*b).contains(&k)));
    }
    // Tilted, more squares; far away, none
    c.pitch = 70.0;

    let tilted: u32 = p.visible(&c.view(), (0.0, 0.0), 0.0).iter().map(|(a, b)| b - a).sum();

    assert!(tilted > drawn);

    let mut far = Camera::new(-70.0, 40.0, 14.0);

    far.width = 1200.0;
    far.height = 800.0;
    assert_eq!(p.visible(&far.view(), (0.0, 0.0), 0.0), Vec::new());
}

#[test]
fn grids_stay_small_whatever_their_bounds() {
    // Bounds that are not numbers: one square
    for (min, max) in [
        (DVec2::ZERO, DVec2::new(f64::INFINITY, 1.0)),
        (DVec2::new(f64::NAN, 0.0), DVec2::ONE),
        (DVec2::NEG_INFINITY, DVec2::INFINITY),
    ] {
        let grid = Grid::over(min, max, 1e-6);

        assert_eq!(grid.len(), 1, "{min} {max}");
        assert_eq!(grid.square(DVec2::new(f64::NAN, 0.5)), 0);
    }

    // Tiny squares over a wide extent: larger squares, at most MAX_SIDE a side, still covering the extent
    let grid = Grid::over(DVec2::ZERO, DVec2::new(1e6, 1.0), 1e-9);

    assert!(grid.cols <= MAX_SIDE && grid.rows <= MAX_SIDE);
    assert!(f64::from(grid.cols) * grid.size >= 1e6);
    assert_eq!(grid.square(DVec2::new(1e6, 1.0)) % grid.cols, grid.cols - 1);
}

#[test]
fn points_not_numbers_are_left_out_of_the_pieces() {
    let nodes = [
        DVec2::new(0.5, 0.5),
        DVec2::new(0.5001, 0.5),
        DVec2::new(f64::INFINITY, 0.5),
    ];
    let points = [DVec2::new(0.5, 0.5), DVec2::new(f64::NAN, 1.0), DVec2::new(0.5001, 0.5)];
    let lines = Lines {
        start: &[0, 3],
        points: &points,
    };
    // Edge 0 along a line with a point not a number, edge 1 to a node at infinity: no piece reaches them
    let p = build(&nodes, &[0, 1, 0, 2], Some(&lines), nodes[0]);

    assert!(p.grid.len() < 100_000, "{}", p.grid.len());
    assert!(
        p.pieces
            .iter()
            .all(|q| q.from.iter().chain(&q.to).all(|v| v.is_finite()))
    );

    let only_infinite = build(&nodes, &[2, 2], None, DVec2::ZERO);

    assert!(only_infinite.pieces.is_empty() && only_infinite.grid.len() == 1);
}

#[test]
fn visible_squares_are_kept_for_the_same_view() {
    let (nodes, edges) = town(50);
    let p = build(&nodes, &edges, None, DVec2::ZERO);
    let mut c = Camera::new(2.36, 48.84, 16.0);

    c.width = 800.0;
    c.height = 600.0;

    let view = c.view();
    let look = ((0.0, 0.0), 0.0, 0.0, true);
    let mut visible = Visible::default();

    assert!(visible.cached(&view, look).is_none());

    let ranges = visible.update(&p.grid, &p.start, &view, look).to_vec();

    assert_eq!(ranges, p.visible(&view, (0.0, 0.0), 0.0));
    assert_eq!(visible.cached(&view, look), Some(ranges.as_slice()));
    assert!(visible.squares().is_sorted() && !visible.squares().is_empty());
    // Another view or another look: worked out again
    c.bearing = 30.0;
    assert!(visible.cached(&c.view(), look).is_none());
    assert!(visible.cached(&view, ((0.0, 1.0), 0.0, 0.0, true)).is_none());
    visible.invalidate();
    assert!(visible.cached(&view, look).is_none());
}

#[test]
fn the_nearest_squares_first_are_the_same_squares_by_distance() {
    // 64 × 64 squares of 100 m, tilted: the same squares as in order, from the nearest the eye to the farthest
    let o = mercator(2.35, 48.85);
    let size = 100.0 / 40_075_016.686;
    let grid = Grid::over(o, o + DVec2::splat(size * 63.5), size);
    let start: Vec<u32> = (0..=grid.len() as u32).collect();
    let mut c = Camera::new(2.35, 48.85, 16.0);

    (c.width, c.height, c.pitch) = (800.0, 600.0, 60.0);
    c.center = o + DVec2::splat(size * 32.0);

    let view = c.view();
    let look = ((0.0, 0.0), 0.0, 0.0, true);
    let mut nearest = Visible::default();

    nearest.update_nearest_first(&grid, &start, &view, look);

    let distance = |s: u32| {
        view.position(grid.min + grid.corner(s) + DVec2::splat(size / 2.0), 0.0)
            .distance(view.eye)
    };
    let mut sorted = nearest.squares().to_vec();

    // By bands: the nearest first and the farthest last, a square never more than a band nearer than the one
    // before
    let d: Vec<f64> = nearest.squares().iter().map(|&s| distance(s)).collect();
    let (near, far) = (
        d.iter().copied().fold(f64::INFINITY, f64::min),
        d.iter().copied().fold(0.0, f64::max),
    );
    let band = (far - near) / (BANDS - 1) as f64;

    assert!(d.windows(2).all(|w| w[1] >= w[0] - band));
    assert!(d[0] - near <= band && far - d[d.len() - 1] <= band);
    sorted.sort_unstable();
    assert_eq!(sorted, squares_in_view(&grid, &view, (0.0, 0.0), 0.0, 0.0, true));
    assert!(sorted.len() > 10);
}
