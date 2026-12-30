//! The labels of the symbol layers on the CPU, shared by the engines: text labels at points and along lines (their
//! glyphs shaped by the tiles' tasks, `labels::tile`, or for a GeoJSON layer by `labels::features`) and their icons.
//! The engine places them (in full every `FADE_MS` while the camera moves, the labels shown following it in between,
//! as `MapLibre`'s), every symbol layer sharing one collision grid from the top layer down (a label's text and icon
//! showing only where nothing placed before them does, as `MapLibre`'s `*-allow-overlap`, `*-ignore-placement` and
//! `*-optional` say), and fades them in and out. The engines upload what `Labels` holds (`visible`, `glyph_state`,
//! `fade`) and draw each glyph and icon as an instanced quad, facing the screen or lying on the ground.
//!
//! - `build`: the labels' flat arrays turned into labels, their table and their quads;
//! - `on_screen`: where each label lands on screen and what of it fits in the collision grid
//!   (`isard_graphic_engine::renderer::collisions::BoxGrid`, boxes on screen taken in priority order).

mod build;
mod on_screen;

pub use build::{Built, build, text_style};
pub use on_screen::shown;

use glam::DVec2;
use isard_graphic_engine::renderer::collisions;
use isard_map::camera::{Camera, View};
use on_screen::{Curve, PlaceKey, Room, ShownTexts};

pub use isard_graphic_engine::scene::text::QUAD_FLOATS;
/// Floats per label in the labels' arrays: fill RGBA, halo RGBA, halo width (CSS pixels), flags (`flag`), direction
/// (Mercator; 0, 0: none), the text's scale as zoom stops (four zooms, four values: displayed size over shaped size),
/// the icon's box (CSS pixels from the anchor at its shaped size), its color (RGBA, its opacity in alpha) and scale as
/// zoom stops, its height over the ground (metres: a label on a building's floor or roof), its text's number (the same
/// for the same text in the layer) and the distance within which that text does not show again (CSS
/// pixels, 0: no limit)
pub const LABEL_FLOATS: usize = 39;
/// Texels per label in the table: offset and height, fill, halo, halo width, icon color
pub const TEXELS: usize = 5;
pub use isard_graphic_engine::renderer::frame::FADE_MS;

/// Flags of a label (`MapLibre`'s layout properties of the same names)
pub mod flag {
    /// `text-allow-overlap`: the text shows even where it collides
    pub const TEXT_ALLOW_OVERLAP: u32 = 1;
    /// `text-ignore-placement`: the text takes no room, others may overlap it
    pub const TEXT_IGNORE_PLACEMENT: u32 = 2;
    /// `icon-allow-overlap`: the icon shows even where it collides
    pub const ICON_ALLOW_OVERLAP: u32 = 4;
    /// `icon-ignore-placement`: the icon takes no room, others may overlap it
    pub const ICON_IGNORE_PLACEMENT: u32 = 8;
    /// `text-optional`: the icon shows alone when the text collides
    pub const TEXT_OPTIONAL: u32 = 16;
    /// `icon-optional`: the text shows alone when the icon collides
    pub const ICON_OPTIONAL: u32 = 32;
    /// It has a text
    pub const TEXT: u32 = 64;
    /// It has an icon
    pub const ICON: u32 = 128;
    /// The text runs along the direction, kept upright
    pub const TEXT_ALONG: u32 = 256;
    /// The icon turns with the direction (`icon-rotation-alignment: map`)
    pub const ICON_ALONG: u32 = 512;
    /// The icon turns as its text does, kept upright with it (stretched around it, `icon-text-fit`)
    pub const ICON_UPRIGHT: u32 = 1024;
    /// The text follows its line's bends, each glyph along it (its line given with the label)
    pub const TEXT_CURVED: u32 = 2048;
    /// A text that follows its line lies on the ground (`text-pitch-alignment: map`), else it faces the screen
    pub const TEXT_ON_GROUND: u32 = 4096;
}

/// A glyph's or an icon's quad as uploaded (44 bytes)
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Quad {
    /// Its label
    pub label: u32,
    /// Its box: x, y, width, height (CSS pixels from the anchor at the shaped size)
    pub rect: [f32; 4],
    /// Its place in its atlas (texels: u0, v0, u1, v1)
    pub uv: [f32; 4],
    /// A glyph's font scale; -1 for an icon, -2 for a signed distance field icon
    pub scale: f32,
    /// An icon's turn about the anchor (radians, clockwise); a curved text's glyph's slot in the glyph table
    pub angle: f32,
}

