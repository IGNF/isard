//! The animations of a model (glTF `animations`, `skins`): its nodes kept as a tree beside the primitives flattened
//! at rest, each vertex bound to entries of a palette of matrices (the joints of its skin, else its node alone),
//! the palette made at a clip's time for the vertex shader (`Rig::pose`). Moved by the nodes' translations, rotations
//! and scales, and by the weights of the morph targets (`Rig::weights`: a set a node whose mesh has targets, its
//! primitives' vertices blended by the engine, `blend`).
//!
//! A vertex at rest `r` (its node's world transform applied, around the anchor, z-up) is posed by entry `j` as
//! `root · world_j(t) · bind_j · r`: `root` the scene's axes and the anchor, `world_j(t)` the node's world transform
//! at `t` in the glTF's space, `bind_j` what takes the vertex at rest back to that node's space (a joint's inverse bind
//! matrix after its mesh node's inverse world transform). At rest the product is the identity.
//!
//! The rig crosses from the workers to the engine as bytes (`to_bytes`, `from_bytes`), every count checked there.

#[cfg(feature = "animation")]
use glam::DMat4;
use glam::{Mat4, Quat, Vec3};

/// The palette's entries a model may have: the joints of its skins and its animated nodes (the vertex shader's
/// uniform array, 48 bytes each, within the 16 KB every device binds)
pub const MAX_JOINTS: usize = 256;

/// The skin of a vertex: the palette entries it follows and their weights (0 to 65535, summing to 65535)
pub type Skin = ([u16; 4], [u16; 4]);

/// A node of the tree: its parent (in `Rig::nodes`, parents first) and its transform at rest
#[derive(Clone, Copy, Debug, PartialEq)]
struct Node {
    parent: Option<u32>,
    translation: Vec3,
    rotation: Quat,
    scale: Vec3,
}

/// What a channel moves
#[derive(Clone, Copy, Debug, PartialEq)]
enum Target {
    Translation,
    Rotation,
    Scale,
}

/// How a channel's values go from one key to the next
#[derive(Clone, Copy, Debug, PartialEq)]
enum Interpolation {
    Step,
    Linear,
    /// Each key an in-tangent, a value and an out-tangent (Hermite)
    CubicSpline,
}

impl Target {
    /// Numbers of a value: a quaternion's four, a vector's three
    fn width(self) -> usize {
        if self == Self::Rotation { 4 } else { 3 }
    }
}

impl Interpolation {
    /// Values a key: a cubic spline's in-tangent, value and out-tangent, else the value alone
    fn parts(self) -> usize {
        if self == Self::CubicSpline { 3 } else { 1 }
    }
}

/// A channel of a clip: the node it moves (in `Rig::nodes`), its keys' times (seconds) and values
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Channel {
    node: u32,
    target: Target,
    interpolation: Interpolation,
    times: Vec<f32>,
    values: Vec<f32>,
}

/// A channel of a clip on the weights of a set of morph targets (in `Rig::morphs`): its keys' times (seconds) and
/// values, a weight a target a key
#[derive(Clone, Debug, PartialEq)]
pub(super) struct WeightChannel {
    set: u32,
    interpolation: Interpolation,
    times: Vec<f32>,
    values: Vec<f32>,
}

/// A clip: its name in the file, its length (seconds, its last key), its channels
#[derive(Clone, Debug, PartialEq)]
struct Clip {
    name: String,
    duration: f32,
    channels: Vec<Channel>,
    weights: Vec<WeightChannel>,
}

/// The weights of the morph targets of a node's mesh: the node (in `Rig::nodes`) and its weights at rest (the node's,
/// else the mesh's, else zeros), one a target
#[derive(Clone, Debug, PartialEq)]
struct Morph {
    node: u32,
    rest: Vec<f32>,
}

/// A model's animations: its nodes, its palette's entries (a node and its bind matrix), its sets of morph targets'
/// weights, its clips
#[derive(Clone, Debug, PartialEq)]
pub struct Rig {
    root: Mat4,
    nodes: Vec<Node>,
    joints: Vec<(u32, Mat4)>,
    morphs: Vec<Morph>,
    clips: Vec<Clip>,
}

