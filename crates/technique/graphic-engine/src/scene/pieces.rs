//! Lines as straight pieces, sorted by square of a grid over them: what a network or a vector tile's lines upload
//! once (the squares in view drawn each frame are the former base's `scene::pieces`).
//!
//! An edge runs from node A to node B along its line (or straight). Each piece of that line knows its edge and its
//! fractions of the edge's length at both ends, so that the value along it can be worked out from the two nodes and
//! the edge's costs. Pieces longer than a square are split, so that a piece never reaches further than half a square
//! out of its own: the squares, widened by that much, bound everything drawn in them.

use glam::DVec2;

/// Squares along the longer side of the network
const SQUARES_ACROSS: f64 = 256.0;
/// Smallest square, Mercator units (about 500 m at the equator, 330 m at 48°)
const MIN_SQUARE: f64 = 1.247_660_116_819_545_7e-5;
/// Most squares along a side of any grid: the squares grow past it (16 M squares at most)
const MAX_SIDE: u32 = 4096;

/// The grid of a network, Mercator
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    /// Corner of the first square (north-west), Mercator
    pub min: DVec2,
    /// Side of a square, Mercator
    pub size: f64,
    /// Squares from west to east, at least 1
    pub cols: u32,
    /// Squares from north to south, at least 1; square `j * cols + i` is column `i` of row `j`
    pub rows: u32,
}

impl Grid {
    /// A grid of squares of side `size` from `min`, enough of them to cover `max`, at most `MAX_SIDE` along a side
    /// (larger squares then); bounds that are not numbers give one square at the origin
    #[must_use]
    pub fn over(min: DVec2, max: DVec2, size: f64) -> Self {
        let (min, max) = if min.is_finite() && max.is_finite() {
            (min, max)
        } else {
            (DVec2::ZERO, DVec2::ZERO)
        };
        let extent = (max - min).max(DVec2::ZERO);
        let size = if size.is_finite() && size > 0.0 { size } else { 1.0 };
        // A little under the limit: the rounding of the division never adds a square past it
        let size = size.max(extent.max_element() / f64::from(MAX_SIDE - 2));
        let squares = |e: f64| ((e / size) as u32).saturating_add(1).min(MAX_SIDE);

        Self {
            min,
            size,
            cols: squares(extent.x),
            rows: squares(extent.y),
        }
    }

    /// Number of squares
    #[must_use]
    pub fn len(&self) -> usize {
        self.cols as usize * self.rows as usize
    }

    /// Whether the grid has no square (never: a grid has at least one)
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// A square's north-west corner from the grid's (Mercator)
    #[must_use]
    pub fn corner(&self, square: u32) -> DVec2 {
        DVec2::new(f64::from(square % self.cols), f64::from(square / self.cols)) * self.size
    }

    /// The square holding a point (the nearest one for a point outside)
    #[must_use]
    pub fn square(&self, m: DVec2) -> u32 {
        let cell = ((m - self.min) / self.size).floor();
        let column = (cell.x.max(0.0) as u32).min(self.cols - 1);
        let row = (cell.y.max(0.0) as u32).min(self.rows - 1);

        row * self.cols + column
    }

    /// The squares reaching into the rectangle `min`..`max` (Mercator), in increasing order; none outside the grid
    #[must_use]
    pub fn squares_over(&self, min: DVec2, max: DVec2) -> Vec<u32> {
        let end = self.min + DVec2::new(f64::from(self.cols), f64::from(self.rows)) * self.size;

        if !(min.cmplt(end).all() && max.cmpgt(self.min).all()) {
            return Vec::new();
        }

        let (first, last) = (self.square(min), self.square(max));
        let columns = first % self.cols..=last % self.cols;

        (first / self.cols..=last / self.cols)
            .flat_map(|row| columns.clone().map(move |column| row * self.cols + column))
            .collect()
    }
}

/// One piece, as uploaded (28 bytes): its ends relative to the network origin (Mercator), its fractions of the
/// edge's length at both ends, its edge
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Piece {
    /// Start, relative to the network origin (Mercator)
    pub from: [f32; 2],
    /// End, relative to the network origin (Mercator)
    pub to: [f32; 2],
    /// Fractions of the edge's length at `from` and `to` (0 at node A, 1 at node B)
    pub fractions: [f32; 2],
    /// Index of the edge the piece belongs to
    pub edge: u32,
}

/// Pieces of a network, square after square
pub struct Pieces {
    /// The squares the pieces are sorted by
    pub grid: Grid,
    /// Pieces of square `s`: `start[s] .. start[s + 1]`
    pub start: Vec<u32>,
    /// Every piece, square after square
    pub pieces: Vec<Piece>,
}

