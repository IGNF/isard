use super::*;

/// Two nodes, the child one metre up its parent; one clip turning the parent a quarter about z a second, for two
fn turning() -> Rig {
    let mut b = Builder::default();
    let parent = b.node(0, None, (Vec3::ZERO, Quat::IDENTITY, Vec3::ONE));
    let child = b.node(1, Some(parent), (Vec3::Y, Quat::IDENTITY, Vec3::ONE));

    b.binding(child, &DMat4::from_translation(glam::DVec3::Y), None);

    let turn = |k: f32| Quat::from_rotation_z(k * std::f32::consts::FRAC_PI_2).to_array();
    let channel = channel(
        "rotation",
        "LINEAR",
        vec![0.0, 1.0, 2.0],
        [turn(0.0), turn(1.0), turn(2.0)].concat(),
    )
    .unwrap();

    b.finish(
        &DMat4::IDENTITY,
        glam::DVec3::ZERO,
        vec![("Turn".into(), vec![(0, channel)], Vec::new())],
    )
    .unwrap()
}

/// Where entry `j` of the palette takes `p`
fn posed(palette: &[[f32; 12]], j: usize, p: Vec3) -> Vec3 {
    let m = palette[j];

    Vec3::new(
        m[0] * p.x + m[1] * p.y + m[2] * p.z + m[3],
        m[4] * p.x + m[5] * p.y + m[6] * p.z + m[7],
        m[8] * p.x + m[9] * p.y + m[10] * p.z + m[11],
    )
}

#[test]
fn at_rest_the_palette_leaves_the_vertices_where_they_are() {
    let rig = turning();
    let mut palette = Vec::new();

    rig.pose(None, 0.0, &mut palette);
    assert!((posed(&palette, 0, Vec3::new(0.0, 1.0, 0.0)) - Vec3::Y).length() < 1e-6);
    rig.pose(Some(0), 0.0, &mut palette);
    assert!((posed(&palette, 0, Vec3::new(0.5, 1.0, 0.0)) - Vec3::new(0.5, 1.0, 0.0)).length() < 1e-6);
}

#[test]
fn a_clip_moves_the_children_of_its_nodes_looping_over_its_length() {
    let rig = turning();
    let mut palette = Vec::new();

    // A quarter turn: the child, a metre up, goes a metre west
    rig.pose(Some(0), 1.0, &mut palette);
    assert!((posed(&palette, 0, Vec3::Y) - Vec3::NEG_X).length() < 1e-5);
    // Half way: an eighth
    rig.pose(Some(0), 0.5, &mut palette);

    let half = std::f32::consts::FRAC_1_SQRT_2;

    assert!((posed(&palette, 0, Vec3::Y) - Vec3::new(-half, half, 0.0)).length() < 1e-5);
    // Past its length: from its start again
    rig.pose(Some(0), 2.5, &mut palette);
    assert!((posed(&palette, 0, Vec3::Y) - Vec3::new(-half, half, 0.0)).length() < 1e-5);
    assert_eq!(rig.clip("Turn"), Some(0));
    assert_eq!(rig.clip("Walk"), Some(0));
}

#[test]
fn steps_and_cubic_splines() {
    let step = channel(
        "translation",
        "STEP",
        vec![0.0, 1.0],
        vec![0.0, 0.0, 0.0, 2.0, 0.0, 0.0],
    )
    .unwrap();
    let mut local = (Vec3::ZERO, Quat::IDENTITY, Vec3::ONE);

    step.apply(0.9, &mut local);
    assert_eq!(local.0, Vec3::ZERO);
    step.apply(1.0, &mut local);
    assert_eq!(local.0, Vec3::new(2.0, 0.0, 0.0));

    // Flat tangents: half way, half the way
    let mut values = vec![0.0; 18];

    values[12] = 2.0;

    let cubic = channel("translation", "CUBICSPLINE", vec![0.0, 1.0], values).unwrap();

    cubic.apply(0.5, &mut local);
    assert!((local.0.x - 1.0).abs() < 1e-6);
    // Values that do not match the keys, morph targets: none
    assert!(channel("translation", "LINEAR", vec![0.0, 1.0], vec![0.0; 5]).is_none());
    assert!(channel("weights", "LINEAR", vec![0.0], vec![0.0]).is_none());
}

