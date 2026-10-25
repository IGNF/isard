//! Symbol layer: text labels at points, drawn from signed distance field glyphs (in the format of `MapLibre`'s
//! glyph ranges), with a halo, and their icons (a style's sprite, the application's images). The page shapes the text
//! (`glyphs.ts`: lines, wrapping, anchors), lays the icons out (`icons.ts`: anchors, stretched to the text) and keeps
//! both atlases; the engine places the labels (in full every 300 ms while the camera moves, the labels shown following
//! it in between, as `MapLibre`'s), every symbol layer sharing one collision grid from the top
//! layer down (a label's text and icon showing only where nothing placed before them does, as `MapLibre`'s
//! `*-allow-overlap`, `*-ignore-placement` and `*-optional` say), and draws each glyph and icon as an instanced quad
//! facing the screen. In relief a label stands on the ground, and the hills hide it; a layer `occluded` is hidden by
//! the buildings before it on a flat map too; on the globe, a label past its horizon is not placed.
//!
//! The atlas has pages of one size (the layers of a texture array), so it never runs out: the atlas coordinates of a
//! glyph count its page's rows first (`v + page × height`, as if the pages were stacked), and the shader takes the
//! page back from them. Glyphs already placed keep their coordinates when a page is added.
//!
//! Submodules:
//! - `shaders`: the program, a glyph or an icon per instanced quad;
//! - `build`: the page's arrays turned into labels, their table and their quads;
//! - `placement`: where each label lands on screen and what of it fits in the collision grid;
//! - `atlas`: the glyph and icon atlases shared by the symbol layers.

pub(crate) mod atlas;
mod build;
mod placement;
mod shaders;
mod visibility;

use crate::engine::Engine;
use crate::layer::{Frame, Layer};
use crate::render::drape::Drape;
use crate::render::features::{stops, stops_of};
use crate::render::gl::{self, DepthState, Objects, TABLE_WIDTH as WIDTH, Table, bytes, unit};
use crate::render::overlay::Overlay;
use build::{Built, build};
use geo::collision;
use glam::DVec2;
use glow::HasContext;
use placement::{Curve, PlaceKey, Room};
use shaders::{FRAGMENT, UNIFORMS, VERTEX};
use visibility::Visibility;
use wasm_bindgen::prelude::*;

/// Floats per quad from the page: label, rect (x, y, w, h, CSS pixels from the anchor at the shaped size), atlas rect
/// (u0, v0, u1, v1, texels; for a glyph, v counts the rows of the pages before the glyph's), font scale (shaped size /
/// 24; an icon: -1, or -2 for a signed distance field), turn about the anchor (radians, clockwise; icons)
pub const QUAD_FLOATS: usize = 11;
/// Floats per label from the page: fill RGBA, halo RGBA, halo width (CSS pixels), flags (`flag`), direction (Mercator;
/// 0, 0: none), the text's scale as zoom stops (four zooms, four values: displayed size over shaped size), the icon's
/// box (CSS pixels from the anchor at its shaped size), its color (RGBA, its opacity in alpha) and scale as zoom stops,
/// its height over the ground (metres: a label on a building's floor or roof)
pub const LABEL_FLOATS: usize = 37;
const LABELS_UNIT: u32 = unit::OWN[0];
const VISIBLE_UNIT: u32 = unit::OWN[1];
const ATLAS_UNIT: u32 = unit::OWN[2];
const ICONS_UNIT: u32 = unit::OWN[3];
const GLYPHS_UNIT: u32 = unit::OWN[4];
const FADE_UNIT: u32 = unit::OWN[5];
/// Milliseconds for a label to fade in or out (`MapLibre`'s `fadeDuration`)
const FADE_MS: f64 = 300.0;
/// Texels per label in the table: offset, fill, halo, halo width, icon color
const TEXELS: usize = 5;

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
    /// It has a text, an icon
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
}