/// Lines of the edges: those of edge `e` are `points[start[e] .. start[e + 1]]`, from A to B (Mercator)
pub struct Lines<'a> {
    /// Where the line of each edge starts in `points`, with one more entry for the end of the last
    pub start: &'a [u32],
    /// Points of every line, one after the other, Mercator
    pub points: &'a [DVec2],
}

/// The line of edge `e` from A to B: its points, or its two nodes (put in `ends`)
fn line_of<'a>(
    e: usize,
    nodes: &[DVec2],
    edges: &[u32],
    lines: Option<&'a Lines>,
    ends: &'a mut [DVec2; 2],
) -> &'a [DVec2] {
    if let Some(lines) = lines
        && e + 1 < lines.start.len()
    {
        let first = lines.start[e] as usize;
        let end = lines.start[e + 1] as usize;

        if end >= first + 2 && end <= lines.points.len() {
            return &lines.points[first..end];
        }
    }
    *ends = [nodes[edges[e * 2] as usize], nodes[edges[e * 2 + 1] as usize]];

    ends
}

/// Cuts the edges into pieces. `nodes`: Mercator positions; `edges`: node index pairs; `lines`: their shapes (an
/// edge with fewer than two points is straight); `origin`: subtracted from every point.
#[must_use]
pub fn build(nodes: &[DVec2], edges: &[u32], lines: Option<&Lines>, origin: DVec2) -> Pieces {
    cut(nodes, edges, lines, origin, None)
}

/// `build`, with the bends of each piece in the same order: the direction its line comes from at its start and the
/// one it goes on in at its end (`diamond` angles in Mercator), its own where its line starts or ends or runs on
/// straight (a piece split at a square's side). What the vector tiles' lines join and offset with
#[must_use]
pub fn build_bent(nodes: &[DVec2], edges: &[u32], lines: Option<&Lines>, origin: DVec2) -> (Pieces, Vec<[f32; 2]>) {
    let mut bends = Vec::new();
    let pieces = cut(nodes, edges, lines, origin, Some(&mut bends));

    (pieces, bends)
}

/// A direction as a diamond angle: 0 to 4 round the unit square of its components' absolute values (0 along x, 1
/// along y, 2 against x, 3 against y), which turns back into the direction without trigonometry
#[must_use]
pub fn diamond(d: DVec2) -> f64 {
    let s = d.x.abs() + d.y.abs();

    match (d.y >= 0.0, d.x >= 0.0) {
        (true, true) => d.y / s,
        (true, false) => 1.0 - d.x / s,
        (false, false) => 2.0 - d.y / s,
        (false, true) => 3.0 + d.x / s,
    }
}

/// The direction of the segment of `points` from `i` to `i + 1` (`diamond`), if it has one
fn direction(points: &[DVec2], i: usize) -> Option<f64> {
    let (a, b) = (points.get(i)?, points.get(i + 1)?);
    let d = *b - *a;

    (d.is_finite() && d != DVec2::ZERO).then(|| diamond(d))
}

