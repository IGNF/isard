use super::*;

#[test]
fn styles_read_25_floats() {
    let mut f: Vec<f32> = (0..25).map(|i| i as f32).collect();
    let s = NetworkStyle::from_floats(&f).unwrap();

    assert_eq!(s.width, [[0.0, 1.0, 2.0, 3.0], [4.0, 5.0, 6.0, 7.0]]);
    assert_eq!(s.halo[1], [12.0, 13.0, 14.0, 15.0]);
    assert_eq!((s.max, s.contour, s.opacity, s.halo_opacity), (16.0, 17.0, 18.0, 19.0));
    assert_eq!(s.unreached, [20.0, 21.0, 22.0, 23.0]);
    assert_eq!(s.fade.to_bits(), 24f32.to_bits());
    f.pop();
    assert!(NetworkStyle::from_floats(&f).is_none());
}

#[test]
fn edges_are_checked_before_any_upload() {
    assert!(check_edges(&[0, 1, 1, 2], 3).is_ok());
    assert!(check_edges(&[0, 1, 2], 3).is_err());
    assert!(check_edges(&[0, 3], 3).is_err());
    // An odd count past a full row of the texture (it used to panic)
    assert!(check_edges(&vec![0; 2 * 4096 + 1], 1).is_err());
}

#[test]
fn costs_not_numbers_are_closed() {
    let c = clamp_costs(&[1.0, f32::NAN, f32::INFINITY, 2.0, 9.0], 2);

    assert_eq!(c, vec![1.0, CLOSED, CLOSED, 2.0]);
    assert_eq!(scales(Some(&[2.0]), 3), vec![2.0, 1.0, 1.0]);
    assert_eq!(scales(None, 0), vec![1.0]);
}

#[test]
fn the_default_ramp_runs_green_to_red() {
    let r = default_ramp();

    assert_eq!(r.len(), 1024);
    assert_eq!(&r[..4], &[0, 168, 107, 255]);
    assert_eq!(&r[1020..], &[232, 56, 79, 255]);
}

#[test]
fn simplified_lines_keep_their_ends_and_their_corners() {
    let line: Vec<DVec2> = [(0.0, 0.0), (1.0, 0.001), (2.0, 0.0), (2.0, 2.0)]
        .iter()
        .map(|&(x, y)| DVec2::new(x, y))
        .collect();

    assert_eq!(simplify(&line, 0.01), vec![line[0], line[2], line[3]]);
    assert_eq!(simplify(&line, 0.0001), line);
    assert_eq!(simplify(&line[..2], 1.0), line[..2]);
}

#[test]
fn levels_simplify_winding_lines_only() {
    // One edge along a fine zigzag: thousands of points a few millimetres off its line
    let n = 2000;
    let points: Vec<DVec2> = (0..n)
        .map(|i| DVec2::new(0.5 + i as f64 * 1e-9, 0.5 + if i % 2 == 0 { 0.0 } else { 1e-11 }))
        .collect();
    let nodes = [points[0], points[n - 1]];
    let start = [0, n as u32];
    let lines = Lines {
        start: &start,
        points: &points,
    };
    let all = levels(&nodes, &[0, 1], Some(&lines), DVec2::splat(0.5));

    assert_eq!(
        all.len(),
        2,
        "the coarser levels save nothing over the first simplified one"
    );
    assert_eq!(all[0].pieces.pieces.len(), n - 1);
    assert!(all[1].pieces.pieces.len() < 10);
    assert_eq!(
        (level_at(&all, 15.0), level_at(&all, 13.0), level_at(&all, 5.0)),
        (0, 1, 1)
    );
    // Straight edges: one level
    assert_eq!(levels(&nodes, &[0, 1], None, DVec2::ZERO).len(), 1);
}
