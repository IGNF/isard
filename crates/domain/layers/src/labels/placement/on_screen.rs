//! The placement of a symbol layer's labels each frame: where each anchor lands on screen, how its text and icon
//! turn along their line and scale with the zoom, and which parts fit in the collision grid shared by the symbol
//! layers (`MapLibre`'s overlap and optional rules); an unchanged placement takes its boxes again without working
//! anything out.

use super::{Fx, Label, Labels, Scene, SymbolStyle, flag};
use glam::{DVec2, DVec3};
use isard_data::style::layer::stops;
use isard_geodesy::body::Body;
use isard_graphic_engine::renderer::collisions;
use isard_map::camera::FirstPerson;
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
    /// Those glyphs lie on the ground, their offsets and angles measured there
    pub const ON_GROUND: u32 = 64;
}
/// The most a curved text turns from one glyph to the next (`text-max-angle`'s default, 45°; the style's own value is
/// not read): sharper, it does not show
const MAX_TURN: f64 = std::f64::consts::FRAC_PI_4;
/// Labels whose anchor is further than this out of the screen are not placed (CSS pixels; `MapLibre`'s
/// `viewportPadding`)
const MARGIN: f64 = 100.0;
/// The perspective under which a text on the ground is not placed (`MapLibre`'s `perspectiveRatioCutoff`): towards the
/// horizon it is too flat to read
const FARTHEST_ON_GROUND: f64 = 0.6;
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
    placed: Vec<(usize, DVec2, f64, collisions::Rect)>,
}

/// The ground around a label's anchor, measured in pixels of the map at the center of the view (x east, y south), and
/// where its points are on screen
struct Ground {
    /// The anchor on screen, then what one pixel of the ground east and south adds to it: homogeneous coordinates (x
    /// and y in CSS pixels times the distance to the eye, that distance)
    anchor: DVec3,
    east: DVec3,
    south: DVec3,
    /// Pixels of the ground in the width of the world, measured at the anchor
    world_size: f64,
}

impl Ground {
    /// The ground around Mercator point `merc`, which is `at` on screen at `distance` from the eye. None if a pixel
    /// further is hidden
    fn around(scene: &Scene, merc: DVec2, (altitude, shift): (f64, f64), (at, distance): (DVec2, f64)) -> Option<Self> {
        let view = scene.view;
        let step = 1.0 / view.world_size;
        // On the globe and in a projected CRS, a pixel of the Mercator map is not one of the ground's
        let length = view
            .position(merc + DVec2::new(step, 0.0), shift)
            .distance(view.position(merc, shift));
        let homogeneous = |(p, w): (DVec2, f64)| (p * w).extend(w);
        let anchor = homogeneous((at, distance));
        let towards = |direction: DVec2| {
            let ahead = screen_point(scene, merc + direction * step, altitude, shift)?;

            Some((homogeneous(ahead) - anchor) / length)
        };

        Some(Self {
            anchor,
            east: towards(DVec2::X)?,
            south: towards(DVec2::Y)?,
            world_size: view.world_size * length,
        })
    }

    /// Where a point of the ground is on screen, None behind the camera
    fn on_screen(&self, p: DVec2) -> Option<DVec2> {
        let on_screen = self.anchor + self.east * p.x + self.south * p.y;

        (on_screen.z > 0.0).then(|| on_screen.truncate() / on_screen.z)
    }

    /// Whether what moves from the anchor in `direction` moves left on screen
    fn runs_left(&self, direction: DVec2) -> bool {
        let moved = self.east * direction.x + self.south * direction.y;

        moved.x * self.anchor.z < self.anchor.x * moved.z
    }

    /// The box on screen of a rect lying on the ground (`label_box`'s `at`, `rect`, `scale` and `angle`, measured
    /// there), None if part of it is behind the camera
    fn box_on_screen(&self, at: DVec2, rect: [f32; 4], scale: f64, angle: f64) -> Option<collisions::Rect> {
        let [x0, y0, x1, y1] = rect.map(|v| f64::from(v) * scale);
        let turn = DVec2::from_angle(angle);
        let (mut lo, mut hi) = (DVec2::INFINITY, DVec2::NEG_INFINITY);

        for (x, y) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
            let p = self.on_screen(at + turn.rotate(DVec2::new(x, y)))?;

            lo = lo.min(p);
            hi = hi.max(p);
        }

        Some([lo.x, lo.y, hi.x, hi.y])
    }
}

/// Where a placement showed each text so far (its anchors on screen, by the text's number): a label is left out
/// within its repeat distance of the same text shown, as `MapLibre`'s `anchorIsTooClose` (a street labelled once
/// every half `symbol-spacing`). Only labels shown on the screen count: one that lost its place in the collision grid,
/// or one placed just off the screen, hides nothing.
/// Cleared at the start of each placement, its lists kept (nothing allocated once warm)
#[derive(Default)]
pub(super) struct ShownTexts(std::collections::HashMap<u32, Vec<DVec2>, std::hash::BuildHasherDefault<Fx>>);

impl ShownTexts {
    /// Forgets the anchors, keeping the lists
    pub(super) fn clear(&mut self) {
        self.0.values_mut().for_each(Vec::clear);
    }

