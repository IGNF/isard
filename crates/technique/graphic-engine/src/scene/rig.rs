//! The pose of a model's rig (`formats::gltf::animation::Rig`, as its glTF gives it) at a clip's time: the palette of
//! matrices its vertices follow in the vertex shader (`pose`), the weights of its morph targets (`weights`) and its
//! vertices blended by them (`blend`). Each node's channels sampled (step, linear, cubic spline), its transform made
//! from its parent's.

use crate::formats::gltf::animation::{Channel, Clip, Interpolation, Rig, Target};
use glam::{Mat4, Quat, Vec3};

/// The time in clip `clip` at `seconds`, looping over its length (in f64: the seconds of a date stay exact)
fn clip_time(rig: &Rig, clip: Option<usize>, seconds: f64) -> Option<(&Clip, f32)> {
    let clip = rig.clips.get(clip?)?;
    let t = if clip.duration > 0.0 {
        seconds.rem_euclid(f64::from(clip.duration)) as f32
    } else {
        0.0
    };

    Some((clip, t))
}

/// The weights of each set of morph targets at `seconds` of clip `clip` (None: at rest) into `out`, a list a set
pub fn weights(rig: &Rig, clip: Option<usize>, seconds: f64, out: &mut Vec<Vec<f32>>) {
    out.clear();
    out.extend(rig.morphs.iter().map(|m| m.rest.clone()));
    if let Some((clip, t)) = clip_time(rig, clip, seconds) {
        for channel in &clip.weights {
            if let Some(weights) = out.get_mut(channel.set as usize) {
                let width = weights.len();

                sample(&channel.times, &channel.values, channel.interpolation, t, weights);
                weights.truncate(width);
            }
        }
    }
}

/// The palette at `seconds` of clip `clip` (looping over its length, in f64: the seconds of a date stay exact; None:
/// at rest), its entries' three rows (x, y, z, w each) into `out`
pub fn pose(rig: &Rig, clip: Option<usize>, seconds: f64, out: &mut Vec<[f32; 12]>) {
    let mut locals: Vec<(Vec3, Quat, Vec3)> = rig
        .nodes
        .iter()
        .map(|n| (n.translation, n.rotation, n.scale))
        .collect();

    if let Some((clip, t)) = clip_time(rig, clip, seconds) {
        for channel in &clip.channels {
            if let Some(local) = locals.get_mut(channel.node as usize) {
                apply(channel, t, local);
            }
        }
    }

    let mut worlds: Vec<Mat4> = Vec::with_capacity(rig.nodes.len());

    for (node, &(t, r, s)) in rig.nodes.iter().zip(&locals) {
        let local = Mat4::from_scale_rotation_translation(s, r, t);
        let parent = node.parent.and_then(|p| worlds.get(p as usize)).copied();

        worlds.push(parent.map_or(local, |p| p * local));
    }
    out.clear();
    out.extend(rig.joints.iter().map(|&(node, bind)| {
        let m = rig.root * worlds.get(node as usize).copied().unwrap_or(Mat4::IDENTITY) * bind;
        let row = |r: usize| [m.x_axis[r], m.y_axis[r], m.z_axis[r], m.w_axis[r]];
        let [a, b, c] = [row(0), row(1), row(2)];

        [a[0], a[1], a[2], a[3], b[0], b[1], b[2], b[3], c[0], c[1], c[2], c[3]]
    }));
}

/// A channel's value at `t` (seconds) put in the node's local transform; before its first key and after its last, theirs
fn apply(channel: &Channel, t: f32, (translation, rotation, scale): &mut (Vec3, Quat, Vec3)) {
    if channel.times.is_empty() {
        return;
    }

    let mut v = [0.0; 4];

    // A rotation between two keys: normalized, along the shorter way (as a slerp between the close keys of a clip,
    // without its sines)
    if channel.target == Target::Rotation && channel.interpolation == Interpolation::Linear {
        let (a, b, u) = bracket(&channel.times, t);
        let key = |k: usize| {
            let at = k * 4;

            Quat::from_array(std::array::from_fn(|i| channel.values.get(at + i).copied().unwrap_or(0.0)))
        };

        v = key(a).lerp(key(b), u).to_array();
    } else {
        sample(
            &channel.times,
            &channel.values,
            channel.interpolation,
            t,
            &mut v[..channel.target.width()],
        );
    }

    match channel.target {
        Target::Translation => *translation = Vec3::new(v[0], v[1], v[2]),
        Target::Scale => *scale = Vec3::new(v[0], v[1], v[2]),
        Target::Rotation => *rotation = Quat::from_array(v).normalize(),
    }
}

/// Where `t` (seconds) falls among a channel's keys `times`: the keys before and after it and how far between them,
/// the first key before it and the last after it
fn bracket(times: &[f32], t: f32) -> (usize, usize, f32) {
    let keys = times.len();

    match times.partition_point(|&k| k <= t) {
        0 => (0, 0, 0.0),
        n if n >= keys => (keys - 1, keys - 1, 0.0),
        n => {
            let (t0, t1) = (times[n - 1], times[n]);

            (n - 1, n, if t1 > t0 { (t - t0) / (t1 - t0) } else { 0.0 })
        }
    }
}

