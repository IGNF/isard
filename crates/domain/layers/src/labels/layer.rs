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

use super::placement::{Built, LABEL_FLOATS, Labels, QUAD_FLOATS, Quad, TEXELS, build};
use super::tile::TileLabels;
use crate::Frame;
use crate::maplibre_style::json::Json;
use glam::DVec2;
use isard_data::style::layer::{stops, stops_of};
use isard_graphic_engine::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh, Passes, Resources, Span};
use isard_graphic_engine::renderer::graph::Layering;
use isard_graphic_engine::renderer::graph::Listed;
use isard_graphic_engine::renderer::overlay::{DRAPE_MARGIN, Overlay};
use isard_map::camera::tiles::{key_tile, tile_key};
use isard_map::map::layer::FrameScene;
use isard_rhi::memory::{Buffer, BufferUse, Gpu, Object, TABLE_WIDTH, Table, TableFormat};
use isard_rhi::memory::{Group, Handle};
use std::cmp::Reverse;
use std::collections::HashMap;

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

impl isard_map::map::layer::Layer for SymbolLayer {
    // Its fades stepped to the frame's time, another frame asked while they fade
    fn update(&mut self, frame: &crate::Frame<'_>, _loading: &isard_map::map::update::FrameLoading<'_>) -> bool {
        Self::prepare(self, frame, frame.now)
    }

    /// Its list of the frame (`update`'s), its handles its own
    fn lists<'a>(&'a self, scene: &mut FrameScene<'a>, layering: Layering) {
        scene.layers.push(Listed {
            list: Self::list(self),
            resources: self,
            layering,
        });
    }

    fn above_shadows(&self) -> bool {
        true
    }

    fn wants_scene_depth(&self) -> bool {
        self.labels.style.occluded
    }

    fn commit_placement(&mut self) {
        self.labels.commit();
    }

    fn forget_placement(&mut self) {
        self.labels.forget_placement();
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
}

/// The labels of a vector tile layer's tiles, each tile's kept as it came with its glyphs and icons at their places in
/// the map's atlases (`tile::in_atlases`), joined into one list for the symbol layer they show in when the tiles drawn
/// change. Without a GPU: after a GPU loss they move to the next engine with the atlases their quads point into
#[derive(Debug, Default)]
pub struct TiledLabels {
    /// Each tile's labels by the tile's key, with the key of the source tile it was cut from
    tiles: HashMap<u64, (u64, TileLabels)>,
    /// The tiles among `tiles` whose labels came alone, for a tile not drawn (`insert_alone`), and whether they are out of
    /// date (`alone_outdated`: asked again, shown until their new ones come): let go once no tile drawn lies in them
    /// (`let_go_alone`)
    alone: HashMap<u64, bool>,
    /// Each style layer's zoom range, by its index in the labels' style (`set_zooms`): its labels show while the
    /// map's zoom is in it, whatever the zoom of the tile they were cut at
    zooms: Vec<[f64; 2]>,
    /// The tiles joined last, in their order, and the style layers shown then; None: none yet, or a tile's labels
    /// changed since
    joined: Option<(Vec<u64>, Vec<bool>)>,
}

/// The labels of several tiles in one list, as the symbol layer takes them (`SymbolLayer::set_labels`)
#[derive(Debug, Default, PartialEq)]
pub struct JoinedLabels {
    /// Each label's anchor (Mercator x, y)
    pub anchors: Vec<f64>,
    /// Each label's text box (4 numbers)
    pub boxes: Vec<f32>,
    /// Each label's style (`LABEL_FLOATS` numbers)
    pub styles: Vec<f32>,
    /// The icons' quads, then the glyphs' (`QUAD_FLOATS` numbers each)
    pub quads: Vec<f32>,
    /// The lines the labels' texts follow
    pub paths: Vec<f64>,
}

impl TiledLabels {
    /// The labels of tile `tile`, cut from source tile `source`, in place of those it had
    pub fn insert(&mut self, tile: u64, source: u64, labels: TileLabels) {
        self.tiles.insert(tile, (source, labels));
        self.alone.remove(&tile);
        self.joined = None;
    }

    /// The labels of tile `tile`, cut from source tile `source`, come alone (a labels task: the tile is not drawn)
    pub fn insert_alone(&mut self, tile: u64, source: u64, labels: TileLabels) {
        self.insert(tile, source, labels);
        self.alone.insert(tile, false);
    }

