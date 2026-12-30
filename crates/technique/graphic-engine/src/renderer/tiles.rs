//! Vector tiles on the GPU, without knowing what a map is: what a tile's task made ready (`ReadyTile`: the fills'
//! triangles, the lines' pieces and their table, the buildings' blocks, the circles, each sublayer's range of them)
//! uploaded at the frame's upload step (`frame::upload`) into the buffers its draws name (`UploadedTile`); each
//! frame, a layer's draw list over its tiles in view (`list_draws`), its sublayers' rules at the frame's zoom
//! (`sublayer_at`) and their uniforms (`SublayerSlots`, `own_slots`), from the camera's values given that frame
//! (`TileFrame`), as `MapLibre`'s painter reads its transform.
//!
//! The tile itself is the content of its node in its layer's tree (`spatial::SpatialTree::content`), held by the
//! engine beside the domain's layer: these buffers, with what the picking reads of it.
//!
//! A frame draws sublayer after sublayer, each over every tile in view, so that the style's order holds across the
//! tiles: a translucent line sublayer takes one stencil reference for all its tiles.

use super::draw::{Blocks, DrawList, Material, Pass, Passes, Span};
use crate::scene::sorted_points::Point;
use crate::scene::{bounds, points};
use glam::DVec2;
use isard_data::style::layer::{Kind, LayerAtZoom, LayerRule};
use isard_rhi::memory::{Buffer, BufferUse, Gpu, Group, Handle, Object, Table, TableFormat};
use std::ops::Range;

/// Bytes of a sublayer's slot in a layer's uniform buffers (the offset alignment of uniform bindings)
pub const SLOT: u64 = isard_rhi::memory::UNIFORM_SLOT as u64;
/// How far the glow of a lit line spreads past its width at night (CSS pixels)
const LIT_LINE_GLOW_PX: f64 = 10.0;

/// The passes of the vector tiles' list in the frame: their blocks', their lines' and circles' picking, their glow's
/// lights
pub const TILE_PASSES: Passes = Passes::NONE
    .with(Pass::Color)
    .with(Pass::Depth)
    .with(Pass::Lights)
    .with(Pass::Pick);

/// Where a list of a layer's draws is drawn: the frame (its circles, its blocks, its lit lines' glow, and its lines for
/// the picking alone), or a page of the ground (its fills and lines, off the frame: `ground_pages`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Into {
    /// The frame's passes (`TILE_PASSES`)
    Frame,
    /// A page of the ground, off the frame; its sublayers' slots come after those of `first` sublayers (the slots
    /// of the zoom the page is drawn at: `ground_pages::tile_zoom`)
    Page {
        /// Sublayers whose slots come before the page's
        first: u32,
    },
}

/// A vector tile as its task made it, ready to upload: its buffers as bytes, each sublayer's range of them (first,
/// end), checked against the buffers' lengths
pub struct ReadyTile<'a> {
    /// Fill vertices (`scene::shapes::Vertex`), as bytes
    pub vertices: &'a [u8],
    /// Their triangles
    pub indices: &'a [u32],
    /// Per sublayer: its top cap, then the rest of its prism (indices)
    pub fill_ranges: Vec<[(u32, u32); 2]>,
    /// Whether the prisms were built (the fills drawn in relief)
    pub prism: bool,
    /// Line pieces with their bends (`PIECE_BYTES` each), as bytes
    pub pieces: &'a [u8],
    /// Feature and length of each line
    pub line_table: &'a [f32],
    /// Per sublayer, its pieces
    pub line_ranges: Vec<(u32, u32)>,
    /// Blocks of the raised sublayers (`material::blocks::BLOCK_ATTRIBUTES`' layout), as bytes
    pub blocks: &'a [u8],
    /// Their triangles
    pub block_indices: &'a [u32],
    /// Per sublayer, its blocks' triangles
    pub block_ranges: Vec<(u32, u32)>,
    /// Its circles' points (Mercator, interleaved)
    pub circle_points: &'a [f64],
    /// Each point's feature
    pub circle_feature: &'a [u32],
    /// Per sublayer, its points
    pub circle_ranges: Vec<(u32, u32)>,
    /// The south-west corner of its fills and lines (Mercator)
    pub min: DVec2,
    /// Their north-east corner
    pub max: DVec2,
    /// Per sublayer, the box of its fills (two corners, Mercator; inverted without any); empty: not known
    pub fill_boxes: Vec<[DVec2; 2]>,
    /// Per sublayer, the box of its lines, the same
    pub line_boxes: Vec<[DVec2; 2]>,
}

