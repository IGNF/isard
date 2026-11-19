/// A piece told by its first coordinate
fn piece_at(x: f32) -> TilePiece {
    TilePiece {
        piece: crate::mesh::pieces::Piece {
            from: [x, 0.0],
            to: [x, 1.0],
            fractions: [0.0, 1.0],
            edge: 0,
        },
        bends: [0.0; 2],
    }
}

#[test]
fn each_sublayers_pieces_are_laid_out_by_bucket_in_their_order() {
    let pieces: Vec<TilePiece> = (0..7).map(|i| piece_at(i as f32)).collect();
    // Sublayer 0: pieces 0 to 3; sublayer 1: 4 to 6
    let parts = [1, 5, 1, 2, 3, 1, 8];
    let (out, buckets) = sorted_by_parts(&pieces, &parts, &[(0, 4), (4, 7)]);
    let order: Vec<f32> = out.iter().map(|p| p.piece.from[0]).collect();

    assert_eq!(order, vec![0.0, 2.0, 3.0, 1.0, 5.0, 4.0, 6.0]);
    assert_eq!(buckets[0], [(0, 2), (2, 1), (3, 0), (3, 1)]);
    assert_eq!(buckets[1], [(4, 1), (5, 0), (5, 1), (6, 1)]);
}

use super::*;
use crate::city::extrusion;

#[test]
fn malformed_lines_do_not_panic() {
    let points = [0.5, 0.5, 0.5001, 0.5, 0.5001, 0.5001, f64::INFINITY, 0.5];

    for (start, feature) in [
        (&[][..], &[][..]),
        (&[], &[1, 2]),
        (&[0], &[0]),
        (&[0, 3], &[]),
        (&[0, u32::MAX], &[0]),
        (&[u32::MAX, 0, 3], &[0, 1]),
        (&[3, 1, 4], &[0, 1]),
    ] {
        // With heights too: malformed starts read none past the points
        let (built, table, origin, heights) = line_layer(
            &Polylines {
                points: &points,
                start,
                feature,
            },
            &[1.0, 2.0, 3.0],
        );

        assert_eq!(heights.map(|h| h.len()), Some(built.pieces.len()), "{start:?}");
        let lines = start.len().saturating_sub(1).min(feature.len());

        assert_eq!(table.len(), lines * 2, "{start:?}");
        assert!(origin.is_finite());
        assert!(
            built
                .pieces
                .iter()
                .all(|q| q.from.iter().chain(&q.to).all(|v| v.is_finite()))
        );
        assert_eq!(built.start.len(), built.grid.len() + 1);
    }

    // A good line: its pieces, its feature and length
    let (built, table, _, heights) = line_layer(
        &Polylines {
            points: &points,
            start: &[0, 3],
            feature: &[7],
        },
        &[],
    );

    // No heights: on the ground
    assert!(heights.is_none());

    assert_ne!(built.pieces.len(), 0);
    assert_eq!(table[0], 7.0);
    assert!((f64::from(table[1]) - 0.0002).abs() < 1e-9);
}

#[test]
fn pieces_take_the_heights_of_their_lines_along_them() {
    // A line from a roof at 60 m down to the street at 0, then along it at 0, cut by the grid into pieces: each
    // piece's ends at the height of the line where they lie
    let points = [0.5, 0.33, 0.5001, 0.33, 0.5002, 0.33];
    let geometry = Polylines {
        points: &points,
        start: &[0, 3],
        feature: &[0],
    };
    let mercator = super::points(&points);
    let (built, _) = build_lines(&geometry, &mercator, DVec2::new(0.5001, 0.33));
    let heights = piece_heights(&geometry, &mercator, &built.pieces, &[60.0, 0.0, 0.0]);

    assert_eq!(heights.len(), built.pieces.len());
    for (p, [h0, h1]) in built.pieces.iter().zip(&heights) {
        let expected = |f: f32| if f < 0.5 { 60.0 * (1.0 - 2.0 * f) } else { 0.0 };

        assert!(
            (h0 - expected(p.fractions[0])).abs() < 1e-3,
            "{h0} at {}",
            p.fractions[0]
        );
        assert!(
            (h1 - expected(p.fractions[1])).abs() < 1e-3,
            "{h1} at {}",
            p.fractions[1]
        );
    }
    // Heights missing: 0
    assert!(
        piece_heights(&geometry, &mercator, &built.pieces, &[])
            .iter()
            .all(|h| *h == [0.0, 0.0])
    );
}

