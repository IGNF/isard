//! The placement of a symbol layer's labels each frame: where each anchor lands on screen, how its text and icon
//! turn along their line and scale with the zoom, and which parts fit in the collision grid shared by the symbol
//! layers (`MapLibre`'s overlap and optional rules); an unchanged placement takes its boxes again without working
//! anything out.

use super::{Label, Labels, Scene, SymbolStyle, flag};
use crate::cartography::symbols::collision;
use crate::style::stops;
use glam::{DVec2, DVec4};
pub use shown::{ICON, TEXT};

/// What a placed label shows, and how its parts turn (the first number of its state, `Labels::visible`)
pub mod shown {
    /// The text shows
    pub const TEXT: u32 = 1;
    /// The icon shows
    pub const ICON: u32 = 2;
    /// The text turns by the angle of the state, the icon too (half a turn more with `FLIP`)
    pub const TURN_TEXT: u32 = 4;
    /// The icon turns by the angle of the state
    pub const TURN_ICON: u32 = 8;
    /// Half a turn more for the icon (its text kept upright the other way)
    pub const FLIP: u32 = 16;
    /// The text's glyphs each placed along its line (their offsets and angles in the glyph table)
    pub const CURVED: u32 = 32;
}
/// The most a curved text turns from one glyph to the next (`MapLibre`'s `text-max-angle`, 45°): sharper, it does not
/// show
const MAX_TURN: f64 = std::f64::consts::FRAC_PI_4;
/// Labels whose anchor is further than this out of the screen are not placed (CSS pixels)
const MARGIN: f64 = 100.0;
/// How much smaller a part the placement before showed is tested against the boxes taken, on each side (CSS pixels),
/// while the camera moves: a label that only just fits against another lost its place a pixel later and took it back
/// the next, fading out and in (blinking); a part not shown is tested at its size, the labels as dense as before. A
/// still camera places them all at their size: a view is placed the same whatever came before it
const HELD: f64 = 5.0;

/// What placing a curved text works with, kept by the layer from one label to the next (nothing allocated once
/// warm): its line on screen, the distance along it to each of its points, its glyphs placed so far
#[derive(Default)]
pub(super) struct Curve {
    points: Vec<DVec2>,
    along: Vec<f64>,
    placed: Vec<(usize, DVec2, f64, collision::Rect)>,
}

/// Where a placement takes its boxes: the collision grid shared by the layers, and the layer's own list of them (none
/// when the labels shown only follow the camera, tested against nothing)
pub(super) struct Room<'a> {
    pub(super) grid: &'a mut collision::Grid,
    pub(super) boxes: &'a mut Vec<collision::Rect>,
}

impl Room<'_> {
    /// Whether a box overlaps one already taken
    fn collides(&self, r: &collision::Rect) -> bool {
        self.grid.collides(r)
    }

    /// Takes a box, in the grid and in the layer's list
    fn take(&mut self, r: collision::Rect) {
        self.grid.insert(r);
        self.boxes.push(r);
    }
}

/// What a placement depends on: the camera (and the screen), the labels, the relief under them, the style, and the
/// collision grid as the layers above left it
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct PlaceKey {
    camera: [u64; 9],
    relief: (u64, u32),
    style: [u32; 8],
    grid: u64,
}

impl PlaceKey {
    /// The key of a placement of `style`'s labels in this frame, the grid as the layers above left it
    pub(super) fn new(scene: &Scene, style: &SymbolStyle, grid: &collision::Grid) -> Self {
        let c = scene.camera;

        Self {
            camera: [
                c.center.x,
                c.center.y,
                c.zoom,
                c.pitch,
                c.bearing,
                c.width,
                c.height,
                c.elevation,
                f64::from(u8::from(c.globe)),
            ]
            .map(f64::to_bits),
            relief: scene
                .relief
                .as_ref()
                .map_or((0, 0), |r| (r.generation, r.exaggeration.to_bits())),
            style: [
                style.size[0][0],
                style.size[0][1],
                style.size[0][2],
                style.size[0][3],
                style.size[1][0],
                style.size[1][1],
                style.size[1][2],
                style.size[1][3],
            ]
            .map(f32::to_bits),
            grid: grid.fingerprint(),
        }
    }

    /// Whether two placements had the same style (only the camera, the relief or the layers above changed between
    /// them)
    pub(super) fn same_style(&self, other: &Self) -> bool {
        self.style == other.style
    }

    /// Whether two placements had the same camera (and screen)
    pub(super) fn same_camera(&self, other: &Self) -> bool {
        self.camera == other.camera
    }
}