impl ReadyTile<'_> {
    /// Its extent (Mercator): that of its fills and lines, else of its circles (a tile of points alone)
    #[must_use]
    pub fn extent(&self) -> (DVec2, DVec2) {
        if (self.max - self.min).max_element() > 0.0 {
            return (self.min, self.max);
        }

        bounds(&points(self.circle_points)).unwrap_or((self.min, self.max))
    }
}

/// A vector tile's buffers on the GPU, each sublayer's range of them; its circles offsets from `origin`
pub struct UploadedTile {
    /// The middle of its extent (Mercator): the origin of its circles' offsets, and its anchor's
    pub origin: DVec2,
    /// Its fills' vertices (`scene::shapes::Vertex`)
    pub fill_vertices: Buffer,
    /// Their triangles
    pub fill_indices: Buffer,
    /// Per sublayer: its top cap, then the rest of its prism (indices)
    pub fill_ranges: Vec<[(u32, u32); 2]>,
    /// Whether its fills' prisms are built (drawn in relief)
    pub prism: bool,
    /// Its line pieces (`PIECE_BYTES` each)
    pub pieces: Buffer,
    /// The table of its lines: each one's feature and length
    pub line_table: Table,
    /// Per sublayer: its pieces
    pub line_ranges: Vec<(u32, u32)>,
    /// Its blocks
    pub blocks: Buffer,
    /// Their triangles
    pub block_indices: Buffer,
    /// Per sublayer: its blocks' triangles
    pub block_ranges: Vec<(u32, u32)>,
    /// Its circles (`Point`)
    pub points: Buffer,
    /// Per sublayer, its circles
    pub circle_ranges: Vec<(u32, u32)>,
    /// Per sublayer, the box of its fills (two corners, Mercator; inverted without any); empty: not known
    pub fill_boxes: Vec<[DVec2; 2]>,
    /// Per sublayer, the box of its lines, the same
    pub line_boxes: Vec<[DVec2; 2]>,
}

/// Whether sublayer `s` reaches into `within` (two corners) by its box among `boxes`; a sublayer with no box known
/// reaches everywhere
fn reaches(boxes: &[[DVec2; 2]], s: usize, within: Option<(DVec2, DVec2)>) -> bool {
    match (boxes.get(s), within) {
        (Some([low, high]), Some((min, max))) => low.cmple(max).all() && high.cmpge(min).all(),
        _ => true,
    }
}

