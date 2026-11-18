use super::*;

fn translated(translate: [f32; 2], translate_viewport: bool) -> Sublayer {
    Sublayer {
        kind: Kind::Fill,
        dash: [0.0; 4],
        cap: 0,
        join: 0,
        miter_limit: 2.0,
        lit: false,
        translate,
        translate_viewport,
        patterned: false,
        style: LayerStyle::default(),
    }
}

#[test]
fn the_picking_undoes_a_translation_where_it_was_drawn() {
    let m = DVec2::new(0.5, 0.5);
    // 512 CSS pixels at zoom 0: the whole world
    let close = |a: DVec2, b: DVec2| (a - b).length() < 1e-12;

    // Anchored to the map: east by 128 pixels, whatever the bearing
    let map = translated([128.0, 0.0], false);

    assert!(close(map.untranslated(m, 0.0, 90.0), DVec2::new(0.25, 0.5)));
    // Anchored to the viewport: right on the screen, south once the camera looks east (bearing 90)
    let viewport = translated([128.0, 0.0], true);

    assert!(close(viewport.untranslated(m, 0.0, 0.0), DVec2::new(0.25, 0.5)));
    assert!(close(viewport.untranslated(m, 0.0, 90.0), DVec2::new(0.5, 0.25)));
    // Half as far in Mercator one zoom in
    assert!(close(map.untranslated(m, 1.0, 0.0), DVec2::new(0.375, 0.5)));
}

#[test]
fn sublayers_read_the_pages_arrays_whatever_their_lengths() {
    let sublayers = Sublayer::parse(&SublayerArrays {
        kinds: &[1, 3],
        zooms: &[5.0, f64::NAN],
        visible: &[1, 0],
        dashes: &[2.0, -1.0, f32::NAN, 0.0],
        opacities: &[],
        caps: &[7],
        lit: &[1],
        joins: &[1.0, f32::NAN],
        translates: &[3.0, 4.0, 1.0],
        patterned: &[],
    });
    let [line, circle] = &sublayers[..] else { panic!() };

    assert_eq!((line.kind, circle.kind), (Kind::Line, Kind::Circle));
    assert_eq!((line.style.min_zoom, line.style.max_zoom), (5.0, 24.0));
    assert_eq!(line.dash, [2.0, 0.0, 0.0, 0.0]);
    assert_eq!((line.cap, line.join, line.miter_limit), (2, 1, 2.0));
    assert!(line.lit && line.translate_viewport);
    assert_eq!((line.translate, circle.translate), ([3.0, 4.0], [0.0, 0.0]));
    assert!(!circle.style.visible && circle.cap == 1);
}

#[test]
fn prisms_hold_the_ground_of_their_tile_and_no_more() {
    let radius = crate::body::geodesy::Body::EARTH.radius;
    let whole = (-3250.0, 9400.0);
    // A tile of level 14 over Paris: 30 to 130 m
    let (bottom, top) = prism_heights((30.0, 130.0), 1.0, 1.0 / 16384.0, radius, whole);

    assert!(bottom < 30.0 && bottom > -200.0, "{bottom}");
    assert!(top > 130.0 && top < 150.0, "{top}");
    // Exaggerated as the ground is
    let (b2, t2) = prism_heights((30.0, 130.0), 2.0, 1.0 / 16384.0, radius, whole);

    assert!(b2 < 60.0 && t2 > 260.0);
    // A tile of level 3: the ground's chords sag past the body's whole range, held to it; the fills' chords cut at
    // `shapes::SQUARE` sag some 4 km
    let (b3, t3) = prism_heights((0.0, 100.0), 1.0, 1.0 / 8.0, radius, whole);

    assert_eq!(b3, -3250.0);
    assert!(t3 > 3000.0 && t3 < 5000.0, "{t3}");
}

#[test]
fn each_sublayer_has_its_features() {
    // Sublayer 0: two features, 1: none, 2: three
    assert_eq!(feature_ranges(&[0, 0, 2, 2, 2]), [(0, 2), (0, 0), (2, 5)]);
    assert_eq!(feature_ranges(&[]), []);
    assert_eq!(clamp_range((5, 9), 7), (5, 7));
    assert_eq!(clamp_range((9, 3), 7), (7, 7));
}