/// `build` and `build_bent`: the bends written to `bends` if given
fn cut(
    nodes: &[DVec2],
    edges: &[u32],
    lines: Option<&Lines>,
    origin: DVec2,
    mut bends: Option<&mut Vec<[f32; 2]>>,
) -> Pieces {
    let edge_count = edges.len() / 2;
    // Points that are not numbers are left out (and the pieces that reach them)
    let (mut min, mut max) = (DVec2::INFINITY, DVec2::NEG_INFINITY);
    let mut ends = [DVec2::ZERO; 2];

    for e in 0..edge_count {
        for &p in line_of(e, nodes, edges, lines, &mut ends) {
            if p.is_finite() {
                min = min.min(p);
                max = max.max(p);
            }
        }
    }

    let extent = max - min;
    let grid = Grid::over(min, max, (extent.x.max(extent.y) / SQUARES_ACROSS).max(MIN_SQUARE));
    let size = grid.size;
    let finite = |w: &[DVec2]| w[0].is_finite() && w[1].is_finite();
    // Two passes over the edges: the pieces of each square counted, then written straight at their place (no
    // unsorted copy: millions of pieces for a region)
    let f32s = |p: DVec2| [p.x as f32, p.y as f32];
    let bent = bends.is_some();
    let each = |visit: &mut dyn FnMut(u32, Piece, [f32; 2])| {
        let mut ends = [DVec2::ZERO; 2];

        for e in 0..edge_count {
            let points = line_of(e, nodes, edges, lines, &mut ends);
            let total: f64 = points
                .windows(2)
                .filter(|w| finite(w))
                .map(|w| w[0].distance(w[1]))
                .sum();
            let mut along = 0.0;

            for (i, w) in points.windows(2).enumerate().filter(|(_, w)| finite(w)) {
                let length = w[0].distance(w[1]);
                let parts = (length / size).ceil().max(1.0) as usize;
                // Its direction, and those of the segments before and after it that have one (a point repeated has
                // none); none of it for a network
                let (own, before, after) = if bent {
                    let own = direction(points, i).unwrap_or(0.0);

                    (
                        own,
                        (0..i).rev().find_map(|j| direction(points, j)).unwrap_or(own),
                        (i + 1..points.len()).find_map(|j| direction(points, j)).unwrap_or(own),
                    )
                } else {
                    (0.0, 0.0, 0.0)
                };

                for k in 0..parts {
                    let (t0, t1) = (k as f64 / parts as f64, (k + 1) as f64 / parts as f64);
                    let (a, b) = (w[0].lerp(w[1], t0), w[0].lerp(w[1], t1));
                    let fraction = |t: f64| {
                        if total > 0.0 { (along + length * t) / total } else { t }
                    };

                    visit(
                        grid.square((a + b) / 2.0),
                        Piece {
                            from: f32s(a - origin),
                            to: f32s(b - origin),
                            fractions: [fraction(t0) as f32, fraction(t1) as f32],
                            edge: e as u32,
                        },
                        [
                            (if k == 0 { before } else { own }) as f32,
                            (if k + 1 == parts { after } else { own }) as f32,
                        ],
                    );
                }
                along += length;
            }
        }
    };
    let squares = grid.len();
    let mut start = vec![0u32; squares + 1];

    each(&mut |s, _, _| start[s as usize + 1] += 1);
    for s in 0..squares {
        start[s + 1] += start[s];
    }

    let mut fill = start.clone();
    let mut pieces = vec![Piece::default(); start[squares] as usize];

    if let Some(bends) = &mut bends {
        bends.clear();
        bends.resize(pieces.len(), [0.0; 2]);
    }
    each(&mut |s, piece, bend| {
        let at = fill[s as usize] as usize;

        pieces[at] = piece;
        if let Some(bends) = &mut bends {
            bends[at] = bend;
        }
        fill[s as usize] += 1;
    });

    Pieces { grid, start, pieces }
}

/// The parts a bucket of line pieces allows at most over the relief, in order (`by_parts`)
pub const BUCKETS: [u32; 4] = [1, 2, 4, 8];
/// Parts of each piece in relief: a straight piece would cut through the bumps of the ground between its ends
pub const RELIEF_SEGMENTS: u32 = 8;
/// Vertices a bucket of pieces sorted by their parts is drawn past per part it allows (`lines.wgsl`'s
/// `PARTS_STRIDE`)
pub const PARTS_STRIDE: u32 = 32;

/// Stable counting sort of items by square: the order to put them in (item indices) and the first position of each
/// of the `squares` squares (and the end). Items keep their relative order within a square
#[must_use]
pub fn sort_by_square(square_of: &[u32], squares: usize) -> (Vec<u32>, Vec<u32>) {
    let mut start = vec![0u32; squares + 1];

    for &s in square_of {
        start[(s as usize).min(squares.saturating_sub(1)) + 1] += 1;
    }
    for s in 0..squares {
        start[s + 1] += start[s];
    }

    let mut fill = start.clone();
    let mut order = vec![0u32; square_of.len()];

    for (item, &s) in square_of.iter().enumerate() {
        let s = (s as usize).min(squares.saturating_sub(1));

        order[fill[s] as usize] = item as u32;
        fill[s] += 1;
    }

    (order, start)
}

/// Ranges of items (`first..end`) of some squares (in increasing order), merged when consecutive; `start`: first item
/// of each square (and the end). Empty squares and squares out of `start` are skipped
#[must_use]
pub fn ranges(squares: &[u32], start: &[u32]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();

    ranges_into(squares, start, &mut out);

    out
}

/// `ranges` into `out` (cleared first)
pub fn ranges_into(squares: &[u32], start: &[u32], out: &mut Vec<(u32, u32)>) {
    out.clear();

    for &s in squares {
        let (Some(&first), Some(&end)) = (start.get(s as usize), start.get(s as usize + 1)) else {
            continue;
        };

        if first >= end {
            continue;
        }

        match out.last_mut() {
            Some(last) if last.1 == first => last.1 = end,
            _ => out.push((first, end)),
        }
    }
}

