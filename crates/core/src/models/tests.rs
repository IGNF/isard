use super::*;

fn instance(heading: f64, pitch: f64, roll: f64, scale: f64) -> Instance {
    Instance {
        lon: 2.424_573,
        lat: 48.845_726,
        altitude: 0.0,
        heading,
        pitch,
        roll,
        scale,
    }
}

/// glTF axes as the decoder leaves them (y up turned to z up: +Z front to -y, +Y up to +z, +X left stays +x)
const FRONT: DVec3 = DVec3::NEG_Y;
const UP: DVec3 = DVec3::Z;
const LEFT: DVec3 = DVec3::X;

fn close(a: DVec3, b: DVec3) -> bool {
    (a - b).length() < 1e-9
}

#[test]
fn the_front_faces_the_heading() {
    // Heading 0: front north, up up, left west; 90: front east, left north
    let m = instance(0.0, 0.0, 0.0, 1.0).matrix(DVec3::ZERO);

    assert!(close(m.transform_vector3(FRONT), DVec3::Y));
    assert!(close(m.transform_vector3(UP), DVec3::Z));
    assert!(close(m.transform_vector3(LEFT), DVec3::NEG_X));

    let m = instance(90.0, 0.0, 0.0, 1.0).matrix(DVec3::ZERO);

    assert!(close(m.transform_vector3(FRONT), DVec3::X));
    assert!(close(m.transform_vector3(LEFT), DVec3::Y));

    // Pitch 90 points the nose up; roll 90 lays the right side down (up to the east when facing north)
    let m = instance(0.0, 90.0, 0.0, 1.0).matrix(DVec3::ZERO);

    assert!(close(m.transform_vector3(FRONT), DVec3::Z));

    let m = instance(0.0, 0.0, 90.0, 1.0).matrix(DVec3::ZERO);

    assert!(close(m.transform_vector3(UP), DVec3::X));
}

#[test]
fn the_footprint_spans_the_instances_and_their_reach() {
    // At the equator on a body of 1000 m, 10 m at scale 2 is 0.02 of the world each side
    let at = |lon: f64, scale: f64| Instance {
        lat: 0.0,
        lon,
        ..instance(0.0, 0.0, 0.0, scale)
    };
    let (min, max) = footprint(&[at(0.0, 2.0), at(90.0, 1.0)], 10.0, 1000.0);

    assert!((min.x - 0.48).abs() < 1e-12 && (max.x - 0.76).abs() < 1e-12);
    assert!((min.y - 0.48).abs() < 1e-12 && (max.y - 0.52).abs() < 1e-12);
    assert_eq!(footprint(&[], 10.0, 1000.0), (DVec2::splat(0.5), DVec2::splat(0.5)));
}

#[test]
fn the_anchor_and_the_scale_put_the_model_s_origin_at_the_position() {
    // Decoded positions are relative to the anchor: the model's origin is at -anchor, where the instance stands
    let anchor = DVec3::new(1.0, -2.0, 3.0);
    let m = instance(30.0, 10.0, -5.0, 2.5).matrix(anchor);

    assert!(close(m.transform_point3(-anchor), DVec3::ZERO));

    // A point 1 m above the origin: 2.5 m up, whatever the heading (pitch and roll off)
    let m = instance(123.0, 0.0, 0.0, 2.5).matrix(anchor);

    assert!(close(m.transform_point3(-anchor + UP), DVec3::new(0.0, 0.0, 2.5)));
}