/// While the layers change with the view still (their tiles coming: `Frame::changes`), the labels' visibility read
/// again at most this often (ms): a building that came after the last read hides labels too. A map left still reads
/// nothing, nor do the frames a read asks for (on a slow GPU they would keep reading); a moving one reads after its
/// placements only (a read can wait on the GPU)
const REREAD_MS: f64 = 500.0;

/// Labels are pulled towards the camera by this fraction of their distance (on the relief, on a roof)
const DEPTH_BIAS: f64 = 0.01;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Quad {
    label: u32,
    rect: [f32; 4],
    uv: [f32; 4],
    scale: f32,
    angle: f32,
}

struct Label {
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
}

/// Layer-wide style
#[derive(Clone, Copy)]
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

/// A symbol layer: labels (text and icon quads from the glyph and icon atlases), placed against the collision grid
/// shared by the symbol layers, their state uploaded to a texture the shader reads
pub struct SymbolLayer {
    /// Layer-wide style, set by `setSymbolLayer`
    pub style: SymbolStyle,
    overlay: Overlay,
    uniforms: [Option<glow::UniformLocation>; 11],
    vao: glow::VertexArray,
    quads: glow::Buffer,
    quad_count: i32,
    /// Per label: offset, fill, halo, halo width, icon color (5 texels); its state this frame (`visible`). Kept from one set of
    /// labels to the next while they fit (`gl::Table`): new labels come several times a second while the map moves
    labels_table: Table,
    visible_table: Table,
    /// Per glyph of the curved texts, this frame: its offset from its anchor (CSS pixels) and its angle (radians,
    /// clockwise)
    glyphs_table: Table,
    glyph_state: Vec<f32>,
    /// Per label: its text's and its icon's opacity now (0 to 1, fading towards whether the placement shows them),
    /// and those the placement shows; the time of the last step (ms), whether the opacities moved since the upload
    fade: Vec<[f32; 4]>,
    targets: Vec<[bool; 2]>,
    fade_table: Table,
    faded_at: f64,
    /// Whether an opacity was still on its way at the last step (else the next starts from nothing: a map left idle a
    /// while does not jump to the end of a fade)
    fading: bool,
    fade_uploaded: bool,
    redraw: std::rc::Rc<dyn Fn()>,
    /// What placing a curved text works with, kept from one label and one placement to the next
    curve: Curve,
    labels: Vec<Label>,
    /// Per label, this frame: what shows and turns (`shown`), angle on screen (radians, clockwise), text scale, icon
    /// scale
    visible: Vec<f32>,
    /// The states of the placement before, to tell whether they changed (a buffer kept between placements)
    previous: Vec<f32>,
    /// What the last placement depended on (`PlaceKey`), and the boxes it took in the collision grid: an unchanged
    /// placement takes them again without working anything out
    placed: Option<(PlaceKey, Vec<collision::Rect>)>,
    /// The state texture holds `visible` (no upload needed)
    uploaded: bool,
    origin: DVec2,
    min: DVec2,
    max: DVec2,
    drape: Drape,
    /// The labels hidden by the solid scene, for the placement (`occluded`)
    occlusion: Occlusion,
}

/// The labels' visibility read back for the placement (`occluded`)
#[derive(Default)]
struct Occlusion {
    /// The pass reading it, made at its first read
    visibility: Option<Visibility>,
    /// The labels found hidden (none known: every one may show), whether that changed since the last placement and
    /// whether the next frame reads it again (after each placement)
    hidden: Vec<bool>,
    changed: bool,
    read: bool,
    /// The labels the read in flight covers (`fade_key`): read again if they were set again meanwhile
    read_keys: Vec<[u64; 6]>,
    /// When the last read began (ms), the layers' changes then (`Frame::changes`) and the view of the last frame: read
    /// again every `REREAD_MS` while the layers change with the view still
    read_at: f64,
    read_changes: u64,
    view: [u64; 5],
}

/// What tells a label from one set of labels to the next: its anchor and its text's box
fn fade_key(label: &Label) -> [u64; 6] {
    [
        label.merc.x.to_bits(),
        label.merc.y.to_bits(),
        u64::from(label.rect[0].to_bits()),
        u64::from(label.rect[1].to_bits()),
        u64::from(label.rect[2].to_bits()),
        u64::from(label.rect[3].to_bits()),
    ]
}