#[test]
fn parts_are_clamped_and_never_run_backwards() {
    assert_eq!(parts(&[0, 2, 5], 5), vec![0..2, 2..5]);
    // Past the items, backwards, empty: clamped
    assert_eq!(parts(&[0, 9, 3, 3], 4), vec![0..4, 4..4, 4..4]);
    assert_eq!(parts(&[], 3), Vec::<Range<usize>>::new());
    assert_eq!(parts(&[0], 3), Vec::<Range<usize>>::new());
}

#[test]
fn lines_are_built_sublayer_by_sublayer() {
    // Two sublayers: one line, then two
    let points = [0.5, 0.5, 0.5001, 0.5, 0.5, 0.5, 0.5, 0.5001, 0.5, 0.5, 0.5001, 0.5001];
    let geometry = TileLines {
        lines: Polylines {
            points: &points,
            start: &[0, 2, 4, 6],
            feature: &[0, 1, 2],
        },
        start: &[0, 1, 3],
    };
    let (all, table, ranges) = line_mesh(&geometry, DVec2::splat(0.5));

    assert_eq!(table.len(), 6);
    assert_eq!(&table[..1], &[0.0]);
    assert_eq!((table[2], table[4]), (1.0, 2.0));
    assert_eq!(ranges.len(), 2);
    assert_eq!(ranges[0].0, 0);
    assert_eq!(ranges[0].1, ranges[1].0);
    assert_eq!(ranges[1].1 as usize, all.len());
    // The pieces of the second sublayer point at its lines, after the first one's
    for p in &all[ranges[0].0 as usize..ranges[0].1 as usize] {
        assert_eq!(p.piece.edge, 0);
    }
    for p in &all[ranges[1].0 as usize..ranges[1].1 as usize] {
        assert!(p.piece.edge == 1 || p.piece.edge == 2, "{}", p.piece.edge);
    }
}

#[test]
fn malformed_tile_lines_do_not_panic() {
    let points = [0.5, 0.5, 0.6, 0.5];

    for (start, feature, sublayers) in [
        (&[][..], &[][..], &[][..]),
        (&[0, 2], &[0], &[0, 5]),
        (&[0, u32::MAX], &[0], &[0, 1]),
        (&[0, 2], &[], &[0, 1]),
    ] {
        let geometry = TileLines {
            lines: Polylines {
                points: &points,
                start,
                feature,
            },
            start: sublayers,
        };
        let (_, table, ranges) = line_mesh(&geometry, DVec2::splat(0.5));

        assert_eq!(ranges.len(), sublayers.len().saturating_sub(1));
        assert!(table.len() <= 2);
    }
}

#[test]
fn a_tile_is_tessellated_sublayer_by_sublayer_with_the_features_of_its_polygons() {
    // Two sublayers of one square each, features 7 and 9; one line in the second
    let square = |x: f64| {
        [
            DVec2::new(x, 0.5),
            DVec2::new(x + 0.001, 0.5),
            DVec2::new(x + 0.001, 0.501),
            DVec2::new(x, 0.501),
        ]
    };
    let polygon_points: Vec<DVec2> = square(0.5).into_iter().chain(square(0.502)).collect();
    let fills = TileFills {
        polygons: Polygons {
            points: &polygon_points,
            ring_start: &[0, 4, 8],
            polygon_start: &[0, 1, 2],
        },
        feature: &[7, 9],
        start: &[0, 1, 2],
        raised: &[],
        tile: None,
        roofs: extrusion::Roofs::default(),
    };
    let line_points = [0.5, 0.5, 0.503, 0.501];
    let lines = TileLines {
        lines: Polylines {
            points: &line_points,
            start: &[0, 2],
            feature: &[3],
        },
        start: &[0, 0, 1],
    };
    let flat = tessellate(&fills, &lines, false);
    let prism = tessellate(&fills, &lines, true);

    assert_eq!(flat.fill_ranges.len(), 2);
    // Flat: the top caps only; two triangles a square
    assert!(
        flat.fill_ranges
            .iter()
            .all(|[top, rest]| top.1 - top.0 == 6 && rest.0 == rest.1)
    );
    assert_eq!(flat.indices.len(), 12);
    // The vertices carry the features
    let features: Vec<u32> = flat.vertices.iter().map(|v| v.feature).collect();

    assert!(features.contains(&7) && features.contains(&9));
    assert!(features.iter().all(|f| *f == 7 || *f == 9));
    // With the prisms: more after each top cap, the same top caps
    assert!(prism.fill_ranges.iter().all(|[_, rest]| rest.1 > rest.0));
    assert_eq!(prism.fill_ranges[0][0].1 - prism.fill_ranges[0][0].0, 6);
    // The line in the second sublayer, around the center of everything
    assert_eq!(flat.line_ranges[0].0, flat.line_ranges[0].1);
    assert!(flat.line_ranges[1].1 > flat.line_ranges[1].0);
    assert_eq!(
        flat.line_table,
        vec![3.0, (DVec2::new(0.503, 0.501) - DVec2::splat(0.5)).length() as f32]
    );
    assert_eq!(flat.min, DVec2::new(0.5, 0.5));
    assert_eq!(flat.max, DVec2::new(0.503, 0.501));
    assert!((flat.origin() - DVec2::new(0.5015, 0.5005)).length() < 1e-12);
}