/// A label as the placement reads it
#[derive(Clone, Debug)]
pub struct Label {
    merc: DVec2,
    /// Its text's box, CSS pixels from the anchor at the shaped size
    rect: [f32; 4],
    /// Its icon's box, CSS pixels from the anchor at its shaped size
    icon: [f32; 4],
    /// `flag`
    flags: u32,
    /// Direction of the line it runs along (Mercator), zero for none
    direction: DVec2,
    /// Scales of its text and its icon as zoom stops
    size: [[f32; 4]; 2],
    icon_size: [[f32; 4]; 2],
    /// Metres over the ground
    height: f64,
    /// The line a curved text follows (Mercator), and its point at the anchor: empty for the others
    path: Vec<DVec2>,
    path_anchor: usize,
    /// A curved text's glyphs: their slots in the glyph table and boxes (CSS pixels from the anchor at the shaped size)
    glyphs: Vec<(usize, [f32; 4])>,
    /// Its text's number, the same for the same text in the same layer and another in another layer (an icon alone:
    /// that of an empty text): a label matched from one set to the next and a text repeated are of the same number; the
    /// distance on screen within which a label of that text shown hides it (CSS pixels at the perspective's scale, 0:
    /// none)
    text: u32,
    repeat: f32,
}

/// Layer-wide style
#[derive(Clone, Copy, Debug)]
pub struct SymbolStyle {
    /// Size scale as zoom stops (zooms, then values: displayed size over shaped size)
    pub size: [[f32; 4]; 2],
    /// Opacity as zoom stops: zooms, then values
    pub opacity: [[f32; 4]; 2],
    /// Shown from this zoom on (inclusive)
    pub min_zoom: f64,
    /// Hidden from this zoom on (exclusive)
    pub max_zoom: f64,
    /// Shown at all (the application's toggle)
    pub visible: bool,
    /// Hidden by what stands before it on a flat map too (the buildings, the trees, the models), as the hills hide
    /// every label in relief
    pub occluded: bool,
}

impl Default for SymbolStyle {
    fn default() -> Self {
        Self {
            size: [[0.0; 4], [1.0; 4]],
            opacity: [[0.0; 4], [1.0; 4]],
            min_zoom: 0.0,
            max_zoom: 24.0,
            visible: true,
            occluded: false,
        }
    }
}

/// The relief the labels stand on, as the placement reads it
pub struct Relief<'a> {
    /// The altitude of the relief at a Mercator point (metres, before exaggeration), from its tiles kept on the CPU
    pub altitude: &'a dyn Fn(DVec2) -> Option<f64>,
    /// Changes whenever the relief's tiles do
    pub generation: u64,
    /// Its vertical exaggeration
    pub exaggeration: f32,
}

/// What the labels are placed for: the camera, its view, the relief
pub struct Scene<'a> {
    /// The camera (its size in CSS pixels)
    pub camera: &'a Camera,
    /// Its view
    pub view: &'a View,
    /// The relief; None on flat ground
    pub relief: Option<Relief<'a>>,
    /// The copies of the world the view draws besides (`View::copies`): a label off the screen on its copy nearest
    /// to the center is placed on one of them that shows it
    pub copies: &'a [f64],
}