impl SymbolLayer {
    /// An empty layer: no label until `set_labels`; `redraw` asks for the frames of its labels' fading
    pub fn new(gl: &glow::Context, redraw: &std::rc::Rc<dyn Fn()>) -> Result<Self, String> {
        // Everything created is deleted again if a step fails
        let mut objects = Objects::new(gl);
        let overlay = Overlay::new(&mut objects, gl, &[VERTEX], &[FRAGMENT])?;
        let program = overlay.program;
        let vao = objects.vertex_array()?;
        let quads = objects.buffer()?;
        let labels_table = Table::new(gl, glow::RGBA32F, 0)?;

        objects.adopt_texture(labels_table.texture);

        let visible_table = Table::new(gl, glow::RGBA32F, 0)?;

        objects.adopt_texture(visible_table.texture);

        let glyphs_table = Table::new(gl, glow::RGBA32F, 0)?;

        objects.adopt_texture(glyphs_table.texture);

        let fade_table = Table::new(gl, glow::RGBA32F, 0)?;

        objects.adopt_texture(fade_table.texture);
        // SAFETY: state setup of objects just created on a live context
        unsafe {
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(quads));

            let stride = size_of::<Quad>() as i32;

            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_i32(0, 1, glow::UNSIGNED_INT, stride, 0);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(1, 4, glow::FLOAT, false, stride, 4);
            gl.enable_vertex_attrib_array(2);
            gl.vertex_attrib_pointer_f32(2, 4, glow::FLOAT, false, stride, 20);
            gl.enable_vertex_attrib_array(3);
            gl.vertex_attrib_pointer_f32(3, 1, glow::FLOAT, false, stride, 36);
            gl.enable_vertex_attrib_array(4);
            gl.vertex_attrib_pointer_f32(4, 1, glow::FLOAT, false, stride, 40);
            for location in 0..5 {
                gl.vertex_attrib_divisor(location, 1);
            }
            gl.bind_vertex_array(None);
        }
        objects.keep();

        let uniforms = gl::uniforms(gl, program, UNIFORMS);

        gl::sampler_units(
            gl,
            program,
            &[
                (uniforms[2].as_ref(), LABELS_UNIT),
                (uniforms[3].as_ref(), VISIBLE_UNIT),
                (uniforms[4].as_ref(), ATLAS_UNIT),
                (uniforms[7].as_ref(), ICONS_UNIT),
                (uniforms[9].as_ref(), GLYPHS_UNIT),
                (uniforms[10].as_ref(), FADE_UNIT),
            ],
        );