impl Rig {
    /// The clips' names, in the file's order
    pub fn clips(&self) -> impl Iterator<Item = &str> {
        self.clips.iter().map(|c| c.name.as_str())
    }

    /// The clip named `name`, else the first one; None without clips
    #[must_use]
    pub fn clip(&self, name: &str) -> Option<usize> {
        self.clips
            .iter()
            .position(|c| c.name == name)
            .or((!self.clips.is_empty()).then_some(0))
    }

    /// The palette's entries
    #[must_use]
    pub fn joints(&self) -> usize {
        self.joints.len()
    }

    /// The sets of morph targets' weights (`weights`)
    #[must_use]
    pub fn morphs(&self) -> usize {
        self.morphs.len()
    }

    /// The time in clip `clip` at `seconds`, looping over its length (in f64: the seconds of a date stay exact)
    fn clip_time(&self, clip: Option<usize>, seconds: f64) -> Option<(&Clip, f32)> {
        let clip = self.clips.get(clip?)?;
        let t = if clip.duration > 0.0 {
            seconds.rem_euclid(f64::from(clip.duration)) as f32
        } else {
            0.0
        };

        Some((clip, t))
    }

    /// The weights of each set of morph targets at `seconds` of clip `clip` (None: at rest) into `out`, a list a set
    pub fn weights(&self, clip: Option<usize>, seconds: f64, out: &mut Vec<Vec<f32>>) {
        out.clear();
        out.extend(self.morphs.iter().map(|m| m.rest.clone()));
        if let Some((clip, t)) = self.clip_time(clip, seconds) {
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
    pub fn pose(&self, clip: Option<usize>, seconds: f64, out: &mut Vec<[f32; 12]>) {
        let mut locals: Vec<(Vec3, Quat, Vec3)> = self
            .nodes
            .iter()
            .map(|n| (n.translation, n.rotation, n.scale))
            .collect();

        if let Some((clip, t)) = self.clip_time(clip, seconds) {
            for channel in &clip.channels {
                if let Some(local) = locals.get_mut(channel.node as usize) {
                    channel.apply(t, local);
                }
            }
        }

        let mut worlds: Vec<Mat4> = Vec::with_capacity(self.nodes.len());

        for (node, &(t, r, s)) in self.nodes.iter().zip(&locals) {
            let local = Mat4::from_scale_rotation_translation(s, r, t);
            let parent = node.parent.and_then(|p| worlds.get(p as usize)).copied();

            worlds.push(parent.map_or(local, |p| p * local));
        }
        out.clear();
        out.extend(self.joints.iter().map(|&(node, bind)| {
            let m = self.root * worlds.get(node as usize).copied().unwrap_or(Mat4::IDENTITY) * bind;
            let row = |r: usize| [m.x_axis[r], m.y_axis[r], m.z_axis[r], m.w_axis[r]];
            let [a, b, c] = [row(0), row(1), row(2)];

            [a[0], a[1], a[2], a[3], b[0], b[1], b[2], b[3], c[0], c[1], c[2], c[3]]
        }));
    }
}

impl Channel {
    /// Its value at `t` (seconds) put in the node's local transform; before its first key and after its last, theirs
    fn apply(&self, t: f32, (translation, rotation, scale): &mut (Vec3, Quat, Vec3)) {
        if self.times.is_empty() {
            return;
        }

        let mut v = [0.0; 4];

        // A rotation between two keys: normalized, along the shorter way (as a slerp between the close keys of a clip,
        // without its sines)
        if self.target == Target::Rotation && self.interpolation == Interpolation::Linear {
            let (a, b, u) = bracket(&self.times, t);
            let key = |k: usize| {
                let at = k * 4;

                Quat::from_array(std::array::from_fn(|i| self.values.get(at + i).copied().unwrap_or(0.0)))
            };

            v = key(a).lerp(key(b), u).to_array();
        } else {
            sample(
                &self.times,
                &self.values,
                self.interpolation,
                t,
                &mut v[..self.target.width()],
            );
        }

        match self.target {
            Target::Translation => *translation = Vec3::new(v[0], v[1], v[2]),
            Target::Scale => *scale = Vec3::new(v[0], v[1], v[2]),
            Target::Rotation => *rotation = Quat::from_array(v).normalize(),
        }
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

/// A clip read from a file: its name, its channels and its channels of weights, each on a glTF node
#[cfg(feature = "animation")]
pub(super) type ReadClip = (String, Vec<(usize, Channel)>, Vec<(usize, WeightChannel)>);

/// The clips read from a file
#[cfg(feature = "animation")]
pub(super) type Clips = Vec<ReadClip>;

/// A palette entry while the scene is walked: its node (the glTF's index for a skin's joint, met before or after the
/// mesh), and what takes a vertex at rest to its space before the anchor (`bind · world⁻¹`)
#[cfg(feature = "animation")]
enum Entry {
    Joint(usize, DMat4),
    Node(u32, DMat4),
}

/// The rig being made while the decoder walks the scene: the nodes in the order met, the first of each glTF node (by
/// its index, None for none), the palette's entries and the bindings already made (a skin or a node alone, at a
/// node: its first entry; a model has a few)
#[cfg(feature = "animation")]
#[derive(Default)]
pub(super) struct Builder {
    nodes: Vec<Node>,
    first: Vec<Option<u32>>,
    entries: Vec<Entry>,
    bindings: Vec<((Option<usize>, u32), u16)>,
    morphs: Vec<Morph>,
}

#[cfg(feature = "animation")]
impl Builder {
    /// Node `index` of the glTF met under `parent`, its transform at rest: its place in the tree
    pub(super) fn node(
        &mut self,
        index: usize,
        parent: Option<u32>,
        (translation, rotation, scale): (Vec3, Quat, Vec3),
    ) -> u32 {
        let at = self.nodes.len() as u32;

        self.nodes.push(Node {
            parent,
            translation,
            rotation,
            scale,
        });
        if self.first.len() <= index {
            self.first.resize(index + 1, None);
        }
        self.first[index].get_or_insert(at);

        at
    }

    /// The first place in the tree of glTF node `index`, None if it is not in the scene
    fn first(&self, index: usize) -> Option<u32> {
        self.first.get(index).copied().flatten()
    }

    /// The set of morph targets' weights of node `at` (its mesh's primitives share it), its weights at rest `rest`
    pub(super) fn morph(&mut self, at: u32, rest: Vec<f32>) -> u32 {
        if let Some(set) = self.morphs.iter().position(|m| m.node == at) {
            return set as u32;
        }
        self.morphs.push(Morph { node: at, rest });

        (self.morphs.len() - 1) as u32
    }

    /// The first palette entry of the primitives of node `at` (`world` its world transform): its skin's joints (their
    /// glTF nodes and inverse bind matrices) or itself; None past `MAX_JOINTS`
    pub(super) fn binding(&mut self, at: u32, world: &DMat4, skin: Option<(usize, &[(usize, DMat4)])>) -> Option<u16> {
        let key = (skin.map(|(s, _)| s), at);

        if let Some(&(_, base)) = self.bindings.iter().find(|(k, _)| *k == key) {
            return Some(base);
        }

        let base = self.entries.len();
        let inverse = world.inverse();

        match skin {
            Some((_, joints)) => self
                .entries
                .extend(joints.iter().map(|&(node, bind)| Entry::Joint(node, bind * inverse))),
            None => self.entries.push(Entry::Node(at, inverse)),
        }
        if self.entries.len() > MAX_JOINTS {
            return None;
        }

        let base = u16::try_from(base).ok()?;

        self.bindings.push((key, base));

        Some(base)
    }

    /// The rig, its clips `clips` (their channels on glTF nodes) and `root` (the scene's axes and transform) around
    /// `anchor`; None if a joint is a node out of the scene
    pub(super) fn finish(mut self, root: &DMat4, anchor: glam::DVec3, clips: Clips) -> Option<Rig> {
        let to_anchor = DMat4::from_translation(anchor);
        let joints = std::mem::take(&mut self.entries)
            .into_iter()
            .map(|entry| {
                let (node, bind) = match entry {
                    Entry::Joint(node, bind) => (self.first(node)?, bind),
                    Entry::Node(node, bind) => (node, bind),
                };

                Some((node, (bind * to_anchor).as_mat4()))
            })
            .collect::<Option<Vec<_>>>()?;
        let clips = clips
            .into_iter()
            .map(|(name, channels, weights)| {
                let channels: Vec<Channel> = channels
                    .into_iter()
                    .filter_map(|(node, channel)| {
                        Some(Channel {
                            node: self.first(node)?,
                            ..channel
                        })
                    })
                    .collect();
                // On a node with a set of weights, a weight a target a key
                let weights: Vec<WeightChannel> = weights
                    .into_iter()
                    .filter_map(|(node, channel)| {
                        let at = self.first(node)?;
                        let set = self.morphs.iter().position(|m| m.node == at)?;
                        let per_key = channel.interpolation.parts() * self.morphs[set].rest.len();

                        (channel.values.len() == channel.times.len() * per_key).then_some(WeightChannel {
                            set: set as u32,
                            ..channel
                        })
                    })
                    .collect();
                let duration = channels
                    .iter()
                    .map(|c| &c.times)
                    .chain(weights.iter().map(|c| &c.times))
                    .filter_map(|times| times.last())
                    .fold(0.0, |a: f32, &b| a.max(b));

                Clip {
                    name,
                    duration,
                    channels,
                    weights,
                }
            })
            .collect();

        Some(Rig {
            root: (DMat4::from_translation(-anchor) * *root).as_mat4(),
            nodes: self.nodes,
            joints,
            morphs: self.morphs,
            clips,
        })
    }
}

/// How a channel's values go from key to key, as the file names it (linear by default)
#[cfg(feature = "animation")]
fn interpolation(name: &str) -> Interpolation {
    match name {
        "STEP" => Interpolation::Step,
        "CUBICSPLINE" => Interpolation::CubicSpline,
        _ => Interpolation::Linear,
    }
}

/// A channel read from the file, on glTF node `node` (its place in the tree set by `Builder::finish`): `path` its
/// target (`translation`, `rotation`, `scale`; None for the morph targets' `weights`: `weight_channel`),
/// `interpolation` as the file says
#[cfg(feature = "animation")]
pub(super) fn channel(path: &str, interpolation: &str, times: Vec<f32>, values: Vec<f32>) -> Option<Channel> {
    let target = match path {
        "translation" => Target::Translation,
        "rotation" => Target::Rotation,
        "scale" => Target::Scale,
        _ => return None,
    };
    let interpolation = self::interpolation(interpolation);
    let per_key = interpolation.parts() * target.width();

    (values.len() == times.len() * per_key && times.is_sorted()).then_some(Channel {
        node: 0,
        target,
        interpolation,
        times,
        values,
    })
}

/// A channel of the morph targets' weights read from the file (`path` `weights`), its set and its values' count
/// checked by `Builder::finish`; None if its keys are not in order
#[cfg(feature = "animation")]
pub(super) fn weight_channel(interpolation: &str, times: Vec<f32>, values: Vec<f32>) -> Option<WeightChannel> {
    times.is_sorted().then_some(WeightChannel {
        set: 0,
        interpolation: self::interpolation(interpolation),
        times,
        values,
    })
}

/// The skin of each vertex of a primitive: its joints (`JOINTS_0`, four a vertex) after the binding's first entry
/// `base`, their weights (`WEIGHTS_0`) made to sum to one; None if a joint is not one of the skin's `count`
#[cfg(feature = "animation")]
pub(super) fn skins(base: u16, count: usize, joints: &[f32], weights: &[f32]) -> Option<Vec<Skin>> {
    joints
        .as_chunks::<4>()
        .0
        .iter()
        .zip(weights.as_chunks::<4>().0)
        .map(|(j, w)| {
            let sum: f32 = w.iter().map(|w| w.max(0.0)).sum();
            let joint = |k: usize| {
                let j = j[k];

                (j >= 0.0 && (j as usize) < count).then(|| base + j as u16)
            };
            let weight = |k: usize| {
                if sum > 0.0 {
                    (w[k].max(0.0) / sum * 65535.0).round() as u16
                } else {
                    u16::from(k == 0) * 65535
                }
            };

            Some(([joint(0)?, joint(1)?, joint(2)?, joint(3)?], [0, 1, 2, 3].map(weight)))
        })
        .collect()
}

/// Bytes of a rig, little-endian: `from_bytes` reads them
impl Rig {
    /// The rig as bytes, for the workers to hand over
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Bytes::default();

        out.floats(&self.root.to_cols_array());
        out.count(self.nodes.len());
        for n in &self.nodes {
            out.u32(n.parent.unwrap_or(u32::MAX));
            out.floats(&n.translation.to_array());
            out.floats(&n.rotation.to_array());
            out.floats(&n.scale.to_array());
        }
        out.count(self.joints.len());
        for (node, bind) in &self.joints {
            out.u32(*node);
            out.floats(&bind.to_cols_array());
        }
        out.count(self.morphs.len());
        for m in &self.morphs {
            out.u32(m.node);
            out.count(m.rest.len());
            out.floats(&m.rest);
        }
        out.count(self.clips.len());
        for clip in &self.clips {
            out.count(clip.name.len());
            out.0.extend_from_slice(clip.name.as_bytes());
            out.floats(&[clip.duration]);
            out.count(clip.channels.len());
            for c in &clip.channels {
                out.u32(c.node);
                out.u32(c.target as u32);
                out.u32(c.interpolation as u32);
                out.count(c.times.len());
                out.floats(&c.times);
                out.count(c.values.len());
                out.floats(&c.values);
            }
            out.count(clip.weights.len());
            for c in &clip.weights {
                out.u32(c.set);
                out.u32(c.interpolation as u32);
                out.count(c.times.len());
                out.floats(&c.times);
                out.count(c.values.len());
                out.floats(&c.values);
            }
        }

        out.0
    }

    /// A rig from its bytes (`to_bytes`)
    ///
    /// # Errors
    ///
    /// Bytes cut short, or a node, an entry or a channel pointing out of the rig
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let mut r = Reader(bytes);
        let root = r.matrix()?;
        let mut nodes = Vec::new();
        let mut joints = Vec::new();
        let mut morphs = Vec::new();
        let mut clips = Vec::new();

        // Nodes: a parent, then ten floats (translation, rotation, scale)
        for i in 0..r.count(44)? {
            let parent = Some(r.u32()?).filter(|&p| p != u32::MAX);
            let [tx, ty, tz, rx, ry, rz, rw, sx, sy, sz] = r.array::<10>()?;

            // Parents first: a parent after its child is refused
            if parent.is_some_and(|p| p as usize >= i) {
                return Err("rig: a node before its parent".into());
            }
            nodes.push(Node {
                parent,
                translation: Vec3::new(tx, ty, tz),
                rotation: Quat::from_xyzw(rx, ry, rz, rw),
                scale: Vec3::new(sx, sy, sz),
            });
        }

        let count = nodes.len() as u32;
        let node = |r: &mut Reader| {
            r.u32().and_then(|n| {
                if n < count {
                    Ok(n)
                } else {
                    Err("rig: a node out of the tree".into())
                }
            })
        };

        // Palette entries: a node and a matrix
        for _ in 0..r.count(68)? {
            joints.push((node(&mut r)?, r.matrix()?));
        }
        // Sets of weights: a node and its weights at rest
        for _ in 0..r.count(8)? {
            morphs.push(Morph {
                node: node(&mut r)?,
                rest: r.floats()?,
            });
        }
        // Clips: a name's length, a duration and a channel count at least
        for _ in 0..r.count(12)? {
            let length = r.count(1)?;
            let name = String::from_utf8_lossy(r.take(length)?).into_owned();
            let [duration] = r.array::<1>()?;
            let mut channels = Vec::new();

            // Channels: a node, a target, an interpolation and two counts at least
            for _ in 0..r.count(20)? {
                let node = node(&mut r)?;
                let (target, interpolation) = (r.u32()?, r.u32()?);
                let target = [Target::Translation, Target::Rotation, Target::Scale].get(target as usize);
                let interpolation = [Interpolation::Step, Interpolation::Linear, Interpolation::CubicSpline]
                    .get(interpolation as usize);
                let (Some(&target), Some(&interpolation)) = (target, interpolation) else {
                    return Err("rig: a channel's target or interpolation".into());
                };

                channels.push(Channel {
                    node,
                    target,
                    interpolation,
                    times: r.floats()?,
                    values: r.floats()?,
                });
            }
            let mut weights = Vec::new();

            // Channels of weights: a set, an interpolation and two counts at least
            for _ in 0..r.count(16)? {
                let set = r.u32()?;
                let interpolation = [Interpolation::Step, Interpolation::Linear, Interpolation::CubicSpline]
                    .get(r.u32()? as usize)
                    .copied()
                    .ok_or("rig: a channel's interpolation")?;
                let (times, values) = (r.floats()?, r.floats()?);
                let width = morphs
                    .get(set as usize)
                    .map(|m: &Morph| m.rest.len())
                    .ok_or("rig: a set of weights out of the rig")?;

                if values.len() != times.len() * interpolation.parts() * width {
                    return Err("rig: a channel's weights".into());
                }
                weights.push(WeightChannel {
                    set,
                    interpolation,
                    times,
                    values,
                });
            }
            clips.push(Clip {
                name,
                duration,
                channels,
                weights,
            });
        }
        if joints.len() > MAX_JOINTS {
            return Err("rig: too many joints".into());
        }

        Ok(Self {
            root,
            nodes,
            joints,
            morphs,
            clips,
        })
    }
}

/// Bytes being written
#[derive(Default)]
struct Bytes(Vec<u8>);

impl Bytes {
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }

    fn count(&mut self, n: usize) {
        self.u32(u32::try_from(n).unwrap_or(u32::MAX));
    }

    fn floats(&mut self, values: &[f32]) {
        for v in values {
            self.0.extend_from_slice(&v.to_le_bytes());
        }
    }
}

/// Bytes being read, each read checked
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        if self.0.len() < n {
            return Err("rig: bytes cut short".into());
        }

        let (head, rest) = self.0.split_at(n);

        self.0 = rest;

        Ok(head)
    }

    fn u32(&mut self) -> Result<u32, String> {
        let bytes = self.take(4)?;

        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    /// A count of items of at least `size` bytes each: more than the bytes left could hold is refused
    fn count(&mut self, size: usize) -> Result<usize, String> {
        let n = self.u32()? as usize;

        if n.saturating_mul(size) > self.0.len() {
            return Err("rig: bytes cut short".into());
        }

        Ok(n)
    }

    fn matrix(&mut self) -> Result<Mat4, String> {
        self.array::<16>().map(|m| Mat4::from_cols_array(&m))
    }

    fn array<const N: usize>(&mut self) -> Result<[f32; N], String> {
        let mut out = [0.0; N];

        for slot in &mut out {
            *slot = f32::from_bits(self.u32()?);
        }

        Ok(out)
    }

    fn floats(&mut self) -> Result<Vec<f32>, String> {
        let n = self.count(4)?;

        Ok(self
            .take(n * 4)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect())
    }
}

#[cfg(all(test, feature = "animation"))]
mod tests {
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
}