impl UploadedTile {
    /// `ready` written into `gpu`'s memory
    ///
    /// # Errors
    ///
    /// Its line table past the GPU's largest table
    pub fn upload(gpu: &dyn Gpu, ready: &ReadyTile) -> Result<Self, String> {
        let (min, max) = ready.extent();
        let origin = (min + max) / 2.0;
        let line_table = gpu.table(TableFormat::Rg32Float, ready.line_table.len() / 2)?;
        let circles: Vec<Point> = points(ready.circle_points)
            .iter()
            .zip(ready.circle_feature)
            .map(|(&p, &feature)| Point::new(p - origin, feature))
            .collect();

        gpu.write_table(&line_table, bytemuck::cast_slice(ready.line_table));

        Ok(Self {
            origin,
            fill_vertices: gpu.buffer(BufferUse::Vertices, ready.vertices),
            fill_indices: gpu.buffer(BufferUse::Indices, bytemuck::cast_slice(ready.indices)),
            fill_ranges: ready.fill_ranges.clone(),
            prism: ready.prism,
            pieces: gpu.buffer(BufferUse::Instances, ready.pieces),
            line_table,
            line_ranges: ready.line_ranges.clone(),
            // A large tile's blocks (a pitched view's far tiles of a city: 10 MB and more) at once, mapped at
            // creation: a copy into memory of their own. Written into the queue (`write_buffer`), even a part a
            // frame, they would fill the page's transfer buffer and hold it until the GPU process catches up
            blocks: gpu.buffer(BufferUse::Vertices, ready.blocks),
            block_indices: gpu.buffer(BufferUse::Indices, bytemuck::cast_slice(ready.block_indices)),
            block_ranges: ready.block_ranges.clone(),
            points: gpu.buffer(BufferUse::Vertices, bytemuck::cast_slice(&circles)),
            circle_ranges: ready.circle_ranges.clone(),
            fill_boxes: ready.fill_boxes.clone(),
            line_boxes: ready.line_boxes.clone(),
        })
    }

    /// The fill range of sublayer `s`: its triangles
    #[must_use]
    pub fn sublayer_fills(&self, s: usize) -> (u32, u32) {
        self.fill_ranges.get(s).map_or((0, 0), |&[top, _]| top)
    }

    /// What its buffers hold on the GPU (bytes)
    #[must_use]
    pub fn bytes(&self) -> usize {
        let buffers: u64 = [
            &self.fill_vertices,
            &self.fill_indices,
            &self.pieces,
            &self.blocks,
            &self.block_indices,
            &self.points,
        ]
        .into_iter()
        .map(Buffer::size)
        .sum();

        buffers as usize + self.line_table.bytes()
    }
}

/// What the frame's camera gives the tiles' uniforms, in values: no camera kept by a tile
pub struct TileFrame {
    /// The camera's zoom
    pub zoom: f64,
    /// Its center (Mercator)
    pub center: DVec2,
    /// Device pixels per CSS pixel
    pub pixel_ratio: f64,
    /// The icon atlas's size (texels), (0, 0) for none
    pub atlas: (u32, u32),
    /// How dark the night is, 0 by day
    pub night: f32,
    /// Where the patterns are anchored (`isard_layers::vector_tiles::style_layers::pattern_origin`)
    pub pattern: [f32; 4],
}

/// `rule` at `zoom`, shown only if its layer is (`shown`)
#[must_use]
pub fn sublayer_at(rule: &LayerRule, zoom: f64, shown: bool) -> LayerAtZoom {
    let mut at = rule.at(zoom);

    at.shows &= shown;

    at
}

/// A line sublayer's slot, as the vector tiles' line declarations read it (`shaders`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LineSlot {
    dash: [f32; 4],
    params: [f32; 4],
    joins: [f32; 4],
    atlas: [f32; 4],
}

/// A fill sublayer's slot, as `vectors/fills.wgsl` reads it
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FillSlot {
    center_hi: [f32; 2],
    center_lo: [f32; 2],
    pattern: [f32; 4],
    zoom: [f32; 4],
    translate: [f32; 4],
}

/// The bytes of a slot holding `value`
#[must_use]
pub fn slot<T: bytemuck::Pod>(value: &T) -> [u8; SLOT as usize] {
    let mut bytes = [0u8; SLOT as usize];
    let value = bytemuck::bytes_of(value);

    bytes[..value.len()].copy_from_slice(value);

    bytes
}

/// How far a pattern at `zoom` has faded from the whole zoom's into the next's, twice as fine (0 to 1): over the last
/// fifth of the zoom, so that one pattern alone shows most of the time. isard's own: `MapLibre` fades over time once a
/// whole zoom is passed, one pattern alone at rest
#[must_use]
pub fn pattern_fade(zoom: f64) -> f32 {
    const FROM: f64 = 0.8;

    let t = ((zoom - zoom.floor() - FROM) / (1.0 - FROM)).clamp(0.0, 1.0);

    (t * t * (3.0 - 2.0 * t)) as f32
}