    /// Tile `tile` let go: its labels go too
    pub fn remove(&mut self, tile: u64) {
        self.tiles.remove(&tile);
        self.alone.remove(&tile);
    }

    /// Tile `tile` cut again without its labels (they were not ready): those it had from its former cut stay shown, asked
    /// again of a labels task (`missing`); a labels task having brought them since the cut was asked, nothing to do
    pub fn cut_without_labels(&mut self, tile: u64) {
        if self.tiles.contains_key(&tile) {
            self.alone.entry(tile).or_insert(true);
        }
    }

    /// The labels come alone out of date (the tiles are cut again under a new style): `missing` again, shown until
    /// their new ones come
    pub fn alone_outdated(&mut self) {
        for outdated in self.alone.values_mut() {
            *outdated = true;
        }
    }

    /// The labels come alone let go when no tile of `drawn` (their keys) lies in their tile, nor their tile in one,
    /// any more: they stay while the map's zoom crosses a level back and forth over the same tiles drawn
    pub fn let_go_alone(&mut self, drawn: &[u64]) {
        let tiles = &mut self.tiles;

        self.alone.retain(|&tile, _| {
            let (z, _, _) = key_tile(tile);
            let kept = drawn
                .iter()
                .any(|&d| d == tile || ancestor(d, z) == Some(tile) || ancestor(tile, key_tile(d).0) == Some(d));

            if !kept {
                tiles.remove(&tile);
            }

            kept
        });
    }

    /// The tiles of `label_tiles` (`label_tiles`) whose labels are not here, or came alone and are out of date: those
    /// to ask of a labels task
    pub fn missing<'a>(&'a self, label_tiles: &'a [u64]) -> impl Iterator<Item = u64> + 'a {
        label_tiles
            .iter()
            .copied()
            .filter(|tile| !self.tiles.contains_key(tile) || self.alone.get(tile) == Some(&true))
    }

    /// The tiles whose labels show for the tiles `drawn` (their keys), the source's tiles going down to
    /// `source_level`: each tile drawn deeper than `level` (the map's zoom, floored) gives way to its tile at that
    /// level, as `MapLibre`'s `coveringTiles` never takes a source's tiles deeper than the map's zoom (the drawn tiles go
    /// deeper near the camera, `REFINE_PIXELS`). The tiles cut from one source tile all at one level, its deepest
    /// there (a shallower one gives way to its tiles at that level): `MapLibre` places an overscaled tile's symbols as
    /// one tile evaluated at one zoom, and the labels of one source tile are placed in its order (`join`), which only
    /// holds for lists cut at the same zoom. In `MapLibre`'s placement order: the deepest level first (the tiles near
    /// the camera in a tilted view win the collisions over the coarser ones far away), then by the source tile's
    /// column and row, then by the tile's
    #[must_use]
    pub fn label_tiles(drawn: &[u64], level: u8, source_level: u8) -> Vec<u64> {
        let capped: Vec<u64> = drawn
            .iter()
            .map(|&tile| ancestor(tile, level).unwrap_or(tile))
            .collect();
        let source = |tile: u64| ancestor(tile, source_level).unwrap_or(tile);
        // Each source tile's level: its deepest tile's (a few dozen tiles: a list is enough)
        let mut levels: Vec<(u64, u8)> = Vec::new();

        for &tile in &capped {
            let (z, at) = (key_tile(tile).0, source(tile));

            match levels.iter_mut().find(|(s, _)| *s == at) {
                Some((_, deepest)) => *deepest = (*deepest).max(z),
                None => levels.push((at, z)),
            }
        }

        let mut tiles: Vec<u64> = Vec::with_capacity(capped.len());

        for &tile in &capped {
            let (z, x, y) = key_tile(tile);
            let at = source(tile);
            let down = levels
                .iter()
                .find(|(s, _)| *s == at)
                .map_or(0, |&(_, deepest)| deepest - z);
            let side = 1_u32 << down;

            for row in 0..side {
                for column in 0..side {
                    tiles.push(tile_key(z + down, (x << down) + column, (y << down) + row));
                }
            }
        }

        tiles.sort_unstable_by_key(|&tile| {
            let (z, x, y) = key_tile(tile);
            let (_, sx, sy) = key_tile(source(tile));

            (Reverse(z), sx, sy, x, y)
        });
        tiles.dedup();

        tiles
    }