    /// Whether the text `text` shows within `distance` of `at`
    fn shown_near(&self, text: u32, at: DVec2, distance: f64) -> bool {
        self.0
            .get(&text)
            .is_some_and(|anchors| anchors.iter().any(|a| a.distance_squared(at) < distance * distance))
    }

    /// The text `text` shows at `at`
    fn add(&mut self, text: u32, at: DVec2) {
        self.0.entry(text).or_default().push(at);
    }
}

/// Where a placement takes its boxes: the collision grid shared by the layers, and the layer's own list of them (none
/// when the labels shown only follow the camera, tested against nothing)
pub(super) struct Room<'a> {
    pub(super) grid: &'a mut collisions::BoxGrid,
    pub(super) boxes: &'a mut Vec<collisions::Rect>,
}

impl Room<'_> {
    /// Whether a box overlaps one already taken
    fn collides(&self, r: &collisions::Rect) -> bool {
        self.grid.collides(r)
    }

    /// Takes a box, in the grid and in the layer's list
    fn take(&mut self, r: collisions::Rect) {
        self.grid.insert(r);
        self.boxes.push(r);
    }
}

/// How a camera projects the ground, wherever it stands
#[derive(Clone, Copy, PartialEq)]
struct CameraProjection {
    globe: bool,
    orthographic: bool,
    first_person: Option<FirstPerson>,
    /// The projection of a flat view in a projected CRS
    plane: Option<isard_geodesy::projection::Projection>,
    body: Body,
}

/// What a placement depends on: the camera (and the screen), the labels, the relief under them, the style, and the
/// collision grid as the layers above left it
#[derive(Clone, Copy, PartialEq)]
pub(super) struct PlaceKey {
    camera: [u64; 8],
    projection: CameraProjection,
    relief: (u64, u32),
    style: [u32; 8],
    grid: u64,
}

impl PlaceKey {
    /// The key of a placement of `style`'s labels in this frame, the grid as the layers above left it
    pub(super) fn new(scene: &Scene, style: &SymbolStyle, grid: &collisions::BoxGrid) -> Self {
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
            ]
            .map(f64::to_bits),
            projection: CameraProjection {
                globe: c.globe,
                orthographic: c.orthographic,
                first_person: c.first_person,
                plane: c.plane,
                body: c.body,
            },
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
        self.camera == other.camera && self.projection == other.projection
    }
}