/// The two slots of sublayer `at` at `frame`: what it draws, then its fills' outlines (as lines of the sublayer) or a
/// lit line sublayer's glow at night. `translate`: its translation on the ground (Mercator); `blocks`: a raised
/// sublayer's slot (the buildings' uniforms)
#[must_use]
pub fn own_slots(
    at: &LayerAtZoom,
    frame: &TileFrame,
    translate: DVec2,
    blocks: impl FnOnce() -> [u8; SLOT as usize],
) -> [[u8; SLOT as usize]; 2] {
    let whole = frame.zoom.floor();
    let atlas = [frame.atlas.0 as f32, frame.atlas.1 as f32];
    // A piece is drawn in one part: the lines are in the ground's pages, flat. Their picking and their glow, drawn in
    // the frame, are then straight between a piece's ends: over a sharp ridge its middle can be under the ground
    let segments = 1.0;
    let (tx, ty) = (translate.x as f32, translate.y as f32);
    let line = LineSlot {
        dash: at.dash,
        params: [segments, f32::from(at.cap as u8), 0.0, 0.0],
        joins: [f32::from(at.join as u8), at.miter_limit, tx, ty],
        atlas: [atlas[0], atlas[1], 0.0, 0.0],
    };
    let own = match at.kind {
        Kind::Line => slot(&line),
        Kind::Fill => {
            let ((xh, xl), (yh, yl)) = (crate::scene::split(frame.center.x), crate::scene::split(frame.center.y));

            slot(&FillSlot {
                center_hi: [xh, yh],
                center_lo: [xl, yl],
                pattern: frame.pattern,
                zoom: [whole as f32, pattern_fade(frame.zoom), 0.0, 0.0],
                translate: [tx, ty, atlas[0], atlas[1]],
            })
        }
        // Facing the screen, no blur of the layer's own (each feature has its own)
        Kind::Circle => slot(&[0f32; 4]),
        Kind::Extrusion => blocks(),
    };
    let more = if at.kind == Kind::Line && at.lit {
        LineSlot {
            params: [segments, 1.0, (LIT_LINE_GLOW_PX * frame.pixel_ratio) as f32, 0.0],
            atlas: [atlas[0], atlas[1], 0.55 * frame.night, 0.0],
            ..line
        }
    } else {
        line
    };

    [own, slot(&more)]
}

/// A layer's uniform buffers of its sublayers, a slot of `SLOT` bytes each, read at their offsets: the feature
/// uniforms (a slot a sublayer, in each tile's group, 2) and what the sublayer draws (two slots a sublayer:
/// `own_slots`, in the layer's group, 3)
pub struct SublayerSlots {
    /// Per sublayer, a slot: its feature uniforms
    pub features: Buffer,
    /// Per sublayer, two slots: what it draws, then its fills' outlines or its glow
    pub own: Buffer,
    /// Sublayers they hold
    capacity: usize,
}

impl SublayerSlots {
    /// Room for 64 sublayers
    #[must_use]
    pub fn new(gpu: &dyn Gpu) -> Self {
        let capacity = 64;

        Self {
            features: gpu.uniforms(capacity as u64 * SLOT),
            own: gpu.uniforms(2 * capacity as u64 * SLOT),
            capacity,
        }
    }

    /// Room for `sublayers`: larger buffers (twice as large as needed) when they have none (the groups binding them
    /// made again by the backend: they bind the buffers'). Whether they were made again, empty: to write whole
    pub fn reserve(&mut self, gpu: &dyn Gpu, sublayers: usize) -> bool {
        let grows = sublayers > self.capacity;

        if grows {
            self.capacity = 2 * sublayers;
            self.features = gpu.uniforms(self.capacity as u64 * SLOT);
            self.own = gpu.uniforms(2 * self.capacity as u64 * SLOT);
        }

        grows
    }

