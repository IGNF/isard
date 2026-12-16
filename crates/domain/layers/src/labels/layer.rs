//! A symbol layer without a GPU: text labels at points, drawn from signed distance field glyphs (in the format of
//! `MapLibre`'s glyph ranges), with a halo, and their icons (a style's sprite, the application's images). Their glyphs
//! and icons are packed in the map's atlases by the renderer (`isard_graphic_engine::renderer::glyph_atlas`); the
//! labels, their placement against the collision grid the symbol layers share (from the top layer down) and their
//! fading are `placement`'s; this draws each glyph and icon as an instanced quad facing the screen
//! (`Material::Symbols`, `symbols.wgsl`). In relief a label stands on the ground, and the hills hide it; on the globe,
//! a label past its horizon is not placed.
//!
//! The glyph atlas has pages of one size (the layers of an array), so it never runs out: the atlas coordinates of a
//! glyph count its page's rows first (`v + page × height`, as if the pages were stacked), and the shader takes the page
//! back from them.

use super::placement::{Built, Labels, Quad, TEXELS, build};
use crate::Frame;
use glam::DVec2;
use isard_data::style::layer::{stops, stops_of};
use isard_graphic_engine::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh, Passes, Resources, Span};
use isard_graphic_engine::renderer::overlay::{DRAPE_MARGIN, Overlay};
use isard_rhi::memory::{Buffer, BufferUse, Gpu, Object, TABLE_WIDTH, Table, TableFormat};
use isard_rhi::memory::{Group, Handle};

const _: () = assert!(size_of::<Quad>() == 44);

/// The layer's uniforms, as `symbols.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SymbolUniforms {
    sizes: [f32; 4],
    misc: [f32; 4],
    depths: [f32; 4],
}

/// A symbol layer: its labels (`placement::Labels`), their quads and the tables the shader reads
pub struct SymbolLayer {
    /// The labels, their placement and fading (`style` set by `set_style`)
    pub labels: Labels,
    overlay: Overlay,
    uniforms: Buffer,
    quads: Buffer,
    quad_count: u32,
    /// Per label: offset, fill, halo, halo width, icon color (`TEXELS` texels); per label, this frame, its state
    /// (`Labels::visible`); per glyph of the curved texts, this frame, its offset from its anchor and its angle; per
    /// label its text's and its icon's opacity now
    tables: [Table; 4],
    origin: DVec2,
    min: DVec2,
    max: DVec2,
    /// The frame's images it binds: the glyphs' atlas, the icons', the solid scene's depth
    images: [Option<Object>; 3],
    list: DrawList,
}

impl SymbolLayer {
    /// An empty layer in `gpu`'s memory: no label until `set_labels`
    ///
    /// # Errors
    ///
    /// Never in practice: its tables start empty
    pub fn new(gpu: &dyn Gpu) -> Result<Self, String> {
        let table = || gpu.table(TableFormat::Rgba32Float, 1);

        Ok(Self {
            labels: Labels::default(),
            overlay: Overlay::new(gpu),
            uniforms: gpu.uniforms(size_of::<SymbolUniforms>() as u64),
            quads: gpu.buffer(BufferUse::Vertices, &[]),
            quad_count: 0,
            tables: [table()?, table()?, table()?, table()?],
            origin: DVec2::ZERO,
            min: DVec2::ZERO,
            max: DVec2::ZERO,
            images: [None; 3],
            list: DrawList::default(),
        })
    }

    /// Replaces the labels: anchors (Mercator, interleaved), their boxes (4 floats each), styles (`LABEL_FLOATS` each),
    /// glyph quads (`QUAD_FLOATS` each) and the lines of their curved texts (`paths`, see
    /// `placement::build`)
    ///
    /// # Errors
    ///
    /// When the labels need a table past the GPU's largest texture: the layer then keeps its labels
    pub fn set_labels(
        &mut self,
        gpu: &dyn Gpu,
        (anchors, boxes, styles): (&[f64], &[f32], &[f32]),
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
        let count = labels.len();
        // The tables grown where they hold too few: all made first, so that if one cannot be, the layer keeps its
        // labels
        let needed = [count * TEXELS, count, curved, count];
        let mut grown = Vec::new();

        for (table, &entries) in self.tables.iter().zip(&needed) {
            grown.push(resized(gpu, table, entries)?);
        }
        for (table, grown) in self.tables.iter_mut().zip(grown) {
            if let Some(grown) = grown {
                *table = grown;
            }
        }
        gpu.write_table(&self.tables[0], bytemuck::cast_slice(&table));
        self.quads = gpu.buffer(BufferUse::Vertices, bytemuck::cast_slice(&data));
        self.quad_count = data.len() as u32;
        (self.min, self.max, self.origin) = (min, max, origin);
        self.labels.set(labels, data.len(), curved);
        // The extent changed: a new page table
        self.overlay.invalidate();

        Ok(())
    }