        Ok(Self {
            style: SymbolStyle {
                size: [[0.0; 4], [1.0; 4]],
                opacity: [[0.0; 4], [1.0; 4]],
                min_zoom: 0.0,
                max_zoom: 24.0,
                visible: true,
                occluded: false,
            },
            overlay,
            uniforms,
            vao,
            quads,
            quad_count: 0,
            labels_table,
            visible_table,
            glyphs_table,
            glyph_state: Vec::new(),
            fade: Vec::new(),
            targets: Vec::new(),
            fade_table,
            faded_at: 0.0,
            fading: false,
            fade_uploaded: true,
            redraw: redraw.clone(),
            curve: Curve::default(),
            labels: Vec::new(),
            visible: Vec::new(),
            previous: Vec::new(),
            placed: None,
            uploaded: false,
            origin: DVec2::ZERO,
            min: DVec2::ZERO,
            max: DVec2::ZERO,
            drape: Drape::new(),
            occlusion: Occlusion::default(),
        })
    }

    /// Replaces the labels: anchors (Mercator, interleaved), their boxes (4 floats each), styles (`LABEL_FLOATS` each),
    /// glyph quads (`QUAD_FLOATS` each) and the lines of their curved texts (`paths`, see `build`)
    pub fn set_labels(
        &mut self,
        gl: &glow::Context,
        anchors: &[f64],
        boxes: &[f32],
        styles: &[f32],
        quads: &[f32],
        paths: &[f64],
    ) -> Result<(), String> {
        let Built {
            labels,
            table,
            quads: data,
            min,
            max,
            origin,
            curved,
        } = build(anchors, boxes, styles, quads, paths);
        let n = labels.len();
        let rows = gl::table_rows(n * TEXELS);
        // Larger tables first if they do not fit: if one cannot be made, the layer keeps its labels
        let labels_table = self.labels_table.prepare(gl, n * TEXELS)?;
        // The tables made so far deleted if a later one cannot be
        let undo = |made: &[Option<(glow::Texture, usize)>]| {
            for (texture, _) in made.iter().flatten() {
                // SAFETY: a texture just made, not used
                unsafe { gl.delete_texture(*texture) };
            }
        };
        let visible_table = self
            .visible_table
            .prepare(gl, n)
            .inspect_err(|_| undo(&[labels_table]))?;
        let glyphs_table = self
            .glyphs_table
            .prepare(gl, curved)
            .inspect_err(|_| undo(&[labels_table, visible_table]))?;
        let fade_table = self
            .fade_table
            .prepare(gl, n)
            .inspect_err(|_| undo(&[labels_table, visible_table, glyphs_table]))?;

        self.labels_table.replace(gl, labels_table);
        self.visible_table.replace(gl, visible_table);
        self.glyphs_table.replace(gl, glyphs_table);
        self.fade_table.replace(gl, fade_table);

        // The labels that were there already keep their opacity (labels come again as tiles load: no blinking), the
        // others fade in; and those hidden by the solid scene stay so (shown again until the next read, they would
        // blink)
        let hidden = |i: usize| self.occlusion.hidden.get(i).copied().unwrap_or(false);
        let before: std::collections::HashMap<_, ([f32; 4], bool)> = self
            .labels
            .iter()
            .zip(&self.fade)
            .enumerate()
            .map(|(i, (l, &f))| (fade_key(l), (f, hidden(i))))
            .collect();
        let (fade, hidden) = labels
            .iter()
            .map(|l| before.get(&fade_key(l)).copied().unwrap_or_default())
            .unzip();

        (self.fade, self.occlusion.hidden) = (fade, hidden);
        self.targets = vec![[false; 2]; n];
        self.fade_uploaded = false;
        // SAFETY: uploads into objects owned by this layer
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(self.labels_table.texture));
            gl::upload_table(gl, bytes(&table), rows * WIDTH, glow::RGBA, glow::FLOAT, 16);
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.quads));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&data), glow::STATIC_DRAW);
        }
        (self.min, self.max, self.origin) = (min, max, origin);
        self.labels = labels;
        self.visible = vec![0.0; n * 4];
        self.glyph_state = vec![0.0; curved * 4];
        self.placed = None;
        self.uploaded = false;
        self.quad_count = data.len() as i32;
        self.drape.delete(gl);
        self.drape = Drape::new();

        Ok(())
    }

    /// Steps the opacities towards what the placement shows, `FADE_MS` from one end to the other; whether any is still
    /// on its way (a frame asked for)
    fn step_fade(&mut self) -> bool {
        let now = crate::js::now();
        // From the last frame of a fade under way; a fade starting now starts from nothing
        let dt = if self.fading {
            (now - self.faded_at).clamp(0.0, FADE_MS)
        } else {
            0.0
        };
        let step = (dt / FADE_MS) as f32;
        let mut moving = false;

        self.faded_at = now;
        for (f, t) in self.fade.iter_mut().zip(&self.targets) {
            for (part, &shown) in t.iter().enumerate() {
                let goal = f32::from(u8::from(shown));
                let next = if f[part] < goal {
                    (f[part] + step).min(goal)
                } else {
                    (f[part] - step).max(goal)
                };

                if next.to_bits() != f[part].to_bits() {
                    f[part] = next;
                    self.fade_uploaded = false;
                }
                moving |= (f[part] - goal).abs() > f32::EPSILON;
            }
        }
        self.fading = moving;

        moving
    }

    fn shows(&self, zoom: f64) -> bool {
        self.style.visible && zoom >= self.style.min_zoom && zoom < self.style.max_zoom && self.quad_count > 0
    }

    /// Takes the labels' visibility read back (a change asks a frame, placed anew at once on a still map), then reads it
    /// again after a placement, or now and then while the view stays still (`REREAD_MS`); the labels' table and the
    /// scene's depth still bound (`draw`). None known without the scene's depth
    fn update_hidden(&mut self, frame: &Frame, scene: bool) {
        let o = &mut self.occlusion;

        if !scene {
            o.changed |= !o.hidden.is_empty();
            o.hidden.clear();

            return;
        }
        if o.visibility.is_none() {
            o.visibility = Visibility::new(frame.gl, LABELS_UNIT).ok();
        }

        let Some(visibility) = o.visibility.as_mut() else {
            return;
        };

        if let Some(hidden) = visibility.poll(frame.gl) {
            // Of labels set since: read again
            let same = o.read_keys.len() == self.labels.len()
                && o.read_keys.iter().zip(&self.labels).all(|(k, l)| *k == fade_key(l));

            o.read |= !same;
            if same && hidden != o.hidden {
                o.hidden = hidden;
                o.changed = true;
            }
        }
        // A change of visibility waiting for its full placement: a frame asked for (a still map places in full at once)
        if o.changed {
            (self.redraw)();
        }

        let now = crate::js::now();
        let c = frame.camera;
        // Exactly the same view: nothing moved
        let view = [c.center.x, c.center.y, c.zoom, c.bearing, c.pitch].map(f64::to_bits);

        // The layers changed since the last read, the view still: read again, frames asked for until it is time
        if self.style.occluded && view == o.view && frame.changes != o.read_changes {
            o.read |= now - o.read_at >= REREAD_MS;
            (self.redraw)();
        }
        o.view = view;
        // A read of labels set since in flight: this one once it is done
        if o.read && visibility.request(frame, self.origin, (DEPTH_BIAS, &self.drape), self.labels.len()) {
            o.read = false;
            o.read_at = now;
            o.read_changes = frame.changes;
            o.read_keys = self.labels.iter().map(fade_key).collect();
        }
        // Polled on the next frames until the GPU is past it
        if visibility.waiting() {
            (self.redraw)();
        }
    }

    /// A placement worked out anew, `key` its key: each label tested against the grid in its order, a label no longer
    /// placed fading out; the labels' visibility read again after it if `reread` (not after a placement made for a
    /// change of visibility: it would be the same); waits for nothing (`Layer::place`)
    fn place_anew(&mut self, frame: &Frame, grid: &mut collision::Grid, key: PlaceKey, reread: bool) -> bool {
        // The states of the last placement kept aside, its buffer reused for the new ones
        std::mem::swap(&mut self.visible, &mut self.previous);
        self.visible.clear();
        self.visible.resize(self.previous.len(), 0.0);

        let mut boxes = self.placed.take().map(|(_, b)| b).unwrap_or_default();

        boxes.clear();
        self.place_labels(
            frame,
            Some(&mut Room {
                grid,
                boxes: &mut boxes,
            }),
        );

        // What shows now is what the labels fade towards; a label no longer placed keeps its last state while it
        // fades out (taking no room)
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

            *target = [bits & placement::TEXT != 0, bits & placement::ICON != 0];
            if bits == 0 && (fade[0] > 0.0 || fade[1] > 0.0) {
                *state = *last;
            }
        }
        self.uploaded &= self.visible == self.previous;
        self.placed = Some((key, boxes));
        self.occlusion.read |= reread && self.style.occluded;

        false
    }
}