    /// The layer's group (3) at slot `slot` of what the sublayers draw, binding `bound` besides
    #[must_use]
    pub fn group<'a>(&'a self, slot: usize, bound: &[Option<Object>]) -> Group<'a> {
        Group::new(&self.own, bound).at((slot as u64 * SLOT) as u32)
    }
}

/// A tile drawn this frame as its layer's list reads it
#[derive(Clone, Copy)]
pub struct DrawnTile<'a> {
    /// Its node: its draws' mesh (`Handle(node)`)
    pub node: u32,
    /// Its buffers
    pub uploaded: &'a UploadedTile,
    /// In view this frame: its fills, its lines, its blocks
    pub shown: (bool, bool, bool),
    /// The extent its fills and lines are drawn for (a page of the ground's, with a margin for the lines' widths): a
    /// sublayer with nothing of the tile in it is left out. None: all of them
    pub within: Option<(DVec2, DVec2)>,
}

impl DrawnTile<'_> {
    /// The pieces of sublayer `s` (first, end) if it has some and the tile's lines are in view, within the extent
    /// drawn unless the sublayer is `moved` (a translation: its box is not where it shows)
    #[must_use]
    fn lines_shown(&self, s: usize, moved: bool) -> Option<(u32, u32)> {
        let reached = moved || reaches(&self.uploaded.line_boxes, s, self.within);

        shown_range(&self.uploaded.line_ranges, s, self.shown.1 && reached)
    }

    /// Whether its fills of sublayer `s` are in view, within the extent drawn unless the sublayer is `moved`
    #[must_use]
    fn fills_shown(&self, s: usize, moved: bool) -> bool {
        self.shown.0 && (moved || reaches(&self.uploaded.fill_boxes, s, self.within))
    }

    /// The points of sublayer `s` (first, end) if it has some and the tile's lines are in view
    #[must_use]
    fn circles_shown(&self, s: usize) -> Option<(u32, u32)> {
        shown_range(&self.uploaded.circle_ranges, s, self.shown.1)
    }

    /// The blocks' triangles of sublayer `s` (first, end) if it has some and the tile's blocks are in view
    #[must_use]
    fn blocks_shown(&self, s: usize) -> Option<(u32, u32)> {
        shown_range(&self.uploaded.block_ranges, s, self.shown.2)
    }

    /// The span of its pieces of sublayer `s` in view, each drawn in one part
    fn line_spans(&self, s: usize, moved: bool) -> impl Iterator<Item = Span> + use<> {
        self.lines_shown(s, moved)
            .map(|range| Span::instances(range, (0, 4)))
            .into_iter()
    }
}

/// The range of sublayer `s` among `ranges`, if it is not empty and `shown`
fn shown_range(ranges: &[(u32, u32)], s: usize, shown: bool) -> Option<(u32, u32)> {
    ranges.get(s).copied().filter(|&(first, end)| shown && end > first)
}