/// The box of a label on screen around its anchor `at`: its rect (CSS pixels at the shaped size) scaled and turned by
/// `angle` (radians, clockwise on screen), as an axis-aligned box
fn label_box(at: DVec2, rect: [f32; 4], scale: f64, angle: f64) -> collision::Rect {
    let [x0, y0, x1, y1] = rect.map(|v| f64::from(v) * scale);
    let (sin, cos) = angle.sin_cos();
    let (mut lo, mut hi) = (DVec2::INFINITY, DVec2::NEG_INFINITY);

    for (x, y) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
        let p = DVec2::new(x * cos - y * sin, x * sin + y * cos);

        lo = lo.min(p);
        hi = hi.max(p);
    }

    [at.x + lo.x, at.y + lo.y, at.x + hi.x, at.y + hi.y]
}

/// The box a part tests against the boxes taken: `HELD` smaller on each side if the placement before showed it (`held`),
/// down to its middle
fn tested(r: collision::Rect, held: bool) -> collision::Rect {
    if !held {
        return r;
    }

    let [x0, y0, x1, y1] = r;
    let middle = [f64::midpoint(x0, x1), f64::midpoint(y0, y1)];

    [
        (x0 + HELD).min(middle[0]),
        (y0 + HELD).min(middle[1]),
        (x1 - HELD).max(middle[0]),
        (y1 - HELD).max(middle[1]),
    ]
}

/// Angle on screen of a line from `at` to `ahead` (radians, clockwise)
fn angle_of(at: DVec2, ahead: DVec2) -> f64 {
    let d = ahead - at;

    d.y.atan2(d.x)
}

/// An angle turned half a turn if upside down
fn keep_upright(mut angle: f64) -> f64 {
    if angle > std::f64::consts::FRAC_PI_2 {
        angle -= std::f64::consts::PI;
    } else if angle < -std::f64::consts::FRAC_PI_2 {
        angle += std::f64::consts::PI;
    }

    angle
}

/// Places a label whose anchor is at `at` on screen, its text and icon at their `scales`, `line` the angle of its line
/// on screen (radians, clockwise) if it follows one: its boxes taken in the `room` (each part fitting without one, a
/// part the placement before showed held there, see `HELD`), and its state if it shows (see `Labels::visible`)
fn place_label(
    label: &Label,
    at: DVec2,
    (scale, icon_scale): (f64, f64),
    line: Option<f64>,
    mut room: Option<&mut Room>,
    [text_held, icon_held]: [bool; 2],
) -> Option<[f32; 4]> {
    let flags = label.flags;
    // The text kept upright along its line, the icon turned with it
    let raw = line.unwrap_or(0.0);
    let angle = keep_upright(raw);
    let mut bits = 0;
    let text_angle = if flags & flag::TEXT_ALONG != 0 {
        bits |= shown::TURN_TEXT;

        angle
    } else {
        0.0
    };
    let icon_angle = if flags & flag::ICON_ALONG != 0 {
        bits |= shown::TURN_ICON;

        // Upside down: half a turn more than the upright angle
        if flags & flag::ICON_UPRIGHT != 0 || raw.abs() <= std::f64::consts::FRAC_PI_2 {
            angle
        } else {
            bits |= shown::FLIP;

            raw
        }
    } else {
        0.0
    };
    let text_box = label_box(at, label.rect, scale, text_angle);
    let icon_box = label_box(at, label.icon, icon_scale, icon_angle);
    // A part shrunk to nothing at this zoom is none
    let mut parts = flags;

    if scale <= 0.0 {
        parts &= !flag::TEXT;
    }
    if icon_scale <= 0.0 {
        parts &= !flag::ICON;
    }

    let fits = |r: &collision::Rect, held| room.as_ref().is_none_or(|room| !room.collides(&tested(*r, held)));
    let (text, icon) = decide(
        parts,
        flags & flag::TEXT_ALLOW_OVERLAP != 0 || fits(&text_box, text_held),
        flags & flag::ICON_ALLOW_OVERLAP != 0 || fits(&icon_box, icon_held),
    );

    if let Some(room) = &mut room {
        for (part, ignore, part_box) in [
            (text, flag::TEXT_IGNORE_PLACEMENT, text_box),
            (icon, flag::ICON_IGNORE_PLACEMENT, icon_box),
        ] {
            if part && flags & ignore == 0 {
                room.take(part_box);
            }
        }
    }

    (text || icon).then(|| {
        bits |= (u32::from(text) * shown::TEXT) | (u32::from(icon) * shown::ICON);

        [bits as f32, angle as f32, scale as f32, icon_scale as f32]
    })
}

