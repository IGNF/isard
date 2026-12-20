//! Vector tiles on the GPU, without knowing what a map is: what a tile's task made ready (`ReadyTile`: the fills'
//! triangles, the lines' pieces and their table, the buildings' blocks, the circles, each sublayer's range of them)
//! uploaded at the frame's upload step (`frame::upload`) into the buffers its draws name (`UploadedTile`); each
//! frame, a layer's draw list over its tiles in view (`list_draws`), its sublayers' rules at the frame's zoom
//! (`sublayer_at`) and their uniforms (`SublayerSlots`, `own_slots`), from the camera's values given that frame
//! (`TileFrame`), as `MapLibre`'s painter reads its transform.
//!
//! The tile itself is the content of its node in its layer's tree (`spatial::SpatialTree::content`), held by the
//! engine beside the domain's layer: these buffers, with what the picking reads of it and the parts not yet ported.
//!
//! A frame draws sublayer after sublayer, each over every tile in view, so that the style's order holds across the
//! tiles: a translucent line sublayer takes one stencil reference for all its tiles, a fill sublayer in relief one
//! shadow volume.

use super::draw::{Blocks, DrawList, Material, Pass, Passes, Span};
use super::material::Point;
use crate::scene::pieces::{BUCKETS, PARTS_STRIDE, RELIEF_SEGMENTS};
use crate::scene::{bounds, points};
use glam::DVec2;
use isard_data::style::layer::{Kind, LayerAtZoom, LayerRule};
use isard_rhi::memory::{Buffer, BufferUse, Gpu, Group, Handle, Object, Table, TableFormat};
use std::ops::Range;

/// Bytes of a sublayer's slot in a layer's uniform buffers (the offset alignment of uniform bindings)
pub const SLOT: u64 = isard_rhi::memory::UNIFORM_SLOT as u64;
/// How far the glow of a lit line spreads past its width at night (CSS pixels)
const LIT_LINE_GLOW_PX: f64 = 10.0;

/// The passes of the vector tiles' lists: their blocks', their lines' and circles' picking and their flat fills' ids,
/// their glow's lights
pub const TILE_PASSES: Passes = Passes::NONE
    .with(Pass::Color)
    .with(Pass::Depth)
    .with(Pass::Lights)
    .with(Pass::Pick);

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
    /// Blocks of the raised sublayers (`material::BLOCK_ATTRIBUTES`' layout), as bytes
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
            // frame, they filled the page's transfer buffer and held it until the GPU process caught up
            blocks: gpu.buffer(BufferUse::Vertices, ready.blocks),
            block_indices: gpu.buffer(BufferUse::Indices, bytemuck::cast_slice(ready.block_indices)),
            block_ranges: ready.block_ranges.clone(),
            points: gpu.buffer(BufferUse::Vertices, bytemuck::cast_slice(&circles)),
            circle_ranges: ready.circle_ranges.clone(),
        })
    }

    /// Its fills' vertices (as bytes) and triangles uploaded again (made again with their prisms), their ranges
    pub fn upload_fills(&mut self, gpu: &dyn Gpu, (vertices, indices): (&[u8], &[u32]), ranges: Vec<[(u32, u32); 2]>) {
        self.fill_vertices = gpu.buffer(BufferUse::Vertices, vertices);
        self.fill_indices = gpu.buffer(BufferUse::Indices, bytemuck::cast_slice(indices));
        self.fill_ranges = ranges;
    }

    /// The fill ranges of sublayer `s`: its top cap, and the rest of its prism `in_relief`
    #[must_use]
    pub fn sublayer_fills(&self, s: usize, in_relief: bool) -> [(u32, u32); 2] {
        self.fill_ranges
            .get(s)
            .map_or([(0, 0); 2], |&[top, rest]| [top, if in_relief { rest } else { (0, 0) }])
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
    /// The screen's size (CSS pixels)
    pub size: (f64, f64),
    /// Device pixels per CSS pixel
    pub pixel_ratio: f64,
    /// The view's inverse matrix, from clip space back to the world
    pub inverse: [f32; 16],
    /// Over the relief
    pub relief: bool,
    /// The relief's ground depth is there to read
    pub ground_depth: bool,
    /// The icon atlas's size (texels), (0, 0) for none
    pub atlas: (u32, u32),
    /// How dark the night is, 0 by day
    pub night: f32,
    /// Where the patterns are anchored (`isard_layers::vector_tiles::style_layers::pattern_origin`)
    pub pattern: [f32; 4],
}