    /// The zoom ranges of the style layers of `labels`, the labels' style (`VectorTileLayer::with_labels`: its
    /// `layers`, numbered as the tiles' labels name them): `minzoom` (inclusive) to `maxzoom` (exclusive)
    pub fn set_zooms(&mut self, labels: &str) {
        let style = Json::parse(labels).unwrap_or(Json::Null);
        let layers = style
            .get("layers")
            .and_then(Json::as_array)
            .map_or(&[][..], Vec::as_slice);
        let zooms: Vec<[f64; 2]> = layers
            .iter()
            .map(|layer| {
                let zoom = |key: &str, fallback: f64| layer.get(key).and_then(Json::as_f64).unwrap_or(fallback);

                [zoom("minzoom", 0.0), zoom("maxzoom", 24.0)]
            })
            .collect();

        if zooms != self.zooms {
            self.zooms = zooms;
            self.joined = None;
        }
    }

    /// The labels of the tiles `label_tiles` (`label_tiles`, in its order) that have some, joined (`join`) without those
    /// of the style layers whose zoom range leaves out `zoom`, the map's, as `MapLibre` hides a layer by the map's zoom
    /// (`layer.isHidden(transform.zoom)`); None when they are those joined last
    pub fn joined(&mut self, label_tiles: &[u64], zoom: f64) -> Option<JoinedLabels> {
        let present: Vec<u64> = label_tiles
            .iter()
            .copied()
            .filter(|tile| self.tiles.contains_key(tile))
            .collect();
        let shown: Vec<bool> = self.zooms.iter().map(|&[min, max]| zoom >= min && zoom < max).collect();

        if self
            .joined
            .as_ref()
            .is_some_and(|(tiles, layers)| *tiles == present && *layers == shown)
        {
            return None;
        }

        let tiles: Vec<(u64, &TileLabels)> = present
            .iter()
            .filter_map(|tile| self.tiles.get(tile))
            .map(|(source, labels)| (*source, labels))
            .collect();
        let joined = join(&tiles, &shown);

        self.joined = Some((present, shown));

        Some(joined)
    }
}

/// Tile `tile`'s tile at level `level` when it is deeper (its key), else None
fn ancestor(tile: u64, level: u8) -> Option<u64> {
    let (z, x, y) = key_tile(tile);
    let up = z.checked_sub(level).filter(|&up| up > 0)?;

    Some(tile_key(level, x >> up, y >> up))
}

/// Where each label's path starts in `labels.paths` (its number of points, its anchor's index, then the points)
fn path_starts(labels: &TileLabels) -> Vec<usize> {
    let mut starts = Vec::with_capacity(labels.layers.len());
    let mut at = 0;

    while starts.len() < labels.layers.len() {
        starts.push(at);
        at += 2 + 2 * labels.paths.get(at).map_or(0, |&n| n as usize);
    }

    starts
}