impl Layer for SymbolLayer {
    fn above_shadows(&self) -> bool {
        true
    }

    fn wants_scene_depth(&self) -> bool {
        self.style.occluded
    }

    fn place(&mut self, frame: &Frame, grid: &mut collision::Grid, full: bool) -> bool {
        if !self.shows(frame.camera.zoom) {
            self.hide_all();

            return false;
        }

        // Nothing changed since the last placement, or only the camera between two full ones: the same boxes again,
        // the same states or the labels shown laid out for this camera
        let key = PlaceKey::new(frame, &self.style, grid);
        let (same, follow) = match &self.placed {
            Some((last, _)) => (*last == key, !full && last.same_style(&key)),
            None => (false, false),
        };

        // Labels found hidden or shown again by the solid scene: placed anew at the next full placement, without reading
        // their visibility again (it would be the same: no placement after placement)
        if full && std::mem::take(&mut self.occlusion.changed) {
            return self.place_anew(frame, grid, key, false);
        }
        if !same && !follow {
            return self.place_anew(frame, grid, key, true);
        }
        for &r in self.placed.iter().flat_map(|(_, boxes)| boxes) {
            grid.insert(r);
        }
        if !same {
            self.place_labels(frame, None);
        }

        !same
    }

    fn draw(&mut self, frame: &Frame) -> bool {
        let &Frame {
            gl,
            camera,
            pixel_ratio,
            relief,
            glyphs,
            icons,
            scene_depth,
            ..
        } = frame;

        if (glyphs.is_none() && icons.is_none()) || !self.shows(camera.zoom) {
            return false;
        }
        if let Some((source, _)) = relief {
            let pad = DVec2::splat(1e-6);

            self.drape.update(gl, self.min - pad, self.max + pad, source);
        }
        if self.step_fade() {
            (self.redraw)();
        }
        if !self.fade_uploaded {
            // SAFETY: binding the opacity texture owned by this layer, for the upload inside its storage
            unsafe { gl.bind_texture(glow::TEXTURE_2D, Some(self.fade_table.texture)) };
            gl::upload_table(gl, bytes(&self.fade), self.fade.len(), glow::RGBA, glow::FLOAT, 16);
            self.fade_uploaded = true;
        }
        if !self.uploaded {
            // The states changed: one upload
            // SAFETY: binding the state texture owned by this layer, for the upload inside its storage
            unsafe { gl.bind_texture(glow::TEXTURE_2D, Some(self.visible_table.texture)) };
            gl::upload_table(gl, bytes(&self.visible), self.labels.len(), glow::RGBA, glow::FLOAT, 16);
            if !self.glyph_state.is_empty() {
                // SAFETY: binding the glyph texture owned by this layer, for the upload inside its storage
                unsafe { gl.bind_texture(glow::TEXTURE_2D, Some(self.glyphs_table.texture)) };
                gl::upload_table(
                    gl,
                    bytes(&self.glyph_state),
                    self.glyph_state.len() / 4,
                    glow::RGBA,
                    glow::FLOAT,
                    16,
                );
            }
            self.uploaded = true;
        }

        let [ratio, atlas_size_u, _, _, _, opacity, icon_size_u, _, night, _, _] = &self.uniforms;
        // Hidden by the placement when the solid scene's depth is there (its visibility read back, the labels fading as
        // they are hidden or shown again), else cut by the depth test
        let behind = scene_depth.filter(|_| self.style.occluded);
        let atlas_size = glyphs.map_or((1, 1), |g| g.1);
        let icon_size = icons.map_or((1, 1), |i| i.1);

        self.overlay.begin(frame, self.origin, DEPTH_BIAS, &self.drape);
        // SAFETY: draw with objects owned by this layer and the engine's glyph atlas
        unsafe {
            gl.uniform_1_f32(ratio.as_ref(), pixel_ratio as f32);
            gl.uniform_2_f32(atlas_size_u.as_ref(), atlas_size.0 as f32, atlas_size.1 as f32);
            gl.uniform_1_f32(opacity.as_ref(), stops(&self.style.opacity, camera.zoom) as f32);
            gl.uniform_2_f32(icon_size_u.as_ref(), icon_size.0 as f32, icon_size.1 as f32);
            gl.uniform_1_f32(night.as_ref(), frame.night);
            // The sampler units are set once, by `SymbolLayer::new`
            for (unit, target, texture) in [
                (LABELS_UNIT, glow::TEXTURE_2D, Some(self.labels_table.texture)),
                (VISIBLE_UNIT, glow::TEXTURE_2D, Some(self.visible_table.texture)),
                (ATLAS_UNIT, glow::TEXTURE_2D_ARRAY, glyphs.map(|g| g.0)),
                (ICONS_UNIT, glow::TEXTURE_2D, icons.map(|i| i.0)),
                (GLYPHS_UNIT, glow::TEXTURE_2D, Some(self.glyphs_table.texture)),
                (FADE_UNIT, glow::TEXTURE_2D, Some(self.fade_table.texture)),
                // For the visibility pass after the draw (`update_hidden`)
                (unit::SCENE_DEPTH, glow::TEXTURE_2D, behind),
            ] {
                gl.active_texture(glow::TEXTURE0 + unit);
                gl.bind_texture(target, texture);
            }
            gl.active_texture(glow::TEXTURE0);

            let _depth = DepthState::over_ground(gl, relief.is_some() || (self.style.occluded && behind.is_none()));

            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, self.quad_count);
            gl.bind_vertex_array(None);
        }
        self.update_hidden(frame, behind.is_some());