/// The labels of a symbol layer, their placement and their fading: what its engine uploads and draws
#[derive(Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent states: what changed since the upload, the fade under way, new labels to place"
)]
pub struct Labels {
    /// Layer-wide style, set by `setSymbolLayer`
    pub style: SymbolStyle,
    list: Vec<Label>,
    /// Glyph and icon quads of the labels
    quads: usize,
    /// Per label, this frame: what shows and turns (`shown`), angle on screen (radians, clockwise), text scale, icon
    /// scale (for a text on the ground, the Mercator length of a pixel of the ground there)
    pub visible: Vec<f32>,
    /// Per glyph of the curved texts, this frame: its offset from its anchor (CSS pixels, of the ground for a text on it)
    /// and its angle (radians, clockwise)
    pub glyph_state: Vec<f32>,
    /// `visible` or `glyph_state` changed since the engine last uploaded them (it sets this back)
    pub states_changed: bool,
    /// Per label: its text's and its icon's opacity now (0 to 1, fading towards whether the placement shows them)
    pub fade: Vec<[f32; 4]>,
    /// `fade` changed since the engine last uploaded it (it sets this back)
    pub fade_changed: bool,
    /// Per label, whether the placement shows its text and its icon
    targets: Vec<[bool; 2]>,
    /// The time of the last step of the fade (ms); whether an opacity was still on its way then (else the next starts
    /// from nothing: a map left idle a while does not jump to the end of a fade)
    faded_at: f64,
    fading: bool,
    /// What placing a curved text works with, kept from one label and one placement to the next
    curve: Curve,
    /// Where the placement under way showed each text, kept from one placement to the next
    shown_texts: ShownTexts,
    /// The states of the placement before, to tell whether they changed (a buffer kept between placements)
    previous: Vec<f32>,
    /// What the last placement depended on (`PlaceKey`), and the boxes it took in the collision grid: an unchanged
    /// placement takes them again without working anything out
    placed: Option<(PlaceKey, Vec<collisions::Rect>)>,
    /// What the last placement worked out anew depended on, kept from one set of labels to the next: whether the
    /// camera moved since (the labels shown then held, see `on_screen::HELD`)
    anew: Option<PlaceKey>,
    /// A placement worked out anew over several frames (`place_step`), shown once whole (`commit`)
    pending: Option<Pending>,
    /// New labels since the last placement (`set`): those that were there already follow the camera, the next
    /// placement places them all
    fresh: bool,
}

/// A placement under way (`Labels::place_step`): its key, the label to go on from, the states and curved glyphs it
/// worked out so far, the boxes it took; whether the camera moved since the last one (`on_screen::HELD`)
struct Pending {
    key: PlaceKey,
    next: Option<usize>,
    visible: Vec<f32>,
    glyph_state: Vec<f32>,
    boxes: Vec<collisions::Rect>,
    moved: bool,
    /// The last placement's again (nothing changed): nothing to commit
    same: bool,
    /// Out of its zoom range or hidden: no label to show
    hidden: bool,
}

/// What tells a label from one set of labels to the next: its text's number (its layer's and its text's), its text's
/// and its icon's boxes (the same text shaped again gives the same), then its anchor near enough (`MATCH_POINT`,
/// `MATCH_LINE`). As `MapLibre`'s cross-tile index, a label never takes the state of another layer's or another
/// text's at its place (a place's name and its bus stop at one point, the same boxes)
fn fade_key(label: &Label) -> [u32; 9] {
    let [a, b, c, d] = label.rect.map(f32::to_bits);
    let [e, f, g, h] = label.icon.map(f32::to_bits);

    [label.text, a, b, c, d, e, f, g, h]
}

/// Mercator distance within which a label at a point is the one of the set before (some 40 m: its tile's coordinates,
/// coarser a level up, place it a little apart)
const MATCH_POINT: f64 = 1e-6;
/// The same for a label along a line (some 800 m): its anchor stands at the middle of the line as its tile cuts it,
/// a tile of another level cutting it elsewhere
const MATCH_LINE: f64 = 2e-5;

/// How far a label's anchor may move from one set to the next and still be the same label
fn match_reach(label: &Label) -> f64 {
    if label.direction == DVec2::ZERO {
        MATCH_POINT
    } else {
        MATCH_LINE
    }
}

/// The labels of the set before (their anchor, their opacity and whether the placement showed them), by text and
/// boxes, along a line or not, and square of a grid twice as wide as their reach: a label looks for its match in the four squares
/// nearest to it only (many labels share their boxes, a city's house numbers or icons alone: looking through all of
/// them for each label took seconds a drag)
type Before = std::collections::HashMap<
    ([u32; 9], bool, [i64; 2]),
    Vec<(DVec2, ([f32; 4], [bool; 2], [f32; 4]))>,
    std::hash::BuildHasherDefault<Fx>,
>;

/// A hasher for small keys of integers (rustc's `FxHasher`): the default one's `SipHash`, some hundreds of thousands of
/// times a set, took most of it
#[derive(Default)]
struct Fx(u64);

