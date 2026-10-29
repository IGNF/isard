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
//! The labels themselves, their placement and fading are `geo::symbols`'s (shared by the engines). Submodules:
//! - `shaders`: the program, a glyph or an icon per instanced quad;
//! - `atlas`: the glyph and icon atlases shared by the symbol layers.

pub(crate) mod atlas;
mod bindings;
mod shaders;

use crate::layer::{Frame, Layer};
use crate::render::drape::{DRAPE_MARGIN, Drape};
use crate::render::features::stops;
use crate::render::gl::{self, DepthState, Objects, TABLE_WIDTH as WIDTH, Table, bytes, unit};
use crate::render::overlay::Overlay;
use geo::collision;
pub(crate) use geo::symbols::FADE_MS;
use geo::symbols::{Built, Labels, Quad, Relief, Scene, TEXELS, build};
use glam::DVec2;
use glow::HasContext;
use shaders::{FRAGMENT, SymbolUniforms, VERTEX};

const LABELS_UNIT: u32 = unit::OWN[0];
const VISIBLE_UNIT: u32 = unit::OWN[1];
/// The glyphs' atlas (a texture array, a page per font range)
const GLYPH_ATLAS_UNIT: u32 = unit::OWN[2];
const ICONS_UNIT: u32 = unit::OWN[3];
const GLYPHS_UNIT: u32 = unit::OWN[4];
const FADE_UNIT: u32 = unit::OWN[5];

/// Labels are pulled towards the camera by this fraction of their distance (on the relief, on a roof)
const DEPTH_BIAS: f64 = 0.01;

/// A symbol layer: labels (text and icon quads from the glyph and icon atlases), placed against the collision grid
/// shared by the symbol layers, their state uploaded to a texture the shader reads
pub struct SymbolLayer {
    /// The labels, their placement and fading (`style` set by `setSymbolLayer`)
    pub labels: Labels,
    overlay: Overlay,
    uniforms: SymbolUniforms,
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
    /// Per label: its text's and its icon's opacity now
    fade_table: Table,
    redraw: std::rc::Rc<dyn Fn()>,
    origin: DVec2,
    min: DVec2,
    max: DVec2,
    drape: Drape,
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

        let uniforms = SymbolUniforms::locate(gl, program);

        gl::sampler_units(
            gl,
            program,
            &[
                (uniforms.labels.as_ref(), LABELS_UNIT),
                (uniforms.visible.as_ref(), VISIBLE_UNIT),
                (uniforms.atlas.as_ref(), GLYPH_ATLAS_UNIT),
                (uniforms.icons.as_ref(), ICONS_UNIT),
                (uniforms.glyphs.as_ref(), GLYPHS_UNIT),
                (uniforms.fade.as_ref(), FADE_UNIT),
                (uniforms.scene_depth.as_ref(), unit::SCENE_DEPTH),
            ],
        );

        Ok(Self {
            labels: Labels::default(),
            overlay,
            uniforms,
            vao,
            quads,
            quad_count: 0,
            labels_table,
            visible_table,
            glyphs_table,
            fade_table,
            redraw: redraw.clone(),
            origin: DVec2::ZERO,
            min: DVec2::ZERO,
            max: DVec2::ZERO,
            drape: Drape::new(),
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

        let mut table = table;

        // Whole rows of the table
        table.resize(rows * WIDTH * 4, 0.0);
        self.labels_table.upload(gl, bytes(&table), rows * WIDTH);
        // SAFETY: an upload into a buffer owned by this layer
        unsafe {
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.quads));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&data), glow::STATIC_DRAW);
        }
        (self.min, self.max, self.origin) = (min, max, origin);
        self.labels.set(labels, data.len(), curved);
        self.quad_count = data.len() as i32;
        self.drape.delete(gl);
        self.drape = Drape::new();

        Ok(())
    }
}

impl Layer for SymbolLayer {
    fn above_shadows(&self) -> bool {
        true
    }

    fn wants_scene_depth(&self) -> bool {
        self.labels.style.occluded
    }