/// `rule` at `zoom`, shown only if its layer is (`shown`) and its kind is not draped (`flat_draped`: its fills and
/// lines draped on the relief by a raster layer in their place)
#[must_use]
pub fn sublayer_at(rule: &LayerRule, zoom: f64, (shown, flat_draped): (bool, bool)) -> LayerAtZoom {
    let mut at = rule.at(zoom);

    at.shows &= shown && !(flat_draped && matches!(rule.kind, Kind::Fill | Kind::Line));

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
    inverse: [f32; 16],
    screen: [f32; 4],
    /// Its layer of the pixels' colors over the relief, -1 for none
    pixels: [f32; 4],
}

/// The bytes of a slot holding `value`
#[must_use]
pub fn slot<T: bytemuck::Pod>(value: &T) -> [u8; SLOT as usize] {
    let mut bytes = [0u8; SLOT as usize];
    let value = bytemuck::bytes_of(value);

    bytes[..value.len()].copy_from_slice(value);

    bytes
}

/// The two slots of sublayer `at` at `frame`: what it draws, then its fills' outlines (as lines of the sublayer) or a
/// lit line sublayer's glow at night. `translate`: its translation on the ground (Mercator); `pixels`: its layer of
/// the pixels' colors over the relief; `blocks`: a raised sublayer's slot (the buildings' uniforms)
#[must_use]
pub fn own_slots(
    at: &LayerAtZoom,
    frame: &TileFrame,
    (translate, pixels): (DVec2, Option<usize>),
    blocks: impl FnOnce() -> [u8; SLOT as usize],
) -> [[u8; SLOT as usize]; 2] {
    let whole = frame.zoom.floor();
    let atlas = [frame.atlas.0 as f32, frame.atlas.1 as f32];
    let segments = if frame.relief { RELIEF_SEGMENTS } else { 1 } as f32;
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
                zoom: [
                    whole as f32,
                    (frame.zoom - whole) as f32,
                    f32::from(u8::from(frame.relief)),
                    f32::from(u8::from(frame.ground_depth)),
                ],
                translate: [tx, ty, atlas[0], atlas[1]],
                inverse: frame.inverse,
                screen: [
                    (frame.size.0 * frame.pixel_ratio) as f32,
                    (frame.size.1 * frame.pixel_ratio) as f32,
                    0.0,
                    0.0,
                ],
                pixels: [pixels.map_or(-1.0, |k| k as f32), 0.0, 0.0, 0.0],
            })
        }
        // Facing the screen, no extra radius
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
/// uniforms (a slot a sublayer, in each tile's group, 2) and what the sublayer draws (two slots a sublayer: `own_slots`,
/// in the layer's group, 3)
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
    /// made again by the backend: they bind the buffers')
    pub fn reserve(&mut self, gpu: &dyn Gpu, sublayers: usize) {
        if sublayers > self.capacity {
            self.capacity = 2 * sublayers;
            self.features = gpu.uniforms(self.capacity as u64 * SLOT);
            self.own = gpu.uniforms(2 * self.capacity as u64 * SLOT);
        }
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
    /// Over the relief, its pieces sorted by their parts: each sublayer's four buckets (start, count)
    pub buckets: Option<&'a [[(u32, u32); 4]]>,
}