impl std::hash::Hasher for Fx {
    fn write(&mut self, bytes: &[u8]) {
        bytes.chunks(8).for_each(|chunk| {
            let mut word = [0u8; 8];

            word[..chunk.len()].copy_from_slice(chunk);
            self.write_u64(u64::from_le_bytes(word));
        });
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

/// The square of the grid of twice `reach` holding a Mercator point, and the one beside it on each axis toward which
/// the point lies (what lies within reach is in these four)
fn match_cells(merc: DVec2, reach: f64) -> ([i64; 2], [i64; 2]) {
    let at = merc / (2.0 * reach);
    let cell = at.floor();
    let side = |f: f64| if f < 0.5 { -1 } else { 1 };

    #[expect(
        clippy::cast_possible_truncation,
        reason = "Mercator over at least 2e-6: some 5e5 squares across"
    )]
    let cell = [cell.x as i64, cell.y as i64];

    (cell, [side(at.x - at.x.floor()), side(at.y - at.y.floor())])
}

impl Labels {
    /// Takes new labels (`build`'s: their labels, quad count and curved glyphs). Those that were there already keep
    /// their opacity and what the placement showed of them (held there, see `on_screen::HELD`), the others fade in:
    /// the same label of a tile of another level (as the camera turns or zooms, a tile's level changes), its anchor a
    /// little apart, is matched with the nearest of the set before with the same boxes (`MapLibre`'s cross-tile
    /// index), each once; without it, it faded out as its double faded in (blinking)
    pub fn set(&mut self, labels: Vec<Label>, quads: usize, curved: usize) {
        let n = labels.len();
        let mut before = Before::default();

        let states = self.visible.as_chunks::<4>().0;

        for (((l, &f), &shown), &state) in self.list.iter().zip(&self.fade).zip(&self.targets).zip(states) {
            let key = (
                fade_key(l),
                l.direction != DVec2::ZERO,
                match_cells(l.merc, match_reach(l)).0,
            );

            before.entry(key).or_default().push((l.merc, (f, shown, state)));
        }

        let (fade, (targets, visible)): (Vec<_>, (Vec<_>, Vec<[f32; 4]>)) = labels
            .iter()
            .map(|l| {
                let reach = match_reach(l);
                let (boxes, along) = (fade_key(l), l.direction != DVec2::ZERO);
                let ([cx, cy], [sx, sy]) = match_cells(l.merc, reach);
                // The nearest within reach in the four squares nearest: its square and its place there
                let nearest = [[cx, cy], [cx + sx, cy], [cx, cy + sy], [cx + sx, cy + sy]]
                    .into_iter()
                    .filter_map(|cell| Some((cell, before.get(&(boxes, along, cell))?)))
                    .flat_map(|(cell, candidates)| {
                        candidates
                            .iter()
                            .enumerate()
                            .map(move |(i, (m, _))| (cell, i, m.distance_squared(l.merc)))
                    })
                    .filter(|&(_, _, d)| d <= reach * reach)
                    .min_by(|a, b| a.2.total_cmp(&b.2));

                let (f, shown, state) = nearest
                    .and_then(|(cell, i, _)| before.get_mut(&(boxes, along, cell)).map(|c| c.swap_remove(i).1))
                    .unwrap_or_default();

                (f, (shown, state))
            })
            .unzip();

        self.fade = fade;
        self.targets = targets;
        self.fade_changed = true;
        self.list = labels;
        self.quads = quads;
        // What showed of them too, followed with the camera until the next placement (a city's tiles arriving through
        // a pan, placed anew each time, took most of the frames' placement); what it was placed for kept to follow
        self.visible = visible.into_iter().flatten().collect();
        self.visible.resize(n * 4, 0.0);
        self.glyph_state = vec![0.0; curved * 4];
        self.placed = self.placed.take().map(|(key, _)| (key, Vec::new()));
        self.fresh = true;
        self.pending = None;
        // The texts of the labels before forgotten
        self.shown_texts = ShownTexts::default();
        self.states_changed = true;
    }

    /// How many labels there are
    #[must_use]
    pub fn len(&self) -> usize {
        self.list.len()
    }