/// The box of a label on screen around its anchor `at`: its rect (CSS pixels at the shaped size) scaled and turned by
/// `angle` (radians, clockwise on screen), as an axis-aligned box
fn label_box(at: DVec2, rect: [f32; 4], scale: f64, angle: f64) -> collisions::Rect {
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
fn tested(r: collisions::Rect, held: bool) -> collisions::Rect {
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

    let fits = |r: &collisions::Rect, held| room.as_ref().is_none_or(|room| !room.collides(&tested(*r, held)));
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

/// Places a curved text whose anchor is at `at` on screen, its line's points at `points` there, at its `scale` (on the
/// `ground` if it lies there: `at`, the points and the scale then measured on it): each
/// glyph at its distance from the anchor along the line, turned with it, read left to right (the other way along a
/// line running right to left); it does not show if a glyph falls off the line's ends, the line turns more than
/// `MAX_TURN` between two glyphs, or a glyph's box collides in the `room` (taken there if it shows; `held` if the
/// placement before showed it, see `HELD`). The glyphs' offsets from the anchor (CSS pixels) and angles go to `glyphs`
/// (4 floats a slot), whether they changed to `changed`.
///
/// Each glyph takes its box on screen, where `MapLibre` puts circles along the line
/// (<https://github.com/maplibre/maplibre-gl-js/blob/v5.0.0/src/symbol/collision_index.ts>): the grid holds one kind of
/// shape
fn place_curved(
    label: &Label,
    (at, anchor): (DVec2, usize),
    scale: f64,
    ground: Option<&Ground>,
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
    let reversed = ground.map_or(ahead.x < 0.0, |ground| ground.runs_left(ahead));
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

        let around_middle = [-rect[2] / 2.0, rect[1], rect[2] / 2.0, rect[1] + rect[3]];
        let glyph_box = match ground {
            Some(ground) => ground.box_on_screen(p, around_middle, scale, angle)?,
            None => label_box(p, around_middle, scale, angle),
        };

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

    let bits = shown::TEXT | shown::CURVED;

    Some(match ground {
        Some(ground) => [
            (bits | shown::ON_GROUND) as f32,
            0.0,
            scale as f32,
            (1.0 / ground.world_size) as f32,
        ],
        None => [bits as f32, 0.0, scale as f32, 0.0],
    })
}

/// The part of a curved text's line it needs, on screen or on the ground: from its anchor each way, its points
/// projected (`project`) until the line is `reach` long that way (or ends) into `points` (cleared first); the anchor's
/// index among them. None if a point is off the screen's side of the globe
fn line_in_reach(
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

/// Places a curved text along its line at its anchor's `altitude`, on its copy of the world `shift` worlds east: along
/// the line on screen, or on the ground if the text lies there (`flag::TEXT_ON_GROUND`). `at` and `distance` are its
/// anchor's (`screen_point`); the rest is `place_curved`'s
fn place_along_line(
    scene: &Scene,
    label: &Label,
    ((at, distance), (altitude, shift)): ((DVec2, f64), (f64, f64)),
    scale: f64,
    room: (Option<&mut Room>, bool),
    curve: &mut Curve,
    glyphs: (&mut [f32], &mut bool),
) -> Option<[f32; 4]> {
    // As far as its glyphs reach (and one more)
    let reach = label
        .glyphs
        .iter()
        .map(|(_, r)| f64::from((r[0] + r[2] / 2.0).abs() + r[2]))
        .fold(0.0, f64::max)
        * scale;

    if label.flags & flag::TEXT_ON_GROUND == 0 {
        let project = |m: DVec2| screen_point(scene, m, altitude, shift).map(|(p, _)| p);
        let anchor = line_in_reach(label, reach, project, &mut curve.points)?;

        return place_curved(label, (at, anchor), scale, None, room, curve, glyphs);
    }

    let ground = Ground::around(scene, label.merc, (altitude, shift), (at, distance))?;
    let on_ground = |m: DVec2| Some((m - label.merc) * ground.world_size);
    let anchor = line_in_reach(label, reach, on_ground, &mut curve.points)?;

    place_curved(label, (DVec2::ZERO, anchor), scale, Some(&ground), room, curve, glyphs)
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
        let mut shown_texts = std::mem::take(&mut self.shown_texts);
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

            // Smaller further away, as MapLibre's perspective ratio (`getPerspectiveRatio`), at most 1.5 where
            // MapLibre goes to 4, isard's own: a tilted view keeps its far labels sparse (through parallel rays, their
            // size everywhere)
            let ratio = if view.orthographic {
                1.0
            } else {
                0.5 + 0.5 * view.center_distance / distance
            };
            let perspective = ratio.clamp(0.5, 1.5);
            let size = layer_scale * stops(&label.size, camera.zoom);
            let on_ground = label.flags & flag::TEXT_ON_GROUND != 0;

            if on_ground && !follow && ratio < FARTHEST_ON_GROUND {
                continue;
            }

            // The perspective shrinks what lies on the ground more than a label is to be: larger there, further away,
            // and smaller near the camera, up to MapLibre's own bound
            let scale = if on_ground {
                size / ratio.clamp(0.5, 4.0)
            } else {
                size * perspective
            };
            let icon_scale = layer_scale * stops(&label.icon_size, camera.zoom) * perspective;

            if scale <= 0.0 && icon_scale <= 0.0 {
                continue;
            }

            // Left out within its repeat distance of the same text shown; labels only following the camera between two
            // placements keep what they showed
            let repeat = f64::from(label.repeat) * perspective;
            let repeats = !follow && label.text != 0 && repeat > 0.0;

            if repeats && shown_texts.shown_near(label.text, at, repeat) {
                continue;
            }

            let placed = if label.flags & flag::TEXT_CURVED != 0 {
                place_along_line(
                    scene,
                    label,
                    ((at, distance), (altitude, shift)),
                    scale,
                    (room.as_deref_mut(), held[0]),
                    &mut curve,
                    (&mut *glyphs, &mut changed),
                )
            } else {
                let line = line_angle(scene, label, at, (altitude, shift));

                place_label(label, at, (scale, icon_scale), line, room.as_deref_mut(), held)
            };
            let Some(mut placed) = placed else {
                continue;
            };

            // Only a text the screen shows hides the same text: one placed just off it (`MARGIN`) would hide a name
            // in view for one nobody sees
            let in_view = at.x >= 0.0 && at.y >= 0.0 && at.x <= camera.width && at.y <= camera.height;

            if repeats && in_view && placed[0] as u32 & TEXT != 0 {
                shown_texts.add(label.text, at);
            }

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
        self.shown_texts = shown_texts;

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

/// Where a Mercator point is on the canvas (`View::screen_point`)
fn screen_point(scene: &Scene, m: DVec2, altitude: f64, shift: f64) -> Option<(DVec2, f64)> {
    let canvas = (scene.camera.width, scene.camera.height);

    // An anchor that is not a number is nowhere
    scene
        .view
        .screen_point(m, altitude, shift, canvas)
        .filter(|(at, _)| at.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::{FRAC_PI_2, PI};

    /// A curved label of three glyphs 10 pixels wide side by side, its anchor the middle of the second
    fn curved(path_anchor: usize) -> Label {
        Label {
            merc: DVec2::ZERO,
            rect: [-15.0, -5.0, 15.0, 5.0],
            icon: [0.0; 4],
            flags: flag::TEXT | flag::TEXT_ALONG | flag::TEXT_CURVED,
            direction: DVec2::X,
            size: [[0.0; 4], [1.0; 4]],
            icon_size: [[0.0; 4], [1.0; 4]],
            height: 0.0,
            path: vec![DVec2::ZERO; 3],
            path_anchor,
            glyphs: vec![
                (0, [-15.0, -5.0, 10.0, 10.0]),
                (1, [-5.0, -5.0, 10.0, 10.0]),
                (2, [5.0, -5.0, 10.0, 10.0]),
            ],
            text: 0,
            repeat: 0.0,
        }
    }

    #[test]
    fn a_curved_text_follows_its_line_and_is_read_left_to_right() {
        let mut grid = collisions::BoxGrid::new(800.0, 600.0);
        let (mut boxes, mut glyphs, mut changed) = (Vec::new(), vec![0f32; 12], false);
        // A line bending down by 30° at the anchor (100, 100)
        let bend = DVec2::new(100.0 + 50.0 * (PI / 6.0).cos(), 100.0 + 50.0 * (PI / 6.0).sin());
        let line = [DVec2::new(50.0, 100.0), DVec2::new(100.0, 100.0), bend];
        let at = DVec2::new(100.0, 100.0);
        let state = place_curved(
            &curved(1),
            (at, 1),
            1.0,
            None,
            (
                Some(&mut Room {
                    grid: &mut grid,
                    boxes: &mut boxes,
                }),
                false,
            ),
            &mut Curve {
                points: line.to_vec(),
                ..Curve::default()
            },
            (&mut glyphs, &mut changed),
        );

        assert_eq!(state.map(|s| s[0] as u32), Some(shown::TEXT | shown::CURVED));
        assert!(changed && boxes.len() == 3);
        // The first glyph 10 pixels before the anchor, flat; the last 10 after it, down the bend
        assert!((glyphs[0] + 10.0).abs() < 1e-4 && glyphs[1].abs() < 1e-4 && glyphs[2].abs() < 1e-6);
        assert!((f64::from(glyphs[10]) - PI / 6.0).abs() < 1e-6);
        assert!((f64::from(glyphs[8]) - 10.0 * (PI / 6.0).cos()).abs() < 1e-3);

        // The same line drawn right to left: read the other way, its glyphs upright
        let back = [line[2], line[1], line[0]];
        let mut grid = collisions::BoxGrid::new(800.0, 600.0);
        let mut glyphs = vec![0f32; 12];

        assert!(
            place_curved(
                &curved(1),
                (at, 1),
                1.0,
                None,
                (
                    Some(&mut Room {
                        grid: &mut grid,
                        boxes: &mut boxes
                    }),
                    false
                ),
                &mut Curve {
                    points: back.to_vec(),
                    ..Curve::default()
                },
                (&mut glyphs, &mut changed)
            )
            .is_some()
        );
        assert!(glyphs[2].abs() < 1e-6 && (glyphs[0] + 10.0).abs() < 1e-4);
        assert!((f64::from(glyphs[10]) - PI / 6.0).abs() < 1e-6);
    }

    #[test]
    fn a_curved_text_off_its_line_or_round_a_sharp_bend_does_not_show() {
        let mut boxes = Vec::new();
        let at = DVec2::new(100.0, 100.0);
        let place = |line: &[DVec2], scale: f64, boxes: &mut Vec<_>| {
            let mut grid = collisions::BoxGrid::new(800.0, 600.0);

            place_curved(
                &curved(1),
                (at, 1),
                scale,
                None,
                (Some(&mut Room { grid: &mut grid, boxes }), false),
                &mut Curve {
                    points: line.to_vec(),
                    ..Curve::default()
                },
                (&mut [0f32; 12], &mut false),
            )
        };
        let short = [DVec2::new(95.0, 100.0), at, DVec2::new(130.0, 100.0)];

        // Too long for its line before the anchor
        assert!(place(&short, 1.0, &mut boxes).is_none());
        // A right angle at the anchor
        let corner = [DVec2::new(50.0, 100.0), at, DVec2::new(100.0, 150.0)];

        assert!(place(&corner, 1.0, &mut boxes).is_none());
        // Smaller, it fits on the straight part
        assert!(place(&short, 0.4, &mut boxes).is_some());
    }

    /// `vector-night`'s « Avenue de l'Opéra »: 110 pixels of text on an avenue running away from the camera, its line
    /// 90 pixels long each way on the map
    #[test]
    fn a_text_on_the_ground_fits_an_avenue_running_away_in_a_tilted_view() {
        let mut camera = isard_map::camera::Camera::new(2.3322, 48.8705, 16.4);

        (camera.width, camera.height, camera.pitch, camera.bearing) = (640.0, 400.0, 70.0, -20.0);

        let view = camera.view();
        let scene = Scene {
            camera: &camera,
            view: &view,
            relief: None,
            copies: &[],
        };
        let merc = isard_map::camera::Camera::new(2.33275, 48.86961, 0.0).center;
        let away = DVec2::from_angle((-20f64 - 90.0).to_radians()) / camera.world_size();
        let avenue = |flags| Label {
            merc,
            rect: [-55.0, -5.0, 55.0, 5.0],
            flags: flag::TEXT | flag::TEXT_ALONG | flag::TEXT_CURVED | flags,
            direction: away,
            path: [-90.0, 0.0, 90.0].map(|pixels| merc + away * pixels).to_vec(),
            glyphs: (0..11u8)
                .map(|i| (usize::from(i), [f32::from(i) * 10.0 - 55.0, -5.0, 10.0, 10.0]))
                .collect(),
            ..curved(1)
        };
        let place = |label| {
            let mut labels = Labels::default();

            labels.set(vec![label], 11, 11);
            labels.place(&scene, &mut collisions::BoxGrid::new(640.0, 400.0), true);

            labels
        };
        let placed = place(avenue(flag::TEXT_ON_GROUND));

        assert_eq!(placed.visible[0] as u32, shown::TEXT | shown::CURVED | shown::ON_GROUND);
        // Facing the screen, it is longer than the avenue seen from there
        assert_eq!(place(avenue(0)).visible[0].to_bits(), 0f32.to_bits());

        // Its glyphs lie where the avenue passes, one after the other away from the camera
        let ground = 1.0 / f64::from(placed.visible[3]);
        let at = |glyph: &[f32]| {
            let moved = DVec2::new(f64::from(glyph[0]), f64::from(glyph[1])) / ground;

            view.screen_point(merc + moved, 0.0, 0.0, (640.0, 400.0)).unwrap().0
        };
        let glyphs: Vec<DVec2> = placed.glyph_state.as_chunks::<4>().0.iter().map(|g| at(g)).collect();
        let middle = view.screen_point(merc, 0.0, 0.0, (640.0, 400.0)).unwrap().0;

        assert!((glyphs[5] - middle).length() < 0.01, "{glyphs:?}");
        assert!(glyphs.is_sorted_by(|a, b| a.y > b.y) || glyphs.is_sorted_by(|a, b| a.y < b.y));
        // Flatter than facing the screen (110 pixels)
        assert!((glyphs[0].y - glyphs[10].y).abs() < 80.0);
    }

    /// A view 640 × 400 of `camera`, tilted by `pitch`
    fn tilted(mut camera: isard_map::camera::Camera, pitch: f64) -> isard_map::camera::Camera {
        (camera.width, camera.height, camera.pitch) = (640.0, 400.0, pitch);

        camera
    }

    #[test]
    fn a_point_of_the_ground_is_on_screen_where_the_view_shows_it() {
        let flat = isard_map::camera::Camera::new(2.3322, 48.8705, 16.4);
        let mut globe = isard_map::camera::Camera::new(2.3322, 48.8705, 4.0);
        let mut projected = flat.clone();

        globe.globe = true;
        projected.plane = isard_geodesy::crs::Crs::from_epsg(2154).and_then(|crs| match crs {
            isard_geodesy::crs::Crs::Projected(projection) => Some(projection),
            _ => None,
        });
        assert!(projected.plane.is_some());

        for (name, camera) in [("flat", flat), ("globe", globe), ("projected", projected)] {
            let camera = tilted(camera, 50.0);
            let view = camera.view();
            let scene = Scene {
                camera: &camera,
                view: &view,
                relief: None,
                copies: &[],
            };
            let merc = camera.center;
            let at = screen_point(&scene, merc, 0.0, 0.0).expect("in view");
            let ground = Ground::around(&scene, merc, (0.0, 0.0), at).expect("its ground");

            for moved in [DVec2::new(12.0, 0.0), DVec2::new(0.0, -12.0), DVec2::new(-8.0, 9.0)] {
                let shown = ground.on_screen(moved).expect("in front");
                let (expected, _) = screen_point(&scene, merc + moved / ground.world_size, 0.0, 0.0).expect("in view");

                assert!((shown - expected).length() < 0.1, "{name}: {shown} for {expected}");
            }
            // A pixel of the ground is one of the screen's across the view, at its center
            let across = ground.on_screen(DVec2::new(10.0, 0.0)).expect("in front") - at.0;

            assert!((across.length() - 10.0).abs() < 0.3, "{name}: {across}");
        }
    }

    #[test]
    fn a_text_on_the_ground_is_read_left_to_right_and_not_towards_the_horizon() {
        let camera = tilted(isard_map::camera::Camera::new(2.3322, 48.8705, 16.4), 80.0);
        let view = camera.view();
        let scene = Scene {
            camera: &camera,
            view: &view,
            relief: None,
            copies: &[],
        };
        // A street across the view, `ahead` pixels of the ground further than its center
        let place = |ahead: f64, drawn: f64| {
            let merc = camera.center - DVec2::Y * ahead / camera.world_size();
            let along = DVec2::X * drawn / camera.world_size();
            let mut labels = Labels::default();
            let label = Label {
                merc,
                flags: flag::TEXT | flag::TEXT_ALONG | flag::TEXT_CURVED | flag::TEXT_ON_GROUND,
                direction: along,
                path: [-900.0, 0.0, 900.0].map(|pixels| merc + along * pixels).to_vec(),
                ..curved(1)
            };

            labels.set(vec![label], 3, 3);
            labels.place(&scene, &mut collisions::BoxGrid::new(640.0, 400.0), true);

            labels
        };
        let east = place(0.0, 1.0);

        assert!(east.visible[0] > 0.0 && east.glyph_state[0] < 0.0);
        // The same street drawn right to left: the same text
        for (a, b) in east.glyph_state.iter().zip(&place(0.0, -1.0).glyph_state) {
            assert!((a - b).abs() < 1e-3, "{a} {b}");
        }

        // The ratio of MapLibre is 0.6 five times as far as the center
        let distances = view.center_distance;

        assert!(place(3.0 * distances, 1.0).visible[0] > 0.0);
        assert_eq!(place(6.0 * distances, 1.0).visible[0].to_bits(), 0f32.to_bits());
    }

    #[test]
    fn a_curved_text_projects_only_the_line_it_reaches() {
        let mut label = curved(3);

        // Points 10 apart on a straight line, the anchor the fourth
        label.path = (0..10).map(|i| DVec2::new(f64::from(i) * 10.0, 0.0)).collect();

        let projected = std::cell::Cell::new(0);
        let project = |m: DVec2| {
            projected.set(projected.get() + 1);

            Some(m)
        };
        let mut points = Vec::new();
        let k = line_in_reach(&label, 15.0, project, &mut points).unwrap();

        // Two points each way are enough for 15 pixels: 20 and 40 from the anchor at 30, 50
        assert_eq!(points, [10.0, 20.0, 30.0, 40.0, 50.0].map(|x| DVec2::new(x, 0.0)));
        assert_eq!((k, projected.get()), (2, 5));
        // A point behind the globe: none
        assert!(line_in_reach(&label, 15.0, |m: DVec2| (m.x < 45.0).then_some(m), &mut points).is_none());
    }

    #[test]
    fn label_boxes_turn_with_the_text() {
        let at = DVec2::new(100.0, 50.0);
        let rect = [-20.0, -5.0, 20.0, 5.0];
        let flat = label_box(at, rect, 1.0, 0.0);

        assert_eq!(flat, [80.0, 45.0, 120.0, 55.0]);
        // Twice as large
        assert_eq!(label_box(at, rect, 2.0, 0.0), [60.0, 40.0, 140.0, 60.0]);

        // A quarter turn: the box stands up
        let turned = label_box(at, rect, 1.0, FRAC_PI_2);

        for (a, b) in turned.iter().zip([95.0, 30.0, 105.0, 70.0]) {
            assert!((a - b).abs() < 1e-9, "{turned:?}");
        }
    }

    #[test]
    fn text_along_a_line_stays_upright() {
        let upright = |at, ahead| keep_upright(angle_of(at, ahead));
        let o = DVec2::ZERO;

        assert_eq!(upright(o, DVec2::new(1.0, 0.0)), 0.0);
        // Running right to left: turned half a turn, read left to right
        assert!(upright(o, DVec2::new(-1.0, 0.0)).abs() < 1e-12);
        assert!((upright(o, DVec2::new(1.0, 1.0)) - PI / 4.0).abs() < 1e-12);
        assert!((upright(o, DVec2::new(-1.0, -1.0)) - PI / 4.0).abs() < 1e-12);
        assert!(upright(o, DVec2::new(0.0, -1.0)).abs() <= FRAC_PI_2);
    }

    #[test]
    fn text_and_icon_show_together_unless_optional() {
        use flag::{ICON, ICON_OPTIONAL, TEXT, TEXT_OPTIONAL};
        let both = TEXT | ICON;

        // Neither optional: both or nothing
        assert_eq!(decide(both, true, true), (true, true));
        assert_eq!(decide(both, true, false), (false, false));
        assert_eq!(decide(both, false, true), (false, false));
        // The text optional: the icon alone where the text does not fit, never the text alone
        assert_eq!(decide(both | TEXT_OPTIONAL, false, true), (false, true));
        assert_eq!(decide(both | TEXT_OPTIONAL, true, false), (false, false));
        // The icon optional: the text alone
        assert_eq!(decide(both | ICON_OPTIONAL, true, false), (true, false));
        assert_eq!(decide(both | ICON_OPTIONAL, false, true), (false, false));

        // Both optional: each on its own
        let either = both | TEXT_OPTIONAL | ICON_OPTIONAL;

        assert_eq!(decide(either, false, true), (false, true));
        assert_eq!(decide(either, true, false), (true, false));
        // Only a text, only an icon
        assert_eq!(decide(TEXT, true, false), (true, false));
        assert_eq!(decide(ICON, false, true), (false, true));
        assert_eq!(decide(ICON, true, false), (false, false));
        assert_eq!(decide(0, true, true), (false, false));
    }

    #[test]
    fn a_label_and_its_icon_collide_as_two_boxes() {
        // A point of interest: its icon at the anchor, its text below; another label's text over the first's text
        let mut grid = collisions::BoxGrid::new(800.0, 600.0);
        let at = DVec2::new(400.0, 300.0);
        let icon = label_box(at, [-8.0, -8.0, 8.0, 8.0], 1.0, 0.0);
        let text = label_box(at, [-30.0, 10.0, 30.0, 24.0], 1.0, 0.0);
        let (t, i) = decide(flag::TEXT | flag::ICON, !grid.collides(&text), !grid.collides(&icon));

        assert!(t && i);
        grid.insert(text);
        grid.insert(icon);

        // Its text over the first text, its icon clear of both: with an optional text, its icon alone shows
        let other = DVec2::new(410.0, 345.0);
        let icon2 = label_box(other, [-8.0, -8.0, 8.0, 8.0], 1.0, 0.0);
        let text2 = label_box(other, [-30.0, -30.0, 30.0, -16.0], 1.0, 0.0);

        assert!(grid.collides(&text2) && !grid.collides(&icon2));

        let flags = flag::TEXT | flag::ICON | flag::TEXT_OPTIONAL;

        assert_eq!(decide(flags, false, true), (false, true));
        // A box between the icon and the text of the first label is free: they are not one box
        assert!(!grid.collides(&[440.0, 290.0, 450.0, 300.0]));

        // An icon twice as large, turned with its line: its box scales and turns
        let turned = label_box(at, [-10.0, -2.0, 10.0, 2.0], 2.0, FRAC_PI_2);

        for (a, b) in turned.iter().zip([396.0, 280.0, 404.0, 320.0]) {
            assert!((a - b).abs() < 1e-9, "{turned:?}");
        }
    }

    #[test]
    fn icons_turn_with_their_line_and_texts_stay_upright() {
        let label = |flags| Label {
            merc: DVec2::ZERO,
            rect: [-20.0, -5.0, 20.0, 5.0],
            icon: [-4.0, -3.0, 4.0, 3.0],
            flags,
            direction: DVec2::X,
            size: [[0.0; 4], [1.0; 4]],
            icon_size: [[0.0; 4], [1.0; 4]],
            height: 0.0,
            path: Vec::new(),
            path_anchor: 0,
            glyphs: Vec::new(),
            text: 0,
            repeat: 0.0,
        };
        let at = DVec2::new(100.0, 100.0);
        let mut boxes = Vec::new();
        // A one-way arrow on a line running down to the left: the arrow points along it, flipped from upright
        let mut grid = collisions::BoxGrid::new(800.0, 600.0);
        let arrow = label(flag::ICON | flag::ICON_ALONG);
        let line = 0.75 * PI;
        let state = place_label(
            &arrow,
            at,
            (1.0, 1.0),
            Some(line),
            Some(&mut Room {
                grid: &mut grid,
                boxes: &mut boxes,
            }),
            [false; 2],
        )
        .unwrap();
        let bits = state[0] as u32;

        assert_eq!(bits, shown::ICON | shown::TURN_ICON | shown::FLIP);
        assert!((f64::from(state[1]) + PI / 4.0).abs() < 1e-6);

        // A shield stretched around its text turns with it, upright
        let mut grid = collisions::BoxGrid::new(800.0, 600.0);
        let shield = label(flag::TEXT | flag::ICON | flag::TEXT_ALONG | flag::ICON_ALONG | flag::ICON_UPRIGHT);
        let state = place_label(
            &shield,
            at,
            (1.0, 1.0),
            Some(line),
            Some(&mut Room {
                grid: &mut grid,
                boxes: &mut boxes,
            }),
            [false; 2],
        )
        .unwrap();

        assert_eq!(
            state[0] as u32,
            shown::TEXT | shown::ICON | shown::TURN_TEXT | shown::TURN_ICON
        );

        // A horizontal label: nothing turns; its icon ignoring the placement takes no room, its text does
        let mut grid = collisions::BoxGrid::new(800.0, 600.0);

        boxes.clear();

        let poi = label(flag::TEXT | flag::ICON | flag::ICON_IGNORE_PLACEMENT);
        let state = place_label(
            &poi,
            at,
            (1.0, 2.0),
            None,
            Some(&mut Room {
                grid: &mut grid,
                boxes: &mut boxes,
            }),
            [false; 2],
        )
        .unwrap();

        assert_eq!(state, [(shown::TEXT | shown::ICON) as f32, 0.0, 1.0, 2.0]);
        assert_eq!(boxes, [[80.0, 95.0, 120.0, 105.0]]);
        // The same label again over it: its text does not fit, and its icon needs its text
        assert!(
            place_label(
                &poi,
                at,
                (1.0, 2.0),
                None,
                Some(&mut Room {
                    grid: &mut grid,
                    boxes: &mut boxes
                }),
                [false; 2]
            )
            .is_none()
        );
        // Following the camera, without a room: it shows, taking nothing
        assert!(place_label(&poi, at, (1.0, 2.0), None, None, [false; 2]).is_some());
        assert_eq!(boxes.len(), 1);

        // Shrunk to nothing, the text is none: the icon shows alone
        let mut grid = collisions::BoxGrid::new(800.0, 600.0);
        let state = place_label(
            &poi,
            at,
            (0.0, 2.0),
            None,
            Some(&mut Room {
                grid: &mut grid,
                boxes: &mut boxes,
            }),
            [false; 2],
        )
        .unwrap();

        assert_eq!(state[0] as u32, shown::ICON);
    }

    #[test]
    fn a_part_shown_before_keeps_its_place_against_one_it_only_just_overlaps() {
        let text = Label {
            merc: DVec2::ZERO,
            rect: [-20.0, -5.0, 20.0, 5.0],
            icon: [0.0; 4],
            flags: flag::TEXT,
            direction: DVec2::ZERO,
            size: [[0.0; 4], [1.0; 4]],
            icon_size: [[0.0; 4], [1.0; 4]],
            height: 0.0,
            path: Vec::new(),
            path_anchor: 0,
            glyphs: Vec::new(),
            text: 0,
            repeat: 0.0,
        };
        let at = DVec2::new(100.0, 100.0);
        // Its box [80, 95, 120, 105] under another taken before, by `overlap` pixels
        let place = |overlap: f64, held| {
            let mut grid = collisions::BoxGrid::new(800.0, 600.0);
            let mut boxes = Vec::new();

            grid.insert([50.0, 80.0, 150.0, 95.0 + overlap]);

            let state = place_label(
                &text,
                at,
                (1.0, 1.0),
                None,
                Some(&mut Room {
                    grid: &mut grid,
                    boxes: &mut boxes,
                }),
                [held, false],
            );

            (state.is_some(), boxes)
        };

        // Not shown before: a pixel over is too many; shown: kept up to `HELD`, taking its whole box
        assert!(!place(1.0, false).0);
        assert_eq!(place(3.0, true), (true, vec![[80.0, 95.0, 120.0, 105.0]]));
        assert!(!place(HELD + 1.0, true).0);

        // The glyphs of a curved text the same: its line at y = 100, its glyphs 10 pixels high
        let line = [DVec2::new(50.0, 100.0), at, DVec2::new(150.0, 100.0)];
        let curved_under = |held| {
            let mut grid = collisions::BoxGrid::new(800.0, 600.0);
            let mut boxes = Vec::new();

            grid.insert([0.0, 80.0, 800.0, 98.0]);

            place_curved(
                &curved(1),
                (at, 1),
                1.0,
                None,
                (
                    Some(&mut Room {
                        grid: &mut grid,
                        boxes: &mut boxes,
                    }),
                    held,
                ),
                &mut Curve {
                    points: line.to_vec(),
                    ..Curve::default()
                },
                (&mut [0f32; 12], &mut false),
            )
            .is_some()
        };

        assert!(!curved_under(false) && curved_under(true));
        // A box narrower than twice `HELD` is held down to its middle
        assert_eq!(tested([0.0, 0.0, 4.0, 20.0], true), [2.0, 5.0, 2.0, 15.0]);
        assert_eq!(tested([0.0, 0.0, 4.0, 20.0], false), [0.0, 0.0, 4.0, 20.0]);
    }

    /// The texts a placement shows of labels along lines 40 × 10 pixels, at these offsets from the center of an
    /// 800 × 600 screen (CSS pixels) with these texts' numbers, a text not shown again within 125 pixels; `taken` a box
    /// a layer above took first
    fn texts_shown(labels_at: &[(f64, f64, u32)], taken: Option<collisions::Rect>) -> Vec<bool> {
        let mut camera = isard_map::camera::Camera::new(2.35, 48.85, 16.0);

        camera.width = 800.0;
        camera.height = 600.0;

        let pixel = 1.0 / camera.world_size();
        let mut labels = Labels::default();

        labels.set(
            labels_at
                .iter()
                .map(|&(x, y, text)| Label {
                    merc: camera.center + DVec2::new(x, y) * pixel,
                    rect: [-20.0, -5.0, 20.0, 5.0],
                    icon: [0.0; 4],
                    flags: flag::TEXT | flag::TEXT_ALONG,
                    direction: DVec2::X,
                    size: [[0.0; 4], [1.0; 4]],
                    icon_size: [[0.0; 4], [1.0; 4]],
                    height: 0.0,
                    path: Vec::new(),
                    path_anchor: 0,
                    glyphs: Vec::new(),
                    text,
                    repeat: 125.0,
                })
                .collect(),
            labels_at.len(),
            0,
        );

        let view = camera.view();
        let scene = Scene {
            camera: &camera,
            view: &view,
            relief: None,
            copies: &[],
        };
        let mut grid = collisions::BoxGrid::new(camera.width, camera.height);

        if let Some(r) = taken {
            grid.insert(r);
        }
        labels.place(&scene, &mut grid, true);

        labels.targets.iter().map(|t| t[0]).collect()
    }

    #[test]
    fn a_text_shown_hides_the_same_text_near_it_only() {
        // The same text 60 pixels further (their boxes apart), 200 pixels further; another text 60 pixels further
        let shown = texts_shown(&[(0.0, 0.0, 1), (60.0, 0.0, 1), (200.0, 0.0, 1), (60.0, 30.0, 2)], None);

        assert_eq!(shown, [true, false, true, true]);
    }

    #[test]
    fn a_text_refused_by_a_collision_hides_nothing() {
        // The first under a box a layer above took: the same text 60 pixels further shows in its place
        let shown = texts_shown(&[(0.0, 0.0, 1), (60.0, 0.0, 1)], Some([370.0, 290.0, 430.0, 310.0]));

        assert_eq!(shown, [false, true]);
    }

    #[test]
    fn a_text_placed_just_off_the_screen_hides_nothing_on_it() {
        // 50 pixels left of the screen (within `MARGIN`), the same text 80 pixels further, on the screen
        let shown = texts_shown(&[(-450.0, 0.0, 1), (-370.0, 0.0, 1)], None);

        assert_eq!(shown, [true, true]);
    }
}