    fn place(&mut self, frame: &Frame, grid: &mut collision::Grid, full: bool) -> bool {
        let altitude = |m: DVec2| frame.relief.and_then(|(source, _)| source.altitude(m));
        let scene = Scene {
            camera: frame.camera,
            view: frame.view,
            relief: frame.relief.map(|(source, exaggeration)| Relief {
                altitude: &altitude,
                generation: source.generation(),
                exaggeration,
            }),
        };

        self.labels.place(&scene, grid, full)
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

        if (glyphs.is_none() && icons.is_none()) || !self.labels.shows(camera.zoom) {
            return false;
        }
        if let Some((source, _)) = relief {
            let pad = DVec2::splat(DRAPE_MARGIN);

            self.drape.update(gl, self.min - pad, self.max + pad, source);
        }
        let labels = &mut self.labels;

        if labels.step_fade(crate::js::now()) {
            (self.redraw)();
        }
        if labels.fade_changed {
            self.fade_table.upload(gl, bytes(&labels.fade), labels.fade.len());
            labels.fade_changed = false;
        }
        if labels.states_changed {
            // The states changed: one upload
            self.visible_table.upload(gl, bytes(&labels.visible), labels.len());
            if !labels.glyph_state.is_empty() {
                self.glyphs_table
                    .upload(gl, bytes(&labels.glyph_state), labels.glyph_state.len() / 4);
            }
            labels.states_changed = false;
        }

        let SymbolUniforms {
            pixel_ratio: ratio,
            atlas_size: atlas_size_u,
            opacity,
            icon_size: icon_size_u,
            night,
            occluded,
            depths,
            ..
        } = &self.uniforms;
        // Hidden whole behind the solid scene when its depth is there, else cut by the depth test
        let behind = scene_depth.filter(|_| self.labels.style.occluded);
        let atlas_size = glyphs.map_or((1, 1), |g| g.1);
        let icon_size = icons.map_or((1, 1), |i| i.1);

        self.overlay.begin(frame, self.origin, DEPTH_BIAS, &self.drape);
        // SAFETY: draw with objects owned by this layer and the engine's glyph atlas
        unsafe {
            gl.uniform_1_f32(ratio.as_ref(), pixel_ratio as f32);
            gl.uniform_2_f32(atlas_size_u.as_ref(), atlas_size.0 as f32, atlas_size.1 as f32);
            gl.uniform_1_f32(opacity.as_ref(), stops(&self.labels.style.opacity, camera.zoom) as f32);
            gl.uniform_2_f32(icon_size_u.as_ref(), icon_size.0 as f32, icon_size.1 as f32);
            gl.uniform_1_f32(night.as_ref(), frame.night);
            gl.uniform_1_i32(occluded.as_ref(), i32::from(behind.is_some()));
            gl.uniform_3_f32(
                depths.as_ref(),
                frame.view.near as f32,
                frame.view.far as f32,
                frame.view.vertical as f32,
            );
            // The sampler units are set once, by `SymbolLayer::new`
            for (unit, target, texture) in [
                (LABELS_UNIT, glow::TEXTURE_2D, Some(self.labels_table.texture)),
                (VISIBLE_UNIT, glow::TEXTURE_2D, Some(self.visible_table.texture)),
                (GLYPH_ATLAS_UNIT, glow::TEXTURE_2D_ARRAY, glyphs.map(|g| g.0)),
                (ICONS_UNIT, glow::TEXTURE_2D, icons.map(|i| i.0)),
                (GLYPHS_UNIT, glow::TEXTURE_2D, Some(self.glyphs_table.texture)),
                (FADE_UNIT, glow::TEXTURE_2D, Some(self.fade_table.texture)),
                (unit::SCENE_DEPTH, glow::TEXTURE_2D, behind),
            ] {
                gl.active_texture(glow::TEXTURE0 + unit);
                gl.bind_texture(target, texture);
            }
            gl.active_texture(glow::TEXTURE0);

            let _depth =
                DepthState::over_ground(gl, relief.is_some() || (self.labels.style.occluded && behind.is_none()));

            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, self.quad_count);
            gl.bind_vertex_array(None);
        }

        false
    }

    fn delete(&mut self, gl: &glow::Context) {
        self.overlay.delete(gl, self.vao, self.quads);
        self.labels_table.delete(gl);
        self.visible_table.delete(gl);
        self.glyphs_table.delete(gl);
        self.fade_table.delete(gl);
        self.drape.delete(gl);
    }
}