/// The value of a channel at `t` into `out` (its width: a vector's three numbers, a quaternion's four, a set of
/// weights' count), from its keys `times` and their `values` as `interpolation` lays them out (a cubic spline's
/// in-tangent, value and out-tangent a key); nothing without keys
fn sample(times: &[f32], values: &[f32], interpolation: Interpolation, t: f32, out: &mut [f32]) {
    if times.is_empty() {
        return;
    }

    let width = out.len();
    let (a, b, u) = bracket(times, t);
    let value = |key: usize, part: usize, i: usize| {
        values
            .get((key * interpolation.parts() + part) * width + i)
            .copied()
            .unwrap_or(0.0)
    };

    for (i, slot) in out.iter_mut().enumerate() {
        *slot = match interpolation {
            Interpolation::Step => value(a, 0, i),
            Interpolation::Linear => value(a, 0, i) + (value(b, 0, i) - value(a, 0, i)) * u,
            Interpolation::CubicSpline => {
                let dt = times.get(b).copied().unwrap_or(0.0) - times.get(a).copied().unwrap_or(0.0);
                let (p0, m0, p1, m1) = (value(a, 1, i), value(a, 2, i), value(b, 1, i), value(b, 0, i));
                let (u2, u3) = (u * u, u * u * u);

                (2.0 * u3 - 3.0 * u2 + 1.0) * p0
                    + (u3 - 2.0 * u2 + u) * dt * m0
                    + (-2.0 * u3 + 3.0 * u2) * p1
                    + (u3 - u2) * dt * m1
            }
        };
    }
}

/// The vertices of a primitive with morph targets at `weights`: its positions at rest (`rest`, x, y, z, u, v a vertex,
/// as the GPU takes them) plus each target's offsets (x, y, z a vertex) times its weight, into `out`
pub fn blend(rest: &[f32], offsets: &[Vec<f32>], weights: &[f32], out: &mut Vec<f32>) {
    out.clear();
    out.extend_from_slice(rest);
    for (target, &weight) in offsets.iter().zip(weights) {
        if weight == 0.0 {
            continue;
        }
        for (vertex, offset) in out.as_chunks_mut::<5>().0.iter_mut().zip(target.as_chunks::<3>().0) {
            for (p, d) in vertex.iter_mut().zip(offset) {
                *p += weight * d;
            }
        }
    }
}


#[cfg(all(test, feature = "animation"))]
mod tests {
    use super::*;
    use crate::formats::gltf::animation::{Builder, channel, weight_channel};
    use crate::scene::rig;
    use glam::DMat4;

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

        rig::pose(&rig, None, 0.0, &mut palette);
        assert!((posed(&palette, 0, Vec3::new(0.0, 1.0, 0.0)) - Vec3::Y).length() < 1e-6);
        rig::pose(&rig, Some(0), 0.0, &mut palette);
        assert!((posed(&palette, 0, Vec3::new(0.5, 1.0, 0.0)) - Vec3::new(0.5, 1.0, 0.0)).length() < 1e-6);
    }

    #[test]
    fn a_clip_moves_the_children_of_its_nodes_looping_over_its_length() {
        let rig = turning();
        let mut palette = Vec::new();

        // A quarter turn: the child, a metre up, goes a metre west
        rig::pose(&rig, Some(0), 1.0, &mut palette);
        assert!((posed(&palette, 0, Vec3::Y) - Vec3::NEG_X).length() < 1e-5);
        // Half way: an eighth
        rig::pose(&rig, Some(0), 0.5, &mut palette);

        let half = std::f32::consts::FRAC_1_SQRT_2;

        assert!((posed(&palette, 0, Vec3::Y) - Vec3::new(-half, half, 0.0)).length() < 1e-5);
        // Past its length: from its start again
        rig::pose(&rig, Some(0), 2.5, &mut palette);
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

        apply(&step, 0.9, &mut local);
        assert_eq!(local.0, Vec3::ZERO);
        apply(&step, 1.0, &mut local);
        assert_eq!(local.0, Vec3::new(2.0, 0.0, 0.0));

        // Flat tangents: half way, half the way
        let mut values = vec![0.0; 18];

        values[12] = 2.0;

        let cubic = channel("translation", "CUBICSPLINE", vec![0.0, 1.0], values).unwrap();

        apply(&cubic, 0.5, &mut local);
        assert!((local.0.x - 1.0).abs() < 1e-6);
        // Values that do not match the keys, morph targets: none
        assert!(channel("translation", "LINEAR", vec![0.0, 1.0], vec![0.0; 5]).is_none());
        assert!(channel("weights", "LINEAR", vec![0.0], vec![0.0]).is_none());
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
        rig::weights(&rig, None, 0.0, &mut out);
        assert_eq!(out, vec![vec![0.5, 0.0]]);
        rig::weights(&rig, Some(0), 0.25, &mut out);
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
}