/// The labels of `tiles` (each with the key of its source tile, in their placement order) in one list: the higher style
/// layers first (they win the collisions), and within a style layer the source tiles in the order of their first
/// tile, the labels of the tiles cut from one source tile in its order (their `ranks`), as `MapLibre` places an
/// overscaled tile's symbols; the icons' quads before the glyphs', so that the glyphs are drawn over them. Only the
/// labels of the style layers `shown` says are (by their index; one past its end is)
#[must_use]
pub fn join(tiles: &[(u64, &TileLabels)], shown: &[bool]) -> JoinedLabels {
    let mut layers: Vec<u32> = tiles.iter().flat_map(|(_, t)| t.layers.iter().copied()).collect();

    layers.sort_unstable_by(|a, b| b.cmp(a));
    layers.dedup();

    // The tiles by source tile, the source tiles in the order of their first tile
    let mut groups: Vec<(u64, Vec<usize>)> = Vec::new();

    for (k, &(source, _)) in tiles.iter().enumerate() {
        match groups.iter_mut().find(|(s, _)| *s == source) {
            Some((_, group)) => group.push(k),
            None => groups.push((source, vec![k])),
        }
    }

    // Each label as (tile, label) in the order it is placed: a tile's labels are by style layer, the higher first, so
    // one cursor a tile walks them once
    let mut order: Vec<(usize, usize)> = Vec::new();
    let mut cursors = vec![0; tiles.len()];

    for &layer in &layers {
        let layer_shown = shown.get(layer as usize).copied().unwrap_or(true);

        for (_, group) in &groups {
            let start = order.len();

            for &k in group {
                let labels = tiles[k].1;
                let mut label = cursors[k];

                while labels.layers.get(label) == Some(&layer) {
                    if layer_shown {
                        order.push((k, label));
                    }
                    label += 1;
                }
                cursors[k] = label;
            }
            // One source tile's labels of the layer back in its order
            if group.len() > 1 {
                order[start..].sort_by_key(|&(k, label)| tiles[k].1.ranks.get(label).copied().unwrap_or(0));
            }
        }
    }

    let starts: Vec<Vec<usize>> = tiles.iter().map(|(_, t)| path_starts(t)).collect();
    // Each label's number in the joined list, -1 for one of a style layer not shown
    let mut index: Vec<Vec<f32>> = tiles.iter().map(|(_, t)| vec![-1.0; t.layers.len()]).collect();
    let mut joined = JoinedLabels {
        anchors: Vec::with_capacity(order.len() * 2),
        boxes: Vec::with_capacity(order.len() * 4),
        styles: Vec::with_capacity(order.len() * LABEL_FLOATS),
        quads: Vec::with_capacity(tiles.iter().map(|(_, t)| t.quads.len()).sum()),
        paths: Vec::new(),
    };

    for (i, &(k, label)) in order.iter().enumerate() {
        let labels = tiles[k].1;
        let start = starts[k][label];
        let points = labels.paths.get(start).map_or(0, |&n| n as usize);

        index[k][label] = i as f32;
        joined
            .anchors
            .extend_from_slice(&labels.anchors[label * 2..label * 2 + 2]);
        joined.boxes.extend_from_slice(&labels.boxes[label * 4..label * 4 + 4]);
        joined
            .styles
            .extend_from_slice(&labels.styles[label * LABEL_FLOATS..(label + 1) * LABEL_FLOATS]);
        joined
            .paths
            .extend_from_slice(&labels.paths[start..start + 2 + 2 * points]);
    }
    // The icons first, then the glyphs, each quad numbered as its label now is
    for icons in [true, false] {
        for (k, (_, labels)) in tiles.iter().enumerate() {
            for quad in labels.quads.as_chunks::<QUAD_FLOATS>().0 {
                let label = index[k].get(quad[0] as usize).copied().unwrap_or(-1.0);

                if (quad[9] < 0.0) != icons || label < 0.0 {
                    continue;
                }

                let at = joined.quads.len();

                joined.quads.extend_from_slice(quad);
                joined.quads[at] = label;
            }
        }
    }

    joined
}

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

