use super::*;

#[test]
fn stops_interpolate_linearly_and_hold_outside() {
    let s = [[10.0, 12.0, 14.0, 16.0], [1.0, 3.0, 3.0, 0.0]];

    assert_eq!(stops(&s, 5.0), 1.0);
    assert_eq!(stops(&s, 11.0), 2.0);
    assert_eq!(stops(&s, 13.0), 3.0);
    assert_eq!(stops(&s, 15.0), 1.5);
    assert_eq!(stops(&s, 20.0), 0.0);

    // Equal zooms: a step, no division by zero
    let step = [[10.0, 10.0, 10.0, 10.0], [0.0, 1.0, 1.0, 1.0]];

    assert_eq!(stops(&step, 9.0), 0.0);
    assert_eq!(stops(&step, 11.0), 1.0);
}

#[test]
fn stops_of_reads_eight_floats() {
    let f = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];

    assert_eq!(stops_of(&f), Some([[1.0, 2.0, 3.0, 4.0], [5.0, 6.0, 7.0, 8.0]]));
    assert_eq!(stops_of(&f[..7]), None);
}

#[test]
fn the_default_style_is_black_and_sizes_one() {
    let s = default_style(2);

    assert_eq!(s.len(), 2 * FLOATS);
    assert_eq!(&s[FLOATS..FLOATS + 8], &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
    // Zooms 0, sizes 1
    assert_eq!(&s[8..16], &[0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0]);
    assert_eq!(&s[16..24], &[0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0]);
}

#[test]
fn layouts_keep_the_texels_their_layer_reads() {
    let mut style = default_style(2);

    for (k, v) in style.iter_mut().enumerate() {
        *v = k as f32;
    }

    // A line: color, width zooms, width values (texels 0, 2, 3 of each feature)
    let line = Layout::LINE.pack(&style);

    assert_eq!(line.len(), 2 * 3 * 4);
    assert_eq!(&line[..4], &[0.0, 1.0, 2.0, 3.0]);
    assert_eq!(&line[4..12], &[8.0, 9.0, 10.0, 11.0, 12.0, 13.0, 14.0, 15.0]);
    assert_eq!(line[12], 32.0);

    // A circle: its second color last; a fill: its color only
    let circle = Layout::CIRCLE.pack(&style);

    assert_eq!(circle.len(), 2 * 6 * 4);
    assert_eq!(&circle[20..24], &[4.0, 5.0, 6.0, 7.0]);
    assert_eq!(Layout::FILL.pack(&style), [0.0, 1.0, 2.0, 3.0, 32.0, 33.0, 34.0, 35.0]);
    assert_eq!(
        &Layout::EXTRUSION.pack(&style)[12..20],
        &[16.0, 17.0, 18.0, 19.0, 20.0, 21.0, 22.0, 23.0]
    );
    // A vector tile's feature: a circle's, its zoom range before its second color
    let vector = Layout::VECTOR.pack(&style);

    assert_eq!(vector.len(), 2 * 7 * 4);
    assert_eq!(&vector[20..28], &[24.0, 25.0, 26.0, 27.0, 4.0, 5.0, 6.0, 7.0]);
}

#[test]
fn layers_show_in_their_zoom_range() {
    let style = LayerStyle {
        min_zoom: 10.0,
        max_zoom: 14.0,
        ..LayerStyle::default()
    };

    assert!(!style.shows(9.99) && style.shows(10.0) && style.shows(13.9) && !style.shows(14.0));
    assert!(
        !LayerStyle {
            visible: false,
            ..LayerStyle::default()
        }
        .shows(12.0)
    );
}

#[test]
fn translucent_colors_are_noticed() {
    let mut style = default_style(3);

    assert!(!style_translucent(&style, 3));
    // The second color (a stroke, a vector tile's color at its last zoom) counts apart
    style[FLOATS + 7] = 0.5;
    assert!(!style_translucent(&style, 3));
    assert!(style_translucent(&style, 7));
    style[2 * FLOATS + 3] = 0.99;
    assert!(style_translucent(&style, 3));

    let mut ramp = vec![255u8; RAMP_TEXELS * 4];

    assert!(!ramp_translucent(&ramp));
    ramp[RAMP_TEXELS * 4 - 1] = 128;
    assert!(ramp_translucent(&ramp));

    let opaque = LayerStyle::default();

    assert!(!opaque.translucent());

    let fading = LayerStyle {
        opacity: [[10.0, 12.0, 12.0, 12.0], [0.0, 1.0, 1.0, 1.0]],
        ..opaque
    };

    assert!(fading.translucent());
}

#[test]
fn values_not_numbers_keep_the_features_color() {
    assert_eq!(
        clean_values(&[1.0, f32::NAN, 1e30, -2.0]),
        [1.0, NO_VALUE, NO_VALUE, -2.0]
    );
}