#[test]
fn instances_are_handed_over_from_their_origin_with_the_ground_under_them() {
    let instances = Instance::parse(&[
        2.424_573,
        48.845_726,
        10.0,
        0.0,
        0.0,
        0.0,
        1.0,
        // Not a number: left out, its index kept
        f64::NAN,
        48.0,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
        2.425,
        48.846,
        0.0,
        45.0,
        0.0,
        0.0,
        3.0,
    ]);
    let origin = origin_of(&instances);
    // The relief 100 m high everywhere
    let data = instance_data(&instances, DVec3::ZERO, origin, |_| Some(100.0));
    let floats = INSTANCE_FLOATS;

    assert_eq!(data.len(), 3 * floats);
    // The origin halfway between the two instances standing; the first 110 m up, its offset from it small
    let (a, b) = (mercator(2.424_573, 48.845_726), mercator(2.425, 48.846));

    assert!((origin - (a + b) / 2.0).length() < 1e-12);
    assert!((f64::from(data[0]) - (a.x - origin.x)).abs() < 1e-12);
    // Its offset's low part (exact with the high one), its latitude's cosine and sine
    assert!((f64::from(data[0]) + f64::from(data[15]) - (a.x - origin.x)).abs() < 1e-15);
    assert!((f64::from(data[17]) - 48.845_726f64.to_radians().cos()).abs() < 1e-7);
    assert!((f64::from(data[18]) - 48.845_726f64.to_radians().sin()).abs() < 1e-7);
    assert!((data[2] - 110.0).abs() < 1e-4);
    // The second all zeros (drawn as nothing)
    assert!(data[floats..2 * floats].iter().all(|&v| v == 0.0));
    // The third's model matrix: 3 m to a metre, turned by its heading
    let column = DVec3::new(
        f64::from(data[2 * floats + 3]),
        f64::from(data[2 * floats + 4]),
        f64::from(data[2 * floats + 5]),
    );

    assert!((column.length() - 3.0).abs() < 1e-6);
    // None standing: the center of the world
    assert_eq!(origin_of(&instances[1..2]), DVec2::splat(0.5));
}

fn standing(lon: f64, lat: f64) -> Instance {
    Instance {
        lon,
        lat,
        ..instance(0.0, 0.0, 0.0, 1.0)
    }
}

fn camera_view(lon: f64, lat: f64, zoom: f64) -> View {
    let mut camera = crate::view::camera::Camera::new(lon, lat, zoom);

    camera.width = 800.0;
    camera.height = 600.0;
    camera.pitch = 50.0;

    camera.view()
}

#[test]
fn instances_off_screen_are_left_out() {
    let view = camera_view(2.424_573, 48.845_726, 17.0);
    // At the center, a kilometre east (off screen at zoom 17), and behind the camera
    let instances = [
        standing(2.424_573, 48.845_726),
        standing(2.438, 48.845_726),
        standing(2.424_573, 48.83),
    ];

    assert_eq!(visible(&instances, &|_| 0.0, 10.0, (&view, 300.0)), vec![0]);
}

#[test]
fn a_model_reaching_into_the_view_is_kept() {
    let view = camera_view(2.424_573, 48.845_726, 17.0);
    // 600 m east of the center: out with a 10 m model, in with a 1 km one (or a 10 m one scaled 100 times)
    let east = standing(2.4328, 48.845_726);

    assert_eq!(visible(&[east], &|_| 0.0, 10.0, (&view, 300.0)), Vec::<u32>::new());
    assert_eq!(visible(&[east], &|_| 0.0, 1000.0, (&view, 300.0)), vec![0]);
    assert_eq!(
        visible(&[Instance { scale: 100.0, ..east }], &|_| 0.0, 10.0, (&view, 300.0)),
        vec![0]
    );
}

#[test]
fn a_model_lost_in_the_distance_is_left_out() {
    // At the center, zoomed out to 9 (some 300 m a pixel): a 10 m tree under a pixel, a 1 km one kept
    let view = camera_view(2.424_573, 48.845_726, 9.0);
    let tree = standing(2.424_573, 48.845_726);

    assert_eq!(visible(&[tree], &|_| 0.0, 10.0, (&view, 300.0)), Vec::<u32>::new());
    assert_eq!(visible(&[tree], &|_| 0.0, 1000.0, (&view, 300.0)), vec![0]);
    // Close by, at zoom 17, the 10 m tree is kept
    let near = camera_view(2.424_573, 48.845_726, 17.0);

    assert_eq!(visible(&[tree], &|_| 0.0, 10.0, (&near, 300.0)), vec![0]);
}