/// A point at a distance along a line on screen (`along`: the distance to each of its points) and the line's angle
/// there (radians, clockwise); none off its ends
fn point_along(points: &[DVec2], along: &[f64], s: f64) -> Option<(DVec2, f64)> {
    let total = *along.last()?;

    if !(0.0..=total).contains(&s) {
        return None;
    }

    // The segment holding the distance (the last one for its very end)
    let i = along.partition_point(|&d| d <= s).clamp(1, points.len() - 1) - 1;
    let (a, b) = (points[i], points[i + 1]);
    let length = along[i + 1] - along[i];
    let t = if length > 0.0 { (s - along[i]) / length } else { 0.0 };

    Some((a + (b - a) * t, angle_of(a, b)))
}

/// An angle brought within half a turn either way
fn wrapped(angle: f64) -> f64 {
    (angle + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
}

/// Places a curved text whose anchor is at `at` on screen, its line's points at `points` there, at its `scale`: each
/// glyph at its distance from the anchor along the line, turned with it, read left to right (the other way along a
/// line running right to left); it does not show if a glyph falls off the line's ends, the line turns more than
/// `MAX_TURN` between two glyphs, or a glyph's box collides in the `room` (taken there if it shows; `held` if the
/// placement before showed it, see `HELD`). The glyphs' offsets from the anchor (CSS pixels) and angles go to `glyphs`
/// (4 floats a slot), whether they changed to `changed`
fn place_curved(
    label: &Label,
    (at, anchor): (DVec2, usize),
    scale: f64,
    (room, held): (Option<&mut Room>, bool),
    curve: &mut Curve,
    (glyphs, changed): (&mut [f32], &mut bool),
) -> Option<[f32; 4]> {
    let Curve { points, along, placed } = curve;

    if scale <= 0.0 || points.len() < 2 || label.glyphs.is_empty() {
        return None;
    }

    along.clear();
    along.push(0.0);
    along.extend(points.windows(2).scan(0.0, |d, w| {
        *d += (w[1] - w[0]).length();

        Some(*d)
    }));
    placed.clear();

    let anchor = anchor.min(points.len() - 1);
    let start = along[anchor];
    // Read the way the line runs at the anchor, or the other way if that is right to left
    let ahead = if anchor + 1 < points.len() {
        points[anchor + 1] - points[anchor]
    } else {
        points[anchor] - points[anchor - 1]
    };
    let reversed = ahead.x < 0.0;
    let overlap = label.flags & flag::TEXT_ALLOW_OVERLAP != 0;
    let mut previous: Option<f64> = None;

    // Each glyph tested as soon as it is placed: most candidates collide, and give up at their first glyph that does
    for &(index, rect) in &label.glyphs {
        let middle = f64::from(rect[0] + rect[2] / 2.0) * scale;
        let (p, line) = point_along(points, along, if reversed { start - middle } else { start + middle })?;
        let angle = if reversed {
            wrapped(line + std::f64::consts::PI)
        } else {
            line
        };

        if previous.is_some_and(|before| wrapped(angle - before).abs() > MAX_TURN) {
            return None;
        }
        previous = Some(angle);

        let glyph_box = label_box(
            p,
            [-rect[2] / 2.0, rect[1], rect[2] / 2.0, rect[1] + rect[3]],
            scale,
            angle,
        );

        if !overlap
            && room
                .as_ref()
                .is_some_and(|room| room.collides(&tested(glyph_box, held)))
        {
            return None;
        }
        placed.push((index, p, angle, glyph_box));
    }

    if let Some(room) = room
        && label.flags & flag::TEXT_IGNORE_PLACEMENT == 0
    {
        for &(_, _, _, glyph_box) in placed.iter() {
            room.take(glyph_box);
        }
    }
    for &(index, p, angle, _) in placed.iter() {
        let offset = p - at;
        let state = [offset.x as f32, offset.y as f32, angle as f32, 1.0];

        if let Some(slot) = glyphs.get_mut(index * 4..index * 4 + 4)
            && slot != state
        {
            slot.copy_from_slice(&state);
            *changed = true;
        }
    }

    Some([(shown::TEXT | shown::CURVED) as f32, 0.0, scale as f32, 0.0])
}

/// The part of a curved text's line it needs on screen: from its anchor each way, its points projected (`project`)
/// until the line is `reach` long that way (or ends) into `points` (cleared first); the anchor's index among them. None
/// if a point is off the screen's side of the globe
fn line_on_screen(
    label: &Label,
    reach: f64,
    project: impl Fn(DVec2) -> Option<DVec2>,
    points: &mut Vec<DVec2>,
) -> Option<usize> {
    let path = &label.path;
    let anchor_index = label.path_anchor.min(path.len().saturating_sub(1));
    let anchor = project(*path.get(anchor_index)?)?;
    // Each way from the anchor, as far as the text reaches
    let walk = |indices: &mut dyn Iterator<Item = usize>, out: &mut Vec<DVec2>| -> Option<()> {
        let (mut last, mut walked) = (anchor, 0.0);

        for j in indices {
            let p = project(path[j])?;

            walked += (p - last).length();
            last = p;
            out.push(p);
            if walked >= reach {
                break;
            }
        }

        Some(())
    };

    points.clear();
    walk(&mut (0..anchor_index).rev(), points)?;
    points.reverse();

    let index = points.len();

    points.push(anchor);
    walk(&mut (anchor_index + 1..path.len()), points)?;

    Some(index)
}

/// Labels placed between two looks at the time (`Labels::place_range`): a placement over several frames stops at most
/// this many labels past its budget
const STEP_LABELS: usize = 32;

/// Whether a label's text and icon show, from its flags and whether each fits where it is (overlapping nothing taken,
/// or allowed to overlap): `MapLibre`'s rule, a part that is not optional showing only with the other
fn decide(flags: u32, text_fits: bool, icon_fits: bool) -> (bool, bool) {
    let has_text = flags & flag::TEXT != 0;
    let has_icon = flags & flag::ICON != 0;
    let (mut text, mut icon) = (has_text && text_fits, has_icon && icon_fits);
    let icon_alone = flags & flag::TEXT_OPTIONAL != 0 || !has_text;
    let text_alone = flags & flag::ICON_OPTIONAL != 0 || !has_icon;

    if !icon_alone && !text_alone {
        text &= icon;
        icon = text;
    } else if !text_alone {
        text &= icon;
    } else if !icon_alone {
        icon &= text;
    }

    (text, icon)
}

impl Labels {
    /// Out of its zoom range or hidden: no label shows, nothing placed to take again
    pub(super) fn hide_all(&mut self) {
        self.placed = None;
        if self.visible.iter().any(|&v| v != 0.0) {
            self.visible.fill(0.0);
            self.states_changed = true;
        }
    }

    /// Places each label near enough the screen in its order, into `visible` (cleared before) and the `room` (the
    /// parts the placement before showed held there if the camera `moved`, see `HELD`); without one, only the labels
    /// shown (or fading out) follow the camera, their parts shown as they were, a curved text that no longer fits its
    /// line kept as it was
    pub(super) fn place_labels(&mut self, scene: &Scene, room: Option<&mut Room>, moved: bool) {
        let mut states = std::mem::take(&mut self.visible);
        let mut glyphs = std::mem::take(&mut self.glyph_state);

        self.place_range(scene, (room, moved), (&mut states, &mut glyphs), (0, &mut || false));
        self.visible = states;
        self.glyph_state = glyphs;
    }

    /// `place_labels` from label `from` on, into `states` and `glyphs` (the labels' and the curved glyphs'), until
    /// `stop` says the time is up (asked every `STEP_LABELS` labels): the label to go on from, None once all are placed
    pub(super) fn place_range(
        &mut self,
        scene: &Scene,
        (mut room, moved): (Option<&mut Room>, bool),
        (states, glyphs): (&mut [f32], &mut [f32]),
        (from, stop): (usize, &mut dyn FnMut() -> bool),
    ) -> Option<usize> {
        let (camera, view) = (scene.camera, scene.view);
        let layer_scale = stops(&self.style.size, camera.zoom);
        let mut changed = false;
        let mut curve = std::mem::take(&mut self.curve);
        let follow = room.is_none();
        let mut paused = None;

        for (k, ((label, state), &shown)) in self
            .list
            .iter()
            .zip(states.as_chunks_mut::<4>().0)
            .zip(&self.targets)
            .enumerate()
            .skip(from)
        {
            if k > from && k % STEP_LABELS == 0 && stop() {
                paused = Some(k);
                break;
            }
            if follow && state[0] == 0.0 {
                continue;
            }

            let held = shown.map(|part| part && moved);

            let altitude = ground_altitude(scene, label.merc) + label.height;
            let on_screen = |at: DVec2| {
                at.x >= -MARGIN && at.y >= -MARGIN && at.x <= camera.width + MARGIN && at.y <= camera.height + MARGIN
            };
            // On its copy of the world nearest to the center, else on another the view draws that shows it
            let nearest = -(label.merc.x - camera.center.x).round();
            let Some((shift, (at, distance))) = std::iter::once(0.0)
                .chain(scene.copies.iter().copied())
                .filter_map(|copy| {
                    Some((
                        nearest + copy,
                        screen_point(scene, label.merc, altitude, nearest + copy)?,
                    ))
                })
                .find(|(_, (at, _))| on_screen(*at))
            else {
                continue;
            };

            // Smaller further away, as MapLibre's perspective ratio: a tilted view keeps its far labels sparse (through
            // parallel rays, their size everywhere)
            let perspective = if view.orthographic {
                1.0
            } else {
                (0.5 + 0.5 * view.center_distance / distance).clamp(0.5, 1.5)
            };
            let scale = layer_scale * stops(&label.size, camera.zoom) * perspective;
            let icon_scale = layer_scale * stops(&label.icon_size, camera.zoom) * perspective;

            if scale <= 0.0 && icon_scale <= 0.0 {
                continue;
            }

            let placed = if label.flags & flag::TEXT_CURVED != 0 {
                // A curved text: its line on screen at the anchor's altitude, as far as its glyphs reach (and one more)
                let reach = label
                    .glyphs
                    .iter()
                    .map(|(_, r)| f64::from((r[0] + r[2] / 2.0).abs() + r[2]))
                    .fold(0.0, f64::max)
                    * scale;
                let project = |m: DVec2| screen_point(scene, m, altitude, shift).map(|(p, _)| p);

                line_on_screen(label, reach, project, &mut curve.points).and_then(|anchor| {
                    place_curved(
                        label,
                        (at, anchor),
                        scale,
                        (room.as_deref_mut(), held[0]),
                        &mut curve,
                        (&mut *glyphs, &mut changed),
                    )
                })
            } else {
                let line = line_angle(scene, label, at, (altitude, shift));

                place_label(label, at, (scale, icon_scale), line, room.as_deref_mut(), held)
            };
            let Some(mut placed) = placed else {
                continue;
            };

            if follow {
                // Following the camera, a label keeps the parts it showed
                let parts = TEXT | ICON;

                placed[0] = ((placed[0] as u32 & !parts) | (state[0] as u32 & parts)) as f32;
                changed |= placed.map(f32::to_bits) != state.map(f32::to_bits);
            }
            *state = placed;
        }
        if changed {
            self.states_changed = true;
        }
        self.curve = curve;

        paused
    }
}

/// Altitude (metres, exaggeration included) of the relief at a Mercator point: 0 without relief, or where none of it
/// is loaded
fn ground_altitude(scene: &Scene, m: DVec2) -> f64 {
    scene
        .relief
        .as_ref()
        .and_then(|relief| (relief.altitude)(m).map(|h| h * f64::from(relief.exaggeration)))
        .unwrap_or(0.0)
}

/// The angle on screen (radians, clockwise) of the line a label at `at` runs along, from a step of one pixel along its
/// direction; None for a label that does not turn with one
fn line_angle(scene: &Scene, label: &Label, at: DVec2, (altitude, shift): (f64, f64)) -> Option<f64> {
    if label.direction == DVec2::ZERO || label.flags & (flag::TEXT_ALONG | flag::ICON_ALONG) == 0 {
        return None;
    }

    let step = label.direction.normalize() / scene.view.world_size;

    screen_point(scene, label.merc + step, altitude, shift).map(|(ahead, _)| angle_of(at, ahead))
}

/// Screen point (CSS pixels) of a Mercator point at `altitude` (metres) on the copy of the world `shift` worlds east,
/// and its distance to the eye (pixels of the local frame); none past the horizon of the globe, hidden by the body (as
/// `Engine::project`), or behind the camera
fn screen_point(scene: &Scene, m: DVec2, altitude: f64, shift: f64) -> Option<(DVec2, f64)> {
    let (camera, view) = (scene.camera, scene.view);
    let ground = view.position(m, shift);

    if view.globe.factor > 0.0 && !view.faces_camera(ground) {
        return None;
    }

    let p = ground + glam::DVec3::Z * altitude * view.vertical;
    let clip = view.view_proj * DVec4::new(p.x, p.y, p.z, 1.0);

    (clip.w > 0.0)
        .then(|| {
            let at = DVec2::new(
                f64::midpoint(clip.x / clip.w, 1.0) * camera.width,
                f64::midpoint(-clip.y / clip.w, 1.0) * camera.height,
            );

            (at, clip.w)
        })
        // An anchor that is not a number is nowhere
        .filter(|(at, _)| at.is_finite())
}

#[cfg(test)]
mod tests;