    /// Whether there is none
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Whether the layer shows at this zoom (it has quads to draw)
    #[must_use]
    pub fn shows(&self, zoom: f64) -> bool {
        let style = &self.style;

        style.visible && zoom >= style.min_zoom && zoom < style.max_zoom && self.quads > 0
    }

    /// Steps the opacities towards what the placement shows at `now` (ms), `FADE_MS` from one end to the other;
    /// whether any is still on its way (a frame to ask for)
    pub fn step_fade(&mut self, now: f64) -> bool {
        // From the last frame of a fade under way; a fade starting now starts from nothing
        let dt = if self.fading {
            (now - self.faded_at).clamp(0.0, FADE_MS)
        } else {
            0.0
        };
        let step = (dt / FADE_MS) as f32;
        let mut moving = false;

        self.faded_at = now;
        for (opacity, target) in self.fade.iter_mut().zip(&self.targets) {
            for (part, &shown) in target.iter().enumerate() {
                let goal = f32::from(u8::from(shown));
                let next = if opacity[part] < goal {
                    (opacity[part] + step).min(goal)
                } else {
                    (opacity[part] - step).max(goal)
                };

                if next.to_bits() != opacity[part].to_bits() {
                    opacity[part] = next;
                    self.fade_changed = true;
                }
                moving |= (opacity[part] - goal).abs() > f32::EPSILON;
            }
        }
        self.fading = moving;

        moving
    }

    /// Places the labels against the `grid` the layers above left (`full`: worked out anew, else the labels shown
    /// following the camera between two full placements); whether a placement waits for the next frame
    pub fn place(&mut self, scene: &Scene, grid: &mut collisions::BoxGrid, full: bool) -> bool {
        if !self.shows(scene.camera.zoom) {
            self.hide_all();

            return false;
        }

        // Nothing changed since the last placement, or only the camera between two full ones: the same boxes again,
        // the same states or the labels shown laid out for this camera
        let key = PlaceKey::new(scene, &self.style, grid);
        let (same, follow) = match &self.placed {
            Some((last, _)) => (!self.fresh && *last == key, !full && last.same_style(&key)),
            None => (false, false),
        };

        if !same && !follow {
            return self.place_anew(scene, grid, &key);
        }
        for &r in self.placed.iter().flat_map(|(_, boxes)| boxes) {
            grid.insert(r);
        }
        if !same {
            self.place_labels(scene, None, false);
        }

        !same
    }

    /// A placement worked out anew, `key` its key: each label tested against the grid in its order, a label no longer
    /// placed fading out; waits for nothing
    fn place_anew(&mut self, scene: &Scene, grid: &mut collisions::BoxGrid, key: &PlaceKey) -> bool {
        self.begin(key);
        self.go_on(scene, grid, &mut || false);
        self.commit();

        false
    }

    /// Goes on with a placement worked out anew over several frames, the grid as the layers above left it: started if
    /// none is under way (nothing to work out if nothing changed since the last one, its boxes taken again), placed
    /// until `stop` says the time is up; whether it is whole. What it works out shows once committed (`commit`), the
    /// last placement following the camera meanwhile
    pub fn place_step(
        &mut self,
        scene: &Scene,
        grid: &mut collisions::BoxGrid,
        stop: &mut dyn FnMut() -> bool,
    ) -> bool {
        if self.pending.is_none() {
            let key = PlaceKey::new(scene, &self.style, grid);
            let hidden = !self.shows(scene.camera.zoom);
            let same = !hidden && !self.fresh && self.placed.as_ref().is_some_and(|(last, _)| *last == key);

            if hidden || same {
                for &r in self.placed.iter().filter(|_| same).flat_map(|(_, boxes)| boxes) {
                    grid.insert(r);
                }
                self.pending = Some(Pending {
                    key,
                    next: None,
                    visible: Vec::new(),
                    glyph_state: Vec::new(),
                    boxes: Vec::new(),
                    moved: false,
                    same,
                    hidden,
                });

                return true;
            }
            self.begin(&key);
        }

        self.go_on(scene, grid, stop)
    }