/// The layers of labels among `layers` with their ids, from the top down (`labels::placing`)
pub fn symbol_layers_mut<L: isard_map::map::layer::Layer>(
    layers: &mut isard_map::map::layers::Layers<L>,
) -> Vec<(u32, &mut SymbolLayer)> {
    layers
        .layers_as_any_mut()
        .rev()
        .filter_map(|(id, layer)| Some((id, layer.downcast_mut()?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tile's labels of style layers `layers` (one each), ranked `ranks`, at anchors 0, 1, 2…, each with one glyph
    /// quad and, for the first, an icon's
    fn tile(layers: &[u32], ranks: &[u32], first: f64) -> TileLabels {
        let count = layers.len();
        let quad = |label: usize, icon: bool| {
            let mut quad = [0.0; QUAD_FLOATS];

            quad[0] = label as f32;
            quad[9] = if icon { -1.0 } else { 1.0 };

            quad
        };

        TileLabels {
            layers: layers.to_vec(),
            ranks: ranks.to_vec(),
            anchors: (0..count).flat_map(|i| [first + i as f64, 0.0]).collect(),
            boxes: vec![0.0; count * 4],
            styles: vec![0.0; count * LABEL_FLOATS],
            quads: [quad(0, true)]
                .into_iter()
                .chain((0..count).map(|i| quad(i, false)))
                .flatten()
                .collect(),
            paths: vec![0.0; count * 2],
            ..TileLabels::default()
        }
    }

    #[test]
    fn the_higher_style_layers_come_first_and_one_source_tile_s_labels_in_its_order() {
        // Two tiles cut from source tile 7 (their ranks interleave), one from source tile 8
        let (a, b, c) = (
            tile(&[2, 1], &[3, 0], 0.0),
            tile(&[2], &[1], 10.0),
            tile(&[2], &[0], 20.0),
        );
        let joined = join(&[(7, &a), (8, &c), (7, &b)], &[]);
        let xs: Vec<f64> = joined.anchors.iter().step_by(2).copied().collect();

        // Layer 2: source 7's labels by rank (b's rank 1, a's rank 3), then source 8's; then layer 1
        assert_eq!(xs, [10.0, 0.0, 20.0, 1.0]);
        // The icon first, numbered as its label now is, then the glyphs
        let labels: Vec<f32> = joined.quads.chunks(QUAD_FLOATS).map(|q| q[0]).collect();
        let icons: Vec<bool> = joined.quads.chunks(QUAD_FLOATS).map(|q| q[9] < 0.0).collect();

        assert_eq!(icons, [true, true, true, false, false, false, false]);
        assert_eq!(labels, [1.0, 2.0, 0.0, 1.0, 3.0, 2.0, 0.0]);
    }

    #[test]
    fn the_deepest_tiles_are_placed_first_then_by_column_and_row() {
        let mut tiled = TiledLabels::default();
        let (far, near_east, near_west) = (tile_key(14, 0, 0), tile_key(16, 5, 1), tile_key(16, 4, 2));

        tiled.insert(far, far, tile(&[0], &[0], 0.0));
        tiled.insert(near_east, near_east, tile(&[0], &[0], 10.0));
        tiled.insert(near_west, near_west, tile(&[0], &[0], 20.0));

        let label_tiles = TiledLabels::label_tiles(&[far, near_east, near_west], 16, 16);
        let joined = tiled.joined(&label_tiles, 16.0).unwrap_or_default();
        let xs: Vec<f64> = joined.anchors.iter().step_by(2).copied().collect();

        assert_eq!(xs, [20.0, 10.0, 0.0]);
    }

    #[test]
    fn the_cells_of_one_source_tile_are_placed_in_its_order_not_by_column() {
        // Two z16 cells of source tile 14/1/0: the east cell's label comes first in the source, the west one's after
        let source = tile_key(14, 1, 0);
        let (west, east) = (tile_key(16, 4, 1), tile_key(16, 5, 1));
        let mut tiled = TiledLabels::default();

        tiled.insert(west, source, tile(&[0], &[5], 0.0));
        tiled.insert_alone(east, source, tile(&[0], &[2], 10.0));

        let label_tiles = TiledLabels::label_tiles(&[west, east], 16, 14);
        let joined = tiled.joined(&label_tiles, 16.4).unwrap_or_default();
        let xs: Vec<f64> = joined.anchors.iter().step_by(2).copied().collect();

        assert_eq!(xs, [10.0, 0.0]);
    }

    #[test]
    fn the_tiles_of_one_source_tile_are_at_one_level_and_the_source_tiles_in_maplibre_s_order() {
        // Source tile 14/1/1: a z17 tile drawn near the camera (its z16 tile) and a z15 one further: the z15 tile gives
        // way to its four z16 tiles, so that all its labels are cut at one zoom and numbered alike
        let (near, further) = (tile_key(17, 8, 8), tile_key(15, 3, 2));
        // Source tile 14/1/0 drawn at z16: after 14/1/1's tiles by its column, before them by its row
        let other = tile_key(16, 5, 0);
        let label_tiles = TiledLabels::label_tiles(&[near, further, other], 16, 14);
        let at = |tiles: &[u64]| tiles.iter().map(|&t| key_tile(t)).collect::<Vec<_>>();

        assert_eq!(
            at(&label_tiles),
            [(16, 5, 0), (16, 4, 4), (16, 6, 4), (16, 6, 5), (16, 7, 4), (16, 7, 5),]
        );
        // A z16 tile come alone stays while the z15 tile it lies in is drawn
        let mut tiled = TiledLabels::default();

        tiled.insert_alone(tile_key(16, 6, 4), tile_key(14, 1, 1), tile(&[0], &[0], 0.0));
        tiled.let_go_alone(&[further]);
        assert_eq!(tiled.missing(&[tile_key(16, 6, 4)]).count(), 0);
    }

    #[test]
    fn a_tile_cut_again_without_its_labels_keeps_the_former_ones_until_a_labels_task_brings_them() {
        let mut tiled = TiledLabels::default();

        // Never labelled: missing as it was
        tiled.cut_without_labels(1);
        assert_eq!(tiled.missing(&[1]).count(), 1);

        tiled.insert(1, 1, tile(&[0], &[0], 0.0));
        assert_eq!(tiled.missing(&[1]).count(), 0);
        tiled.cut_without_labels(1);
        assert_eq!(tiled.missing(&[1]).count(), 1);
        assert!(
            tiled
                .joined(&[1], 16.0)
                .is_some_and(|joined| joined.anchors == [0.0, 0.0])
        );

        // Brought, then the cut comes: not asked twice
        tiled.insert_alone(1, 1, tile(&[0], &[0], 5.0));
        tiled.cut_without_labels(1);
        assert_eq!(tiled.missing(&[1]).count(), 0);
    }

    #[test]
    fn the_same_tiles_are_joined_once() {
        let mut tiled = TiledLabels::default();

        tiled.insert(1, 1, tile(&[0], &[0], 0.0));
        assert!(tiled.joined(&[1, 2], 16.0).is_some());
        assert!(tiled.joined(&[1, 2], 16.0).is_none());
        // A tile without labels drawn changes nothing; one let go does
        assert!(tiled.joined(&[2, 1], 16.0).is_none());
        tiled.remove(1);
        assert_eq!(tiled.joined(&[1], 16.0), Some(JoinedLabels::default()));
    }

    #[test]
    fn a_style_layer_shows_by_the_map_s_zoom_not_by_its_tile_s() {
        // Style layer 1 from zoom 17: its labels cut in a z17 tile near the camera stay hidden at map zoom 16.5
        let mut tiled = TiledLabels::default();
        let near = tile_key(17, 0, 0);

        tiled.set_zooms(r#"{"layers":[{"type":"symbol"},{"type":"symbol","minzoom":17}]}"#);
        tiled.insert(near, near, tile(&[1, 0], &[0, 1], 0.0));

        let at = |joined: Option<JoinedLabels>| -> Vec<f64> {
            joined.unwrap_or_default().anchors.iter().step_by(2).copied().collect()
        };

        assert_eq!(at(tiled.joined(&[near], 16.5)), [1.0]);
        // The same tiles at the same zoom: not joined again; past 17, the layer shows
        assert!(tiled.joined(&[near], 16.6).is_none());
        assert_eq!(at(tiled.joined(&[near], 17.0)), [0.0, 1.0]);
        // A hidden label's quads go with it: label 0's icon and glyph
        let joined = tiled.joined(&[near], 16.0).unwrap_or_default();

        assert_eq!(joined.quads.len(), QUAD_FLOATS);
    }

    #[test]
    fn the_labels_come_from_tiles_no_deeper_than_the_map_s_zoom() {
        // At map zoom 16.4 the z17 tiles drawn near the camera give way to their z16 tile, each once; the z15 tile far
        // away gives its own
        let (near_a, near_b, near_c, far) = (
            tile_key(17, 10, 20),
            tile_key(17, 11, 21),
            tile_key(17, 12, 20),
            tile_key(15, 2, 5),
        );
        let label_tiles = TiledLabels::label_tiles(&[far, near_a, near_b, near_c], 16, 16);

        assert_eq!(label_tiles, [tile_key(16, 5, 10), tile_key(16, 6, 10), far]);

        // Those whose labels are not here are asked alone; they stay while a tile drawn lies in them
        let mut tiled = TiledLabels::default();

        tiled.insert(far, far, tile(&[0], &[0], 0.0));
        tiled.insert(near_a, near_a, tile(&[0], &[0], 1.0));
        assert_eq!(
            tiled.missing(&label_tiles).collect::<Vec<_>>(),
            [tile_key(16, 5, 10), tile_key(16, 6, 10)]
        );
        tiled.insert_alone(tile_key(16, 5, 10), tile_key(14, 1, 2), tile(&[0], &[0], 10.0));

        let at = |joined: Option<JoinedLabels>| -> Vec<f64> {
            joined.unwrap_or_default().anchors.iter().step_by(2).copied().collect()
        };

        // The z17 tile's own labels are not shown: its z16 tile's are
        assert_eq!(at(tiled.joined(&label_tiles, 16.4)), [10.0, 0.0]);
        tiled.let_go_alone(&[far, near_b]);
        assert_eq!(tiled.missing(&label_tiles).count(), 1);
        // Cut again under a new style: asked again, shown until the new ones come
        tiled.alone_outdated();
        assert_eq!(tiled.missing(&label_tiles).count(), 2);
        assert!(tiled.joined(&label_tiles, 16.4).is_none());
        tiled.let_go_alone(&[far]);
        assert_eq!(tiled.missing(&label_tiles).count(), 2);
    }
}