/// A layer's draw list into `list`, and per sublayer its two parts among the draws into `parts`: per sublayer shown
/// (`shows`: shown, translucent), a draw per tile with something of it in view, in the tiles' order. `into` a page of
/// the ground: its fills, then their outlines, and its lines. `into` the frame: its circles and its blocks, its lit
/// lines' glow, and its lines for the picking pass alone (the ground's pages show them and the fills). A draw's
/// bindings are its slot of the sublayers' (`SublayerSlots::group`): the sublayer's own (`2 s`), or its outlines' or
/// glow's (`2 s + 1`), in a page after the slots of `Into::Page`'s `first` sublayers
pub fn list_draws<'a>(
    (list, parts): (&mut DrawList, &mut Vec<[Range<usize>; 2]>),
    (at, shows): (&[LayerAtZoom], &[(bool, bool)]),
    tiles: &(impl Iterator<Item = DrawnTile<'a>> + Clone),
    into: Into,
) {
    list.clear(match into {
        Into::Frame => TILE_PASSES,
        Into::Page { .. } => Passes::NONE.with(Pass::Offscreen),
    });
    parts.clear();

    let first = match into {
        Into::Frame => 0,
        Into::Page { first } => first,
    };

    let layers = at;
    // In a page, the sublayers past `s` whose fills went into sublayer `s`'s draws (`fill_run`)
    let mut merged_until = 0;

    for (s, at) in at.iter().enumerate() {
        // Each part of a sublayer its own runs: its stencil prepared anew (`DrawList::split`)
        list.split();

        let start = list.count();
        // Some(translucent) for a sublayer shown
        let translucency = shows
            .get(s)
            .filter(|&&(shows, _)| shows)
            .map(|&(_, translucent)| translucent);
        let slot = 2 * (first + s as u32);
        let (own, outline) = (Handle(slot), Handle(slot + 1));
        let moved = at.translate.map(f32::to_bits) != [0.0_f32.to_bits(); 2];
        let lines = |list: &mut DrawList, material, slot| {
            for tile in tiles.clone() {
                list.push_spans(material, (Handle(tile.node), slot), tile.line_spans(s, moved));
            }
        };

        match (at.kind, translucency, into) {
            (_, None, _) | (Kind::Fill, _, Into::Frame) | (Kind::Circle | Kind::Extrusion, _, Into::Page { .. }) => {}
            // Drawn with the first sublayer's draws, its slot the same
            (Kind::Fill, Some(_), Into::Page { .. }) if s < merged_until => {}
            // With the fills of the sublayers after it drawn with the same slots, a draw a tile for all of them where
            // their triangles follow each other (fills are cut to their tile: no tile's covers another's)
            (Kind::Fill, Some(_), Into::Page { .. }) => {
                merged_until = fill_run((layers, shows), tiles, s);
                push_fills(
                    list,
                    (Material::TileFills { under: at.under }, own),
                    tiles,
                    s..merged_until,
                    moved,
                );
            }
            (Kind::Line, Some(translucent), Into::Page { .. }) => lines(list, Material::TileLines { translucent }, own),
            (Kind::Line, Some(_), Into::Frame) => lines(list, Material::TilePickedLines, own),
            (Kind::Circle, Some(_), Into::Frame) => {
                for tile in tiles.clone() {
                    if let Some(range) = tile.circles_shown(s) {
                        list.push_spans(
                            Material::TileCircles,
                            (Handle(tile.node), own),
                            [Span::instances(range, (0, 4))],
                        );
                    }
                }
            }
            (Kind::Extrusion, Some(translucent), Into::Frame) => {
                let material = Material::Blocks {
                    translucent,
                    source: Blocks::Tiles,
                };

                for tile in tiles.clone() {
                    if let Some(range) = tile.blocks_shown(s) {
                        list.push(material, (Handle(tile.node), own), &[range]);
                    }
                }
            }
        }

        let middle = list.count();

        list.split();

        match (at.kind, translucency, into) {
            // Its outlines (`fill-outline-color`), as lines of the sublayer
            (Kind::Fill, Some(translucent), Into::Page { .. }) => {
                lines(list, Material::TileLines { translucent }, outline);
            }
            (Kind::Line, Some(_), Into::Frame) if at.lit => lines(list, Material::TileGlow, outline),
            _ => {}
        }
        parts.push([start..middle, middle..list.count()]);
    }
    // In the frame, the passes its draws take alone: a style of fills and lines, all in the ground's pages, is drawn
    // by the picking pass alone, not walked for the frame's colors
    if into == Into::Frame {
        list.passes = [Pass::Color, Pass::Depth, Pass::Lights, Pass::Pick]
            .into_iter()
            .filter(|&pass| list.runs().any(|(material, _)| material.passes().has(pass)))
            .fold(Passes::NONE, Passes::with);
    }
}