/// How items lie, square by square: each square's items in a row (`start`: the first of each square, and the end), or
/// laid out by bucket already (`by_parts`: per bucket, the first of each square and the end)
#[derive(Clone, Copy)]
pub enum Laid<'a> {
    /// Square after square
    BySquare(&'a [u32]),
    /// Bucket after bucket, each bucket's squares in order
    ByBucket(&'a [Vec<u32>; 4]),
}

impl Laid<'_> {
    /// The squares
    fn squares(self) -> usize {
        match self {
            Laid::BySquare(start) => start.len().saturating_sub(1),
            Laid::ByBucket(starts) => starts[0].len().saturating_sub(1),
        }
    }

    /// Each run of items of one square: its first, its end, its square
    fn runs(self) -> impl Iterator<Item = (usize, usize, usize)> {
        let (by_square, by_bucket): (&[u32], &[Vec<u32>]) = match self {
            Laid::BySquare(start) => (start, &[]),
            Laid::ByBucket(starts) => (&[], starts),
        };

        std::iter::once(by_square)
            .chain(by_bucket.iter().map(Vec::as_slice))
            .flat_map(|start| start.windows(2).enumerate())
            .map(|(s, w)| (w[0] as usize, w[1] as usize, s))
    }
}

/// Items (`laid` square by square or by bucket) laid out by the bucket of their parts over the relief
/// (`BUCKETS`; `parts` each item's where it lies, missing: the most), each bucket's squares in order and
/// each square's items in their order: the items, and per bucket the first of each square (and the end), for
/// `ranges_into`. A counting sort: each item's bucket told once, the items placed in a second pass
#[must_use]
pub fn by_parts<T: Copy>(items: &[T], parts: &[u32], laid: Laid) -> (Vec<T>, [Vec<u32>; 4]) {
    let squares = laid.squares();
    let buckets = BUCKETS;
    let bucket = |p: u32| buckets.iter().position(|&b| p <= b).unwrap_or(buckets.len() - 1);
    let mut keys = vec![0u32; items.len()];
    let mut next = vec![0u32; buckets.len() * squares + 1];

    for (first, end, s) in laid.runs() {
        let end = end.min(items.len()).max(first);

        for (k, slot) in (first..end).zip(&mut keys[first..end]) {
            let key = bucket(parts.get(k).copied().unwrap_or(u32::MAX)) * squares + s;

            *slot = key as u32;
            next[key + 1] += 1;
        }
    }
    // The first place of each bucket and square
    let mut sum = 0;

    for at in &mut next {
        sum += *at;
        *at = sum;
    }

    let starts: [Vec<u32>; 4] = std::array::from_fn(|b| next[b * squares..=(b + 1) * squares].to_vec());
    let mut out = items.to_vec();

    for (first, end, _) in laid.runs() {
        let end = end.min(items.len()).max(first);

        for (item, &key) in items[first..end].iter().zip(&keys[first..end]) {
            let at = &mut next[key as usize];

            out[*at as usize] = *item;
            *at += 1;
        }
    }

    (out, starts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_squares_over_a_rectangle_are_those_it_reaches_into() {
        let grid = Grid {
            min: DVec2::new(10.0, 20.0),
            size: 1.0,
            cols: 4,
            rows: 3,
        };

        // Across the second and third columns of the two last rows
        assert_eq!(
            grid.squares_over(DVec2::new(11.5, 21.5), DVec2::new(12.5, 22.5)),
            vec![5, 6, 9, 10]
        );
        // Past its corner: none
        assert!(
            grid.squares_over(DVec2::new(14.5, 20.0), DVec2::new(16.0, 21.0))
                .is_empty()
        );
        // Over all of it and more: every square
        assert_eq!(grid.squares_over(DVec2::splat(0.0), DVec2::splat(100.0)).len(), 12);
    }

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

    /// Paris in Mercator, about
    const PARIS: DVec2 = DVec2::new(0.506_528, 0.344_6);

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
        let o = PARIS;
        // 100 m at 48.85° north, in Mercator units (the equator some 40,075 km)
        let step = 2.495_320_233_639_091_5e-6 / 48.85f64.to_radians().cos();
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
        let nodes = [DVec2::new(0.505_556, 0.351_8), DVec2::new(0.507_5, 0.351_8)];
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

        let grid = Grid::over(DVec2::ZERO, DVec2::new(1.0, 0.5), 0.25);

        assert_eq!((grid.cols, grid.rows, grid.len()), (5, 3, 15));
        assert_eq!(grid.square(DVec2::new(0.3, 0.3)), 6);
        assert_eq!(grid.square(DVec2::new(-1.0, 9.0)), 10);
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
}