    /// Its style: its labels' size and opacity as zoom stops (four zooms then four values; left as they are when not
    /// given so), its zoom range, whether it shows, whether what stands hides its labels
    pub fn set_style(
        &mut self,
        (size, opacity): (&[f32], &[f32]),
        (min_zoom, max_zoom): (f64, f64),
        (visible, occluded): (bool, bool),
    ) {
        let style = &mut self.labels.style;

        if let Some(size) = stops_of(size) {
            style.size = size;
        }
        if let Some(opacity) = stops_of(opacity) {
            style.opacity = opacity;
        }
        style.min_zoom = min_zoom;
        style.max_zoom = max_zoom;
        style.visible = visible;
        style.occluded = occluded;
    }

    /// Lists this frame's draw (its quads, over everything or tested against the depth) and writes what it reads, its
    /// fades stepped to `now` (ms); whether they still fade (a frame to ask for)
    pub fn prepare(&mut self, frame: &Frame, now: f64) -> bool {
        let (glyphs, icons) = (frame.images.glyphs, frame.images.icons);

        self.list.clear(Passes::NONE);
        if (glyphs.is_none() && icons.is_none()) || !self.labels.shows(frame.camera.zoom) {
            return false;
        }

        let pad = DVec2::splat(DRAPE_MARGIN);

        self.overlay
            .prepare(frame, self.origin, (self.min - pad, self.max + pad));

        let gpu = frame.gpu;
        let labels = &mut self.labels;
        let fading = labels.step_fade(now);

        if labels.fade_changed {
            gpu.write_table(&self.tables[3], bytemuck::cast_slice(&labels.fade));
            labels.fade_changed = false;
        }
        if labels.states_changed {
            // The states changed: one write
            gpu.write_table(&self.tables[1], bytemuck::cast_slice(&labels.visible));
            gpu.write_table(&self.tables[2], bytemuck::cast_slice(&labels.glyph_state));
            labels.states_changed = false;
        }

        let atlas = glyphs.map_or((1, 1), |(_, size)| size);
        let icon = icons.map_or((1, 1), |(_, size)| size);
        // Hidden whole behind the solid scene when its depth is there, else cut by the depth test
        let behind = frame.images.scene_depth.filter(|_| labels.style.occluded);
        let view = frame.view;

        gpu.write(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&SymbolUniforms {
                sizes: [atlas.0 as f32, atlas.1 as f32, icon.0 as f32, icon.1 as f32],
                misc: [
                    frame.pixel_ratio as f32,
                    stops(&labels.style.opacity, frame.camera.zoom) as f32,
                    frame.night,
                    if view.orthographic { 1.0 } else { 0.0 },
                ],
                depths: [
                    view.near as f32,
                    view.far as f32,
                    view.vertical as f32,
                    if behind.is_some() { 1.0 } else { 0.0 },
                ],
            }),
        );
        self.images = [glyphs.map(|(o, _)| o), icons.map(|(o, _)| o), behind];

        // Cut by the depth in relief (the hills), and by the buildings when the scene's depth is not there
        let tested = frame.relief.is_some() || (labels.style.occluded && behind.is_none());
        let material = Material::Symbols { tested };

        if self.quad_count > 0 {
            self.list.clear(material.passes());
            self.list.push_spans(
                material,
                (Handle(0), Handle(0)),
                [Span::instances((0, self.quad_count), (0, 4))],
            );
        }

        fading
    }

    /// This frame's draw (`prepare`)
    #[must_use]
    pub fn list(&self) -> &DrawList {
        &self.list
    }
}

impl isard_map::map::layers::Layer for SymbolLayer {}

/// A table with room for `entries` in place of `table`, if it has none or is far too large: half as large again as
/// needed (or just enough if the GPU takes no more), room for the labels that follow (new ones come several times a
/// second while the map moves). None: `table` fits (a row or less is kept while it does)
fn resized(gpu: &dyn Gpu, table: &Table, entries: usize) -> Result<Option<Table>, String> {
    let capacity = table.capacity();

    if entries <= capacity && (capacity <= TABLE_WIDTH as usize || entries.saturating_mul(4) >= capacity) {
        return Ok(None);
    }

    let roomy = entries.saturating_add(entries / 2);

    gpu.table(TableFormat::Rgba32Float, roomy)
        .or_else(|_| gpu.table(TableFormat::Rgba32Float, entries))
        .map(Some)
}

/// Its one draw: its quads, its overlay, its uniforms, tables and the frame's atlases, the scene's depth
impl Resources for SymbolLayer {
    fn mesh(&self, _: &Draw) -> Option<Mesh<'_>> {
        Some(Mesh {
            vertices: Some(&self.quads),
            indices: None,
            instances: None,
            more: None,
            short: false,
        })
    }

    fn bindings(&self, _: &Draw) -> Option<Bindings<'_>> {
        let [glyphs, icons, scene] = self.images;
        let tables = self.tables.each_ref().map(|t| Some(t.object()));

        Some(Bindings::Symbols {
            overlay: self.overlay.bindings(),
            symbols: Group::new(
                &self.uniforms,
                &[tables[0], tables[1], tables[2], tables[3], glyphs, icons],
            ),
            scene: Group::tables(&[scene]),
        })
    }
}