/// The fills of sublayers `run` (drawn with the first's slot `own`), a draw a tile where their triangles follow each
/// other
fn push_fills<'a>(
    list: &mut DrawList,
    (material, own): (Material, Handle),
    tiles: &(impl Iterator<Item = DrawnTile<'a>> + Clone),
    run: Range<usize>,
    moved: bool,
) {
    for tile in tiles.clone() {
        let mut span: Option<(u32, u32)> = None;

        for k in run.clone() {
            let range = tile.uploaded.sublayer_fills(k);

            if range.1 <= range.0 || !tile.fills_shown(k, moved) {
                continue;
            }
            span = match span {
                Some((first, end)) if end == range.0 => Some((first, range.1)),
                Some(done) => {
                    list.push(material, (Handle(tile.node), own), &[done]);
                    Some(range)
                }
                None => Some(range),
            };
        }
        if let Some(done) = span {
            list.push(material, (Handle(tile.node), own), &[done]);
        }
    }
}

/// The end of the run of fill sublayers from `s` drawn into a page with sublayer `s`'s slots: shown, at the same
/// opacity, over the raster layers' features or not alike (`under`), none moved (`own_slots`: a fill's slot is then the
/// frame's alone, its feature slot its opacity's), and none but the last with outlines in a tile (drawn after its
/// fills, under the next sublayer's)
fn fill_run<'a>(
    (at, shows): (&[LayerAtZoom], &[(bool, bool)]),
    tiles: &(impl Iterator<Item = DrawnTile<'a>> + Clone),
    s: usize,
) -> usize {
    let still = [0.0_f32.to_bits(); 2];
    let same = |k: usize| {
        at[k].kind == Kind::Fill
            && shows.get(k).is_some_and(|&(shows, _)| shows)
            && at[k].under == at[s].under
            && at[k].opacity.to_bits() == at[s].opacity.to_bits()
            && at[k].translate.map(f32::to_bits) == still
    };
    let outlined = |k: usize| tiles.clone().any(|tile| tile.lines_shown(k, false).is_some());

    if !same(s) {
        return s + 1;
    }

    let mut end = s + 1;

    while end < at.len() && same(end) && !outlined(end - 1) {
        end += 1;
    }

    end
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready(circle_points: &[f64], (min, max): (DVec2, DVec2)) -> ReadyTile<'_> {
        ReadyTile {
            vertices: &[],
            indices: &[],
            fill_ranges: Vec::new(),
            prism: false,
            pieces: &[],
            line_table: &[],
            line_ranges: Vec::new(),
            blocks: &[],
            block_indices: &[],
            block_ranges: Vec::new(),
            circle_points,
            circle_feature: &[],
            circle_ranges: Vec::new(),
            min,
            max,
            fill_boxes: Vec::new(),
            line_boxes: Vec::new(),
        }
    }

    #[test]
    fn a_sublayer_reaches_a_page_by_its_box_alone() {
        let boxes = [
            [DVec2::new(0.1, 0.1), DVec2::new(0.2, 0.2)],
            // No point: inverted
            [DVec2::INFINITY, DVec2::NEG_INFINITY],
        ];
        let page = Some((DVec2::new(0.15, 0.15), DVec2::new(0.5, 0.5)));
        let away = Some((DVec2::new(0.3, 0.3), DVec2::new(0.5, 0.5)));

        assert!(reaches(&boxes, 0, page));
        assert!(!reaches(&boxes, 0, away));
        assert!(!reaches(&boxes, 1, page));
        // No extent asked, or no box known (a tile made without them): everything
        assert!(reaches(&boxes, 0, None));
        assert!(reaches(&[], 0, away));
    }

    #[test]
    fn a_tile_of_points_alone_takes_their_extent_as_its_own() {
        let points = [0.25, 0.5, 0.75, 0.625];

        assert_eq!(
            ready(&points, (DVec2::ZERO, DVec2::ZERO)).extent(),
            (DVec2::new(0.25, 0.5), DVec2::new(0.75, 0.625))
        );
        assert_eq!(
            ready(&points, (DVec2::ZERO, DVec2::ONE)).extent(),
            (DVec2::ZERO, DVec2::ONE)
        );
    }
}
