use super::*;

#[test]
fn curved_texts_read_their_lines_and_glyphs() {
    let mut style = [0f32; LABEL_FLOATS];

    style[9] = (flag::TEXT | flag::TEXT_ALONG | flag::TEXT_CURVED) as f32;

    let glyph = |label: f32, x: f32| [label, x, -5.0, 8.0, 10.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0];
    let quads = [glyph(0.0, -8.0), glyph(0.0, 0.0), glyph(1.0, 0.0)].concat();
    // The first label on a line of three points, its anchor the second; the second with none (0, 0)
    let paths = [3.0, 1.0, 0.1, 0.5, 0.5, 0.5, 0.9, 0.5, 0.0, 0.0];
    let built = build(
        &[0.5, 0.5, 0.6, 0.6],
        &[0.0; 8],
        &[style, style].concat(),
        &quads,
        &paths,
    );
    let [a, b] = &built.labels[..] else { panic!() };

    assert_eq!((a.path.len(), a.path_anchor), (3, 1));
    // Their slots in the glyph table, in their quads' angles
    assert_eq!(a.glyphs.iter().map(|g| g.0).collect::<Vec<_>>(), [0, 1]);
    assert_eq!((built.curved, built.quads[1].angle), (2, 1.0));
    assert_eq!(a.glyphs[0].1, [-8.0, -5.0, 8.0, 10.0]);
    // No line: not curved, no glyphs of its own
    assert!(b.path.is_empty() && b.flags & flag::TEXT_CURVED == 0 && b.glyphs.is_empty());
    // A line cut short, or its anchor past its points: none
    assert_eq!(
        build(&[0.5, 0.5], &[0.0; 4], &style, &quads, &[3.0, 1.0, 0.1, 0.5]).labels[0].path,
        []
    );
    assert_eq!(
        build(&[0.5, 0.5], &[0.0; 4], &style, &quads, &[2.0, 5.0, 0.1, 0.5, 0.2, 0.5]).labels[0].path,
        []
    );
    // A count past any array: none, and the labels after it none either
    let huge = build(
        &[0.5, 0.5, 0.6, 0.6],
        &[0.0; 8],
        &[style, style].concat(),
        &quads,
        &[1e300, 0.0, 0.1],
    );

    assert!(huge.labels.iter().all(|l| l.path.is_empty()));
}

#[test]
fn labels_read_their_icons() {
    let mut style = [0f32; LABEL_FLOATS];

    style[9] = (flag::TEXT | flag::ICON | flag::ICON_ALONG) as f32;
    style[20..24].copy_from_slice(&[-6.0, -6.0, 6.0, 6.0]);
    style[24..28].copy_from_slice(&[0.2, 0.4, 0.6, 0.5]);
    style[28..36].copy_from_slice(&[0.0, 10.0, 20.0, 30.0, 1.0, 1.0, 2.0, 2.0]);

    let mut quad = [0f32; QUAD_FLOATS];

    quad[9] = -2.0;
    quad[10] = 1.5;

    let built = build(&[0.5, 0.5], &[0.0; 4], &style, &quad, &[]);
    let label = &built.labels[0];

    assert_eq!(label.flags, flag::TEXT | flag::ICON | flag::ICON_ALONG);
    assert_eq!(label.icon, [-6.0, -6.0, 6.0, 6.0]);
    assert_eq!(label.icon_size, [[0.0, 10.0, 20.0, 30.0], [1.0, 1.0, 2.0, 2.0]]);
    // The icon color in the fifth texel of the label
    assert_eq!(&built.table[16..20], &[0.2, 0.4, 0.6, 0.5]);
    // Its height over the ground beside its offset, and in the label
    style[36] = 12.5;
    assert_eq!(build(&[0.5, 0.5], &[0.0; 4], &style, &[], &[]).table[2], 12.5);
    assert!((build(&[0.5, 0.5], &[0.0; 4], &style, &[], &[]).labels[0].height - 12.5).abs() < 1e-9);
    assert_eq!((built.quads[0].scale, built.quads[0].angle), (-2.0, 1.5));
    // Flags that are not a number, or negative: none
    style[9] = f32::NAN;
    assert_eq!(build(&[0.5, 0.5], &[0.0; 4], &style, &[], &[]).labels[0].flags, 0);
    style[9] = -3.0;
    assert_eq!(build(&[0.5, 0.5], &[0.0; 4], &style, &[], &[]).labels[0].flags, 0);
}

#[test]
fn malformed_labels_do_not_panic() {
    let style = [1.0f32; LABEL_FLOATS];
    // Two anchors (one not a number), one box, two styles: one label
    let built = build(
        &[0.5, 0.5, f64::NAN, 0.2],
        &[0.0, 0.0, 10.0, 5.0, 1.0],
        &[style, style].concat(),
        &[],
        &[],
    );

    assert_eq!(built.labels.len(), 1);
    assert_eq!(built.table.len(), TEXELS * 4);
    assert!(built.origin.is_finite());

    // Quads of no label (past it, negative, not a number: 0 as usize, the first) and a partial one
    let mut quads = vec![0f32; QUAD_FLOATS * 4 + 3];

    quads[QUAD_FLOATS] = 1.0;
    quads[QUAD_FLOATS * 2] = -5.0;
    quads[QUAD_FLOATS * 3] = f32::NAN;

    let built = build(&[0.5, 0.5], &[0.0; 4], &style, &quads, &[]);

    assert_eq!(built.quads.len(), 3);
    assert!(built.quads.iter().all(|q| q.label == 0));

    let none = build(&[], &[], &[], &quads, &[]);

    assert!(none.labels.is_empty() && none.quads.is_empty());
}