#[test]
fn skins_follow_their_binding_their_weights_summing_to_one() {
    let skins = skins(3, 2, &[0.0, 1.0, 0.0, 0.0], &[0.25, 0.25, 0.0, 0.0]).unwrap();

    assert_eq!(skins, vec![([3, 4, 3, 3], [32768, 32768, 0, 0])]);
    // A joint out of the skin
    assert!(super::skins(0, 2, &[2.0, 0.0, 0.0, 0.0], &[1.0, 0.0, 0.0, 0.0]).is_none());
}

#[test]
fn a_rig_crosses_as_bytes_and_bad_bytes_are_errors() {
    let rig = turning();
    let bytes = rig.to_bytes();

    assert_eq!(Rig::from_bytes(&bytes).unwrap(), rig);
    assert!(Rig::from_bytes(&bytes[..bytes.len() - 1]).is_err());

    // A count far past the bytes: refused, not allocated
    let mut huge = bytes.clone();

    huge[64..68].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(Rig::from_bytes(&huge).is_err());
}

/// A node with two morph targets at rest weights 0.5 and 0; a clip taking the second from 0 to 1 over a second
fn morphing() -> Rig {
    let mut b = Builder::default();
    let node = b.node(0, None, (Vec3::ZERO, Quat::IDENTITY, Vec3::ONE));

    b.binding(node, &DMat4::IDENTITY, None);
    assert_eq!(b.morph(node, vec![0.5, 0.0]), 0);
    assert_eq!(b.morph(node, vec![9.0, 9.0]), 0);

    let weights = weight_channel("LINEAR", vec![0.0, 1.0], vec![0.5, 0.0, 0.5, 1.0]).unwrap();

    b.finish(
        &DMat4::IDENTITY,
        glam::DVec3::ZERO,
        vec![("Smile".into(), Vec::new(), vec![(0, weights)])],
    )
    .unwrap()
}

#[test]
fn the_weights_of_the_morph_targets_follow_their_clip_and_rest_without() {
    let rig = morphing();
    let mut out = Vec::new();

    assert_eq!(rig.morphs(), 1);
    rig.weights(None, 0.0, &mut out);
    assert_eq!(out, vec![vec![0.5, 0.0]]);
    rig.weights(Some(0), 0.25, &mut out);
    assert_eq!(out, vec![vec![0.5, 0.25]]);
    // A channel whose values do not match the set's targets: left out
    let mut b = Builder::default();
    let node = b.node(0, None, (Vec3::ZERO, Quat::IDENTITY, Vec3::ONE));

    b.morph(node, vec![0.0, 0.0]);

    let short = weight_channel("LINEAR", vec![0.0, 1.0], vec![0.0, 1.0]).unwrap();
    let rig = b.finish(
        &DMat4::IDENTITY,
        glam::DVec3::ZERO,
        vec![("Bad".into(), Vec::new(), vec![(0, short)])],
    );

    assert_eq!(rig.unwrap().clips[0].weights, []);
    assert!(weight_channel("LINEAR", vec![1.0, 0.0], vec![0.0, 0.0]).is_none());
}

#[test]
fn blended_vertices_add_each_target_by_its_weight() {
    // Two vertices (x, y, z, u, v), two targets
    let rest = [0.0, 0.0, 0.0, 0.5, 0.5, 1.0, 1.0, 1.0, 0.0, 1.0];
    let offsets = vec![vec![1.0, 0.0, 0.0, 0.0, 0.0, 0.0], vec![0.0, 2.0, 0.0, 0.0, 0.0, 4.0]];
    let mut out = Vec::new();

    blend(&rest, &offsets, &[0.5, 0.25], &mut out);
    assert_eq!(out, vec![0.5, 0.5, 0.0, 0.5, 0.5, 1.0, 1.0, 2.0, 0.0, 1.0]);
    blend(&rest, &offsets, &[0.0, 0.0], &mut out);
    assert_eq!(out, rest);
}

#[test]
fn a_rig_with_morph_targets_crosses_as_bytes() {
    let rig = morphing();

    assert_eq!(Rig::from_bytes(&rig.to_bytes()), Ok(rig));
}