#[test]
fn a_raised_sublayer_is_extruded_into_blocks_not_filled() {
    let square = |x: f64| {
        [
            DVec2::new(x, 0.5),
            DVec2::new(x + 0.001, 0.5),
            DVec2::new(x + 0.001, 0.501),
            DVec2::new(x, 0.501),
        ]
    };
    let points: Vec<DVec2> = square(0.5).into_iter().chain(square(0.502)).collect();
    let fills = TileFills {
        polygons: Polygons {
            points: &points,
            ring_start: &[0, 4, 8],
            polygon_start: &[0, 1, 2],
        },
        feature: &[7, 9],
        start: &[0, 1, 2],
        raised: &[0, 1],
        tile: None,
        roofs: extrusion::Roofs::default(),
    };
    let lines = TileLines {
        lines: Polylines {
            points: &[],
            start: &[],
            feature: &[],
        },
        start: &[0, 0, 0],
    };
    let mesh = tessellate(&fills, &lines, false);

    // The first sublayer filled (two triangles), the second not
    assert_eq!(mesh.fill_ranges[0][0].1 - mesh.fill_ranges[0][0].0, 6);
    assert_eq!(mesh.fill_ranges[1][0].0, mesh.fill_ranges[1][0].1);
    // The second raised: a roof (two triangles) and four walls (two each), all of feature 9
    assert_eq!(mesh.block_ranges[0].0, mesh.block_ranges[0].1);
    assert_eq!(mesh.block_ranges[1].1 - mesh.block_ranges[1].0, (2 + 4 * 2) * 3);
    assert!(mesh.blocks.iter().all(|b| b.feature == 9));
    // Around the center of the extent, as the line pieces
    let c = mesh.origin();

    assert!(
        mesh.blocks
            .iter()
            .all(|b| (f64::from(b.offset[0]) + c.x - 0.5021).abs() < 0.001)
    );
}

#[test]
fn raised_sublayers_follow_one_another_in_the_same_arrays() {
    let square = |x: f64| {
        [
            DVec2::new(x, 0.5),
            DVec2::new(x + 0.001, 0.5),
            DVec2::new(x + 0.001, 0.501),
            DVec2::new(x, 0.501),
        ]
    };
    let points: Vec<DVec2> = [0.5, 0.502, 0.504].into_iter().flat_map(square).collect();
    let fills = TileFills {
        polygons: Polygons {
            points: &points,
            ring_start: &[0, 4, 8, 12],
            polygon_start: &[0, 1, 2, 3],
        },
        feature: &[7, 9, 11],
        start: &[0, 1, 3],
        raised: &[1, 1],
        tile: None,
        roofs: extrusion::Roofs::default(),
    };
    let lines = TileLines {
        lines: Polylines {
            points: &[],
            start: &[],
            feature: &[],
        },
        start: &[0, 0, 0],
    };
    let mesh = tessellate(&fills, &lines, false);
    // A block: a roof (two triangles) and four walls (two each)
    let block = (2 + 4 * 2) * 3;

    assert_eq!(mesh.block_ranges, vec![(0, block), (block, 3 * block)]);
    // Each block's indices among its own vertices, each vertex with its polygon's feature
    let features = |range: (u32, u32)| {
        let mut f: Vec<u32> = mesh.block_indices[range.0 as usize..range.1 as usize]
            .iter()
            .map(|&i| mesh.blocks[i as usize].feature)
            .collect();

        f.dedup();
        f
    };

    assert_eq!(features((0, block)), vec![7]);
    assert_eq!(features((block, 2 * block)), vec![9]);
    assert_eq!(features((2 * block, 3 * block)), vec![11]);
    assert!(mesh.block_indices.iter().all(|&i| (i as usize) < mesh.blocks.len()));
}