    /// Shows the placement worked out (`place_step`) once whole: what shows now is what the labels fade towards, a
    /// label no longer placed keeping its last state while it fades out (taking no room); one still under way is kept
    pub fn commit(&mut self) {
        let Some(pending) = self.pending.take() else {
            return;
        };

        if pending.next.is_some() {
            self.pending = Some(pending);

            return;
        }
        if pending.hidden {
            self.hide_all();

            return;
        }
        if pending.same {
            return;
        }

        self.previous = std::mem::replace(&mut self.visible, pending.visible);
        self.glyph_state = pending.glyph_state;
        for (((state, last), target), fade) in self
            .visible
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(self.previous.as_chunks::<4>().0)
            .zip(&mut self.targets)
            .zip(&self.fade)
        {
            let bits = state[0] as u32;

            *target = [bits & on_screen::TEXT != 0, bits & on_screen::ICON != 0];
            if bits == 0 && (fade[0] > 0.0 || fade[1] > 0.0) {
                *state = *last;
            }
        }
        self.states_changed |= self.visible != self.previous;
        self.placed = Some((pending.key, pending.boxes));
        self.fresh = false;
    }

    /// Forgets a placement left under way (`place_step`): the next starts anew
    pub fn forget_placement(&mut self) {
        self.pending = None;
    }

    /// Starts a placement worked out anew of key `key`: its states from nothing, the curved glyphs' from the last
    fn begin(&mut self, key: &PlaceKey) {
        let moved = self.anew.replace(*key).is_some_and(|last| !last.same_camera(key));
        // The buffer of the placement before the last reused for the new states
        let mut visible = std::mem::take(&mut self.previous);

        self.shown_texts.clear();
        visible.clear();
        visible.resize(self.visible.len(), 0.0);
        self.pending = Some(Pending {
            key: *key,
            next: Some(0),
            visible,
            glyph_state: self.glyph_state.clone(),
            boxes: Vec::with_capacity(self.placed.as_ref().map_or(0, |(_, b)| b.len())),
            moved,
            same: false,
            hidden: false,
        });
    }