        false
    }

    fn delete(&mut self, gl: &glow::Context) {
        if let Some(mut visibility) = self.occlusion.visibility.take() {
            visibility.delete(gl);
        }
        self.overlay.delete(gl, self.vao, self.quads);
        self.labels_table.delete(gl);
        self.visible_table.delete(gl);
        self.glyphs_table.delete(gl);
        self.fade_table.delete(gl);
        self.drape.delete(gl);
    }
}

#[wasm_bindgen]
impl Engine {
    /// An empty symbol layer
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when a WebGL object cannot be created or a shader fails to compile (the error carries its
    /// info log)
    #[wasm_bindgen(js_name = addSymbols)]
    pub fn add_symbols(&mut self) -> Result<u32, JsValue> {
        let layer = SymbolLayer::new(&self.gl, &self.redraw)?;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// Labels of a symbol layer, shaped by the page: anchors (Mercator, interleaved), their texts' boxes (min x, min y,
    /// max x, max y, CSS pixels from the anchor), styles (37 floats each, see `LABEL_FLOATS`), glyph and icon quads
    /// (11 floats each, see `QUAD_FLOATS`) and the lines their curved texts follow (`paths`: for each label, its number
    /// of points, the index of its anchor among them, then the points, Mercator; 0, 0 and none for the others)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the labels need a table texture past the GPU's `MAX_TEXTURE_SIZE`, or
    /// when it cannot be created; the layer then keeps its labels
    #[wasm_bindgen(js_name = setSymbols)]
    pub fn set_symbols(
        &mut self,
        id: u32,
        anchors: &[f64],
        boxes: &[f32],
        styles: &[f32],
        quads: &[f32],
        paths: &[f64],
    ) -> Result<(), JsValue> {
        if let Some((layer, gl)) = self.layer_mut::<SymbolLayer>(id) {
            layer.set_labels(gl, anchors, boxes, styles, quads, paths)?;
        }

        Ok(())
    }

    /// Layer-wide style of a symbol layer: size scale and opacity as zoom stops (four zooms then four values each),
    /// zoom range, visibility, hidden by the buildings
    #[wasm_bindgen(js_name = setSymbolLayer)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn set_symbol_layer(
        &mut self,
        id: u32,
        size: &[f32],
        opacity: &[f32],
        min_zoom: f64,
        max_zoom: f64,
        visible: bool,
        occluded: bool,
    ) {
        if let Some((layer, _)) = self.layer_mut::<SymbolLayer>(id) {
            if let Some(size) = stops_of(size) {
                layer.style.size = size;
            }
            if let Some(opacity) = stops_of(opacity) {
                layer.style.opacity = opacity;
            }
            layer.style.min_zoom = min_zoom;
            layer.style.max_zoom = max_zoom;
            layer.style.visible = visible;
            layer.style.occluded = occluded;
        }
    }
}