impl DrawnTile<'_> {
    /// The pieces of sublayer `s` (first, end) if it has some and the tile's lines are in view
    #[must_use]
    fn lines_shown(&self, s: usize) -> Option<(u32, u32)> {
        shown_range(&self.uploaded.line_ranges, s, self.shown.1)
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

    /// The spans of its pieces of sublayer `s` in view: over the relief, sorted by their parts, each bucket with the
    /// vertices of its parts, told by the first vertex (`lines.wgsl`'s `PARTS_STRIDE`); else all with the vertices of
    /// the most parts
    fn line_spans(&self, s: usize, relief: bool) -> impl Iterator<Item = Span> + use<> {
        let segments = if relief { RELIEF_SEGMENTS } else { 1 };
        let shown = self.lines_shown(s);
        let buckets = self
            .buckets
            .and_then(|b| b.get(s).copied())
            .filter(|_| relief && shown.is_some());
        let whole = shown
            .filter(|_| buckets.is_none())
            .map(|range| Span::instances(range, (0, 2 * (segments + 1))));
        let sorted = buckets.into_iter().flat_map(|buckets| {
            BUCKETS.iter().zip(buckets).map(|(&parts, (start, count))| {
                let first = parts * PARTS_STRIDE;

                Span::instances((start, start + count), (first, first + 2 * (parts + 1)))
            })
        });

        whole.into_iter().chain(sorted)
    }
}

/// The range of sublayer `s` among `ranges`, if it is not empty and `shown`
fn shown_range(ranges: &[(u32, u32)], s: usize, shown: bool) -> Option<(u32, u32)> {
    ranges.get(s).copied().filter(|&(first, end)| shown && end > first)
}

/// A layer's draw list of the frame into `list`, and per sublayer its two parts among the draws into `parts`: per
/// sublayer shown (`shows`: shown, translucent), a draw per tile with something of it in view, in the tiles' order:
/// its fills, lines, circles or blocks, then its fills' outlines or its lit lines' glow. A draw's bindings are its
/// slot of the sublayers' (`SublayerSlots::group`): the sublayer's own (`2 s`), or its outlines' or glow's (`2 s + 1`).
/// `passes`: the list's, `TILE_PASSES` in the frame, the off-frame pass alone into a page of the ground
pub fn list_draws<'a>(
    (list, parts): (&mut DrawList, &mut Vec<[Range<usize>; 2]>),
    (at, shows): (&[LayerAtZoom], &[(bool, bool)]),
    tiles: &(impl Iterator<Item = DrawnTile<'a>> + Clone),
    (relief, passes): (bool, Passes),
) {
    list.clear(passes);
    parts.clear();
    for (s, at) in at.iter().enumerate() {
        // Each part of a sublayer its own runs: its stencil prepared anew (`DrawList::split`)
        list.split();

        let start = list.count();
        // Some(translucent) for a sublayer shown
        let translucency = shows
            .get(s)
            .filter(|&&(shows, _)| shows)
            .map(|&(_, translucent)| translucent);
        let (own, outline) = (Handle(2 * s as u32), Handle(2 * s as u32 + 1));
        let lines = |list: &mut DrawList, material, slot| {
            for tile in tiles.clone() {
                list.push_spans(material, (Handle(tile.node), slot), tile.line_spans(s, relief));
            }
        };

        match (at.kind, translucency) {
            (_, None) => {}
            (Kind::Fill, Some(_)) => {
                let material = Material::TileFills { volume: relief };

                for tile in tiles.clone().filter(|t| t.shown.0) {
                    list.push(
                        material,
                        (Handle(tile.node), own),
                        &tile.uploaded.sublayer_fills(s, relief),
                    );
                }
            }
            (Kind::Line, Some(translucent)) => lines(list, Material::TileLines { translucent }, own),
            (Kind::Circle, Some(_)) => {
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
            (Kind::Extrusion, Some(translucent)) => {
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

        match (at.kind, translucency) {
            // Its outlines (`fill-outline-color`), as lines of the sublayer
            (Kind::Fill, Some(translucent)) => lines(list, Material::TileLines { translucent }, outline),
            (Kind::Line, Some(_)) if at.lit => lines(list, Material::TileGlow, outline),
            _ => {}
        }
        parts.push([start..middle, middle..list.count()]);
    }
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
        }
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