    /// Places the labels of the placement under way until `stop` says the time is up; whether it is whole
    fn go_on(&mut self, scene: &Scene, grid: &mut collisions::BoxGrid, stop: &mut dyn FnMut() -> bool) -> bool {
        let Some(mut pending) = self.pending.take() else {
            return true;
        };

        if let Some(from) = pending.next {
            pending.next = self.place_range(
                scene,
                (
                    Some(&mut Room {
                        grid,
                        boxes: &mut pending.boxes,
                    }),
                    pending.moved,
                ),
                (&mut pending.visible, &mut pending.glyph_state),
                (from, stop),
            );
        }

        let whole = pending.next.is_none();

        self.pending = Some(pending);

        whole
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A label at a Mercator point, its text box `wide` pixels across, along a line or not
    fn label(x: f64, wide: f32, along: bool) -> Label {
        Label {
            merc: DVec2::new(x, 0.5),
            rect: [-wide / 2.0, -5.0, wide / 2.0, 5.0],
            icon: [0.0; 4],
            flags: flag::TEXT,
            direction: if along { DVec2::X } else { DVec2::ZERO },
            size: [[0.0; 4], [1.0; 4]],
            icon_size: [[0.0; 4], [1.0; 4]],
            height: 0.0,
            path: Vec::new(),
            path_anchor: 0,
            glyphs: Vec::new(),
            text: 0,
            repeat: 0.0,
        }
    }

    #[test]
    fn a_label_of_a_tile_of_another_level_keeps_its_opacity() {
        let mut labels = Labels::default();

        labels.set(vec![label(0.5, 40.0, false), label(0.6, 30.0, true)], 2, 0);
        labels.fade = vec![[1.0; 4], [0.8; 4]];

        // A level up: the point a few metres apart, the line's middle some hundreds of metres along; another text
        // (another box) at the first's place fades in
        labels.set(
            vec![
                label(0.5 + 3e-7, 40.0, false),
                label(0.6 + 1e-5, 30.0, true),
                label(0.5, 50.0, false),
            ],
            3,
            0,
        );

        assert_eq!(labels.fade, vec![[1.0; 4], [0.8; 4], [0.0; 4]]);

        // Too far to be the same: faded in
        labels.set(vec![label(0.5 + 1e-5, 40.0, false)], 1, 0);

        assert_eq!(labels.fade, vec![[0.0; 4]]);
    }

    #[test]
    fn a_label_is_matched_across_the_squares_it_is_looked_for_in() {
        let mut labels = Labels::default();

        // Just before a square's edge (2e-6 wide for a point), then just past it, on either side
        labels.set(
            vec![label(0.5 - 2e-7, 40.0, false), label(0.7 + 2e-7, 40.0, false)],
            2,
            0,
        );
        labels.fade = vec![[1.0; 4], [0.6; 4]];
        labels.set(
            vec![label(0.5 + 3e-7, 40.0, false), label(0.7 - 3e-7, 40.0, false)],
            2,
            0,
        );

        assert_eq!(labels.fade, vec![[1.0; 4], [0.6; 4]]);
    }

    #[test]
    fn a_label_matched_keeps_what_the_placement_showed_of_it() {
        let mut labels = Labels::default();

        labels.set(vec![label(0.5, 40.0, false), label(0.6, 30.0, false)], 2, 0);
        labels.fade = vec![[1.0; 4], [0.0; 4]];
        labels.targets = vec![[true, false], [false; 2]];

        // The first again a tile of another level, a new one: held until placed, the new one not shown yet
        labels.set(vec![label(0.5 + 3e-7, 40.0, false), label(0.7, 30.0, false)], 2, 0);

        assert_eq!(labels.targets, vec![[true, false], [false; 2]]);
    }

    #[test]
    fn a_label_is_matched_only_with_one_of_its_own_layer_and_text() {
        let mut labels = Labels::default();
        // The same place and the same boxes, two layers' labels (a place's name and its bus stop, say)
        let of = |text: u32| Label {
            text,
            ..label(0.5, 40.0, false)
        };

        labels.set(vec![of(1), of(2)], 2, 0);
        labels.fade = vec![[1.0; 4], [0.0; 4]];
        labels.targets = vec![[true, false], [false; 2]];

        // Listed the other way round: each keeps its own state, not the first one's at that place
        labels.set(vec![of(2), of(1)], 2, 0);

        assert_eq!(labels.fade, vec![[0.0; 4], [1.0; 4]]);
        assert_eq!(labels.targets, vec![[false; 2], [true, false]]);
    }

    #[test]
    fn a_label_shown_is_held_while_the_camera_moves_only() {
        let mut camera = Camera::new(2.35, 48.85, 16.0);

        camera.width = 800.0;
        camera.height = 600.0;

        // A label at the center of the screen: its box [380, 295, 420, 305]
        let mut labels = Labels::default();

        labels.set(
            vec![Label {
                merc: camera.center,
                ..label(0.0, 40.0, false)
            }],
            1,
            0,
        );

        let mut place = |camera: &Camera, taken: Option<collisions::Rect>| {
            let view = camera.view();
            let scene = Scene {
                camera,
                view: &view,
                relief: None,
                copies: &[],
            };
            let mut grid = collisions::BoxGrid::new(camera.width, camera.height);

            if let Some(r) = taken {
                grid.insert(r);
            }
            labels.place(&scene, &mut grid, true);

            labels.targets[0][0]
        };

        assert!(place(&camera, None));

        // The camera a little further, a box 3 pixels over it taken by a layer above: shown, held
        camera.center.x += 1e-12;

        assert!(place(&camera, Some([300.0, 280.0, 500.0, 298.0])));

        // The camera still, another box as far over it: placed at its size, hidden
        assert!(!place(&camera, Some([310.0, 280.0, 500.0, 298.0])));
    }

    #[test]
    fn a_camera_turned_orthographic_where_it_stands_places_the_labels_again() {
        let mut camera = Camera::new(2.35, 48.85, 16.0);

        camera.width = 800.0;
        camera.height = 600.0;
        camera.pitch = 60.0;

        // A label some 200 pixels north of the center: elsewhere on the screen through parallel rays
        let north = Label {
            merc: camera.center - DVec2::new(0.0, 200.0 / camera.world_size()),
            ..label(0.0, 40.0, false)
        };
        let boxes = |labels: &mut Labels, camera: &Camera| {
            let view = camera.view();
            let scene = Scene {
                camera,
                view: &view,
                relief: None,
                copies: &[],
            };

            labels.place(&scene, &mut collisions::BoxGrid::new(800.0, 600.0), true);

            labels.placed.as_ref().map(|(_, boxes)| boxes.clone())
        };
        let mut labels = Labels::default();

        labels.set(vec![north], 1, 0);

        let perspective = boxes(&mut labels, &camera);

        camera.orthographic = true;

        let again = boxes(&mut labels, &camera);

        assert_ne!(again, perspective);

        // As if it had always been so
        labels.placed = None;
        assert_eq!(again, boxes(&mut labels, &camera));
    }

    #[test]
    fn a_placement_over_several_frames_is_the_placement_at_once_shown_when_whole() {
        let mut camera = Camera::new(2.35, 48.85, 16.0);

        camera.width = 800.0;
        camera.height = 600.0;

        // 300 labels over the screen, many over each other (a pixel some 3e-8 of Mercator at zoom 16)
        let pixel = 1.0 / (512.0 * 2f64.powi(16));
        let set = || {
            (0..300)
                .map(|i| {
                    let (x, y) = (f64::from((i * 37) % 700) - 350.0, f64::from((i * 53) % 500) - 250.0);

                    Label {
                        merc: camera.center + DVec2::new(x, y) * pixel,
                        ..label(0.0, 20.0 + f32::from(u8::try_from(i % 40).unwrap_or(0)), i % 3 == 0)
                    }
                })
                .collect::<Vec<_>>()
        };
        let view = camera.view();
        let scene = Scene {
            camera: &camera,
            view: &view,
            relief: None,
            copies: &[],
        };
        let (mut at_once, mut stepped) = (Labels::default(), Labels::default());

        at_once.set(set(), 300, 0);
        stepped.set(set(), 300, 0);
        at_once.place(&scene, &mut collisions::BoxGrid::new(800.0, 600.0), true);

        // Out of time at every look: a few labels a step, nothing shown before the end
        let mut grid = collisions::BoxGrid::new(800.0, 600.0);
        let mut steps = 1;

        while !stepped.place_step(&scene, &mut grid, &mut || true) {
            assert!(stepped.visible.iter().all(|&v| v == 0.0));
            steps += 1;
        }
        stepped.commit();

        assert!(steps > 5);
        assert!(at_once.targets.iter().any(|t| t[0]) && at_once.targets.iter().any(|t| !t[0]));
        assert_eq!(stepped.targets, at_once.targets);
        assert_eq!(stepped.visible, at_once.visible);
        assert_eq!(stepped.glyph_state, at_once.glyph_state);

        // Nothing changed since: the same boxes taken again, nothing to work out
        let mut again = collisions::BoxGrid::new(800.0, 600.0);

        assert!(stepped.place_step(&scene, &mut again, &mut || true));
        stepped.commit();
        assert_eq!(again.fingerprint(), grid.fingerprint());
        assert_eq!(stepped.visible, at_once.visible);
    }

    #[test]
    fn new_labels_while_the_camera_moves_keep_what_showed_of_those_there_already() {
        let mut camera = Camera::new(2.35, 48.85, 16.0);

        camera.width = 800.0;
        camera.height = 600.0;

        let pixel = 1.0 / (512.0 * 2f64.powi(16));
        let at = |x: f64| Label {
            merc: camera.center + DVec2::new(x, 0.0) * pixel,
            ..label(0.0, 40.0, false)
        };
        let view = camera.view();
        let scene = Scene {
            camera: &camera,
            view: &view,
            relief: None,
            copies: &[],
        };
        let mut labels = Labels::default();

        labels.set(vec![at(-100.0)], 1, 0);
        labels.place(&scene, &mut collisions::BoxGrid::new(800.0, 600.0), true);
        assert!(labels.targets[0][0]);

        // A tile's new labels: the one there already shows as it did, following the camera; the new one waits for the
        // next placement
        labels.set(vec![at(-100.0), at(100.0)], 2, 0);
        labels.place(&scene, &mut collisions::BoxGrid::new(800.0, 600.0), false);
        assert_ne!(labels.visible[0], 0.0);
        assert_eq!(labels.visible[4], 0.0);

        // The next placement places both, the camera as it was
        labels.place(&scene, &mut collisions::BoxGrid::new(800.0, 600.0), true);
        assert!(labels.targets[0][0] && labels.targets[1][0]);
    }
}
