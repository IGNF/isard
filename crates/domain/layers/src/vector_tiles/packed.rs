//! A prepared tile in one buffer (`pack`), as a worker hands it to the page and the page to the engine in one
//! call, the native application's threads to its frame alike; read back where it lies (`Packed::read`), without a
//! copy. The buffer is of 8-byte words, so that every array in it starts aligned for its numbers: first a word of flags
//! (`SOURCE_GIVEN`, `RESTYLED`, `LABELS_LATER`), then the byte length of each array in `Packed`'s order, then the
//! arrays, each taking a whole number of words.

use super::cut::CutTile;
use super::mesh::{TileMesh, TilePiece};
use super::style_layers::clamp_range;
use super::styles::StyledTile;
use crate::city::extrusion::Block;
use crate::labels::tile::TileLabels;
use bytemuck::Pod;
use glam::DVec2;
use isard_graphic_engine::renderer::tiles::ReadyTile;
use isard_graphic_engine::scene::shapes::Vertex;

/// How many arrays a packed tile holds
const ARRAYS: usize = 36;

// The bits of its word of flags
/// Its source tile's bytes are given
const SOURCE_GIVEN: u64 = 1;
/// It holds its styles alone, a restyle's result
const RESTYLED: u64 = 2;
/// Its labels come later, with a labels task
const LABELS_LATER: u64 = 4;

/// A tile prepared for the engine: its features styled, cut, and made ready for the GPU
#[derive(Debug, Default, PartialEq)]
pub struct PreparedTile {
    /// The styles of its features and what each is, in the order they are drawn
    pub styled: StyledTile,
    /// The names of the tile's layers read, which the features' sources number
    pub layer_names: Vec<String>,
    /// Its features cut to the tile, in the same order
    pub cut: CutTile,
    /// Its fills, lines and buildings ready for the GPU
    pub mesh: TileMesh,
}

/// A prepared tile read from its buffer: the arrays the engine installs it from, borrowed from the buffer
#[derive(Debug, PartialEq)]
pub struct Packed<'a> {
    /// Its features' styles alone, evaluated again under a style changed since the tile was cut (`pack_styles`): its
    /// other arrays empty
    pub restyled: bool,
    /// Its labels not in it (their glyphs still downloading, or their style not known yet when it was cut): a labels
    /// task of its tile brings them (`labels_later`)
    pub labels_later: bool,
    /// Its features' styles (`isard_data::style::TileStyles::to_floats`)
    pub styles: &'a [f32],
    /// Per styled feature, its layer among `layer_names` and its index in that layer (`u32::MAX` and 0: a background)
    pub features: &'a [u32],
    /// Per styled feature, its sublayer
    pub sublayer: &'a [u16],
    /// Its polygons' points (x, y each, Mercator)
    pub fill_points: &'a [f64],
    /// Where each ring starts among the points
    pub ring_start: &'a [u32],
    /// Where each polygon starts among the rings
    pub polygon_start: &'a [u32],
    /// The feature of each polygon
    pub fill_feature: &'a [u32],
    /// Where each sublayer's polygons start, and the end
    pub fill_start: &'a [u32],
    /// Its circles' points (x, y each, Mercator)
    pub circle_points: &'a [f64],
    /// The feature of each circle
    pub circle_feature: &'a [u32],
    /// Where each sublayer's circles start, and the end
    pub circle_start: &'a [u32],
    /// Its fills' vertices (`mesh::Vertex`, as bytes)
    pub vertices: &'a [u8],
    /// Its fills' triangles
    pub indices: &'a [u32],
    /// Per sublayer, the first and end of its fills' triangles
    pub fill_ranges: &'a [u32],
    /// Its lines' pieces (`mesh::TilePiece`, as bytes)
    pub pieces: &'a [u8],
    /// Per line, its feature and its length
    pub line_table: &'a [f32],
    /// Per sublayer, the first and end of its pieces
    pub line_ranges: &'a [u32],
    /// Its buildings' blocks (`city::extrusion::Block`, as bytes)
    pub blocks: &'a [u8],
    /// Their triangles
    pub block_indices: &'a [u32],
    /// Per sublayer, the first and end of its blocks' triangles
    pub block_ranges: &'a [u32],
    /// The extent of its points: min x, min y, max x, max y; then the box of each sublayer's fills, four numbers
    /// each, and of each sublayer's lines, the same (`TileMesh::fill_boxes`, `line_boxes`)
    pub bounds: &'a [f64],
    /// The names of the tile's layers read, one after the other (UTF-8), their lengths in `layer_name_lengths`
    pub layer_names: &'a [u8],
    /// The byte length of each layer name
    pub layer_name_lengths: &'a [u32],
    /// Its labels (`labels::tile::TileLabels`, the style asking for them): each label's style layer
    pub label_layers: &'a [u32],
    /// Their anchors (Mercator x, y)
    pub label_anchors: &'a [f64],
    /// Their texts' collision boxes
    pub label_boxes: &'a [f32],
    /// Their styles
    pub label_styles: &'a [f32],
    /// Their glyphs' quads, each naming its glyph by its code point and its font's number
    pub label_quads: &'a [f32],
    /// The lines their texts follow
    pub label_paths: &'a [f64],
    /// The fonts the quads name, each ended by a new line (UTF-8)
    pub label_fonts: &'a [u8],
    /// Each label's place in its source tile's labels, shared by the tiles cut from it
    pub label_ranks: &'a [u32],
    /// The glyphs the quads name: font number, code point, width, height each
    pub label_glyphs: &'a [u32],
    /// Their bitmaps one after the other
    pub label_bitmaps: &'a [u8],
    /// Each label's icon, its number among `label_icon_names` (-1: none)
    pub label_icons: &'a [i32],
    /// The sprite's images the icons show, each ended by a new line (UTF-8)
    pub label_icon_names: &'a [u8],
    /// The MVT bytes of the source tile it was cut from (empty: the source has no tile there), which the picking reads
    /// a feature's properties from; None when the task was not asked for them (the engine keeps them from another tile
    /// of the same source tile)
    pub source: Option<&'a [u8]>,
}

/// Writes `bytes` at the end of `words`, padded to a whole word
fn push(words: &mut Vec<u64>, bytes: &[u8]) {
    let start = words.len();

    words.resize(start + bytes.len().div_ceil(8), 0);
    bytemuck::cast_slice_mut::<u64, u8>(&mut words[start..])[..bytes.len()].copy_from_slice(bytes);
}

/// `tile` packed into one buffer with its `labels`, and `source`, its source tile's bytes if given
#[must_use]
pub fn pack(tile: &PreparedTile, labels: &TileLabels, source: Option<&[u8]>) -> Vec<u64> {
    let mesh = &tile.mesh;
    let (fills, circles) = (&tile.cut.fills, &tile.cut.circles);
    let pairs = |ranges: &[(u32, u32)]| -> Vec<u32> { ranges.iter().flat_map(|&(a, b)| [a, b]).collect() };
    let names = tile.layer_names.concat();
    let name_lengths: Vec<u32> = tile.layer_names.iter().map(|n| n.len() as u32).collect();
    let lines = |names: &[String]| -> String { names.iter().flat_map(|n| [n.as_str(), "\n"]).collect() };
    let (fonts, icons) = (lines(&labels.fonts), lines(&labels.icons));
    let bounds: Vec<f64> = [mesh.min.x, mesh.min.y, mesh.max.x, mesh.max.y]
        .into_iter()
        .chain(mesh.fill_boxes.iter().chain(&mesh.line_boxes).flatten().copied())
        .collect();

    Packed {
        restyled: false,
        labels_later: false,
        styles: &tile.styled.styles.to_floats(),
        features: &tile.styled.sources(),
        sublayer: &tile.cut.sublayer,
        fill_points: &fills.points,
        ring_start: &fills.ring_start,
        polygon_start: &fills.polygon_start,
        fill_feature: &fills.feature,
        fill_start: &fills.fill_start,
        circle_points: &circles.points,
        circle_feature: &circles.feature,
        circle_start: &circles.circle_start,
        vertices: bytemuck::cast_slice(&mesh.vertices),
        indices: &mesh.indices,
        fill_ranges: &pairs(&mesh.fill_ranges),
        pieces: bytemuck::cast_slice(&mesh.pieces),
        line_table: &mesh.line_table,
        line_ranges: &pairs(&mesh.line_ranges),
        blocks: bytemuck::cast_slice(&mesh.blocks),
        block_indices: &mesh.block_indices,
        block_ranges: &pairs(&mesh.block_ranges),
        bounds: &bounds,
        layer_names: names.as_bytes(),
        layer_name_lengths: &name_lengths,
        label_layers: &labels.layers,
        label_anchors: &labels.anchors,
        label_boxes: &labels.boxes,
        label_styles: &labels.styles,
        label_quads: &labels.quads,
        label_paths: &labels.paths,
        label_fonts: fonts.as_bytes(),
        label_ranks: &labels.ranks,
        label_glyphs: &labels.glyphs,
        label_bitmaps: &labels.bitmaps,
        label_icons: &labels.label_icons,
        label_icon_names: icons.as_bytes(),
        source,
    }
    .write()
}

/// A tile packed by `pack` (`words`) marked as come without its labels, whose glyphs are still downloading or whose
/// style was not known yet (its sprites still downloading): the tile drawn at once, its labels brought by a labels task
/// of its tile once they are in (as a tile's fills and lines wait neither for the fonts nor for the icons of its labels)
pub fn labels_later(words: &mut [u64]) {
    if let Some(flags) = words.first_mut() {
        *flags |= LABELS_LATER;
    }
}

/// The styles alone of a tile's features (`isard_data::style::TileStyles::to_floats`), evaluated again under a style
/// changed since the tile was cut, packed as a tile with them alone
#[must_use]
pub fn pack_styles(styles: &[f32]) -> Vec<u64> {
    Packed {
        restyled: true,
        styles,
        ..Packed::empty()
    }
    .write()
}

impl<'a> Packed<'a> {
    /// A tile with nothing in it
    fn empty() -> Self {
        Self {
            restyled: false,
            labels_later: false,
            styles: &[],
            features: &[],
            sublayer: &[],
            fill_points: &[],
            ring_start: &[],
            polygon_start: &[],
            fill_feature: &[],
            fill_start: &[],
            circle_points: &[],
            circle_feature: &[],
            circle_start: &[],
            vertices: &[],
            indices: &[],
            fill_ranges: &[],
            pieces: &[],
            line_table: &[],
            line_ranges: &[],
            blocks: &[],
            block_indices: &[],
            block_ranges: &[],
            bounds: &[],
            layer_names: &[],
            layer_name_lengths: &[],
            label_layers: &[],
            label_anchors: &[],
            label_boxes: &[],
            label_styles: &[],
            label_quads: &[],
            label_paths: &[],
            label_fonts: &[],
            label_ranks: &[],
            label_glyphs: &[],
            label_bitmaps: &[],
            label_icons: &[],
            label_icon_names: &[],
            source: None,
        }
    }

    /// Its arrays written into one buffer, which `read` reads back
    #[must_use]
    pub fn write(&self) -> Vec<u64> {
        let mut lengths: Vec<u64> = Vec::with_capacity(ARRAYS);
        let mut arrays: Vec<u64> = Vec::new();
        let mut add = |bytes: &[u8]| {
            lengths.push(bytes.len() as u64);
            push(&mut arrays, bytes);
        };

        add(bytemuck::cast_slice(self.styles));
        add(bytemuck::cast_slice(self.features));
        add(bytemuck::cast_slice(self.sublayer));
        add(bytemuck::cast_slice(self.fill_points));
        add(bytemuck::cast_slice(self.ring_start));
        add(bytemuck::cast_slice(self.polygon_start));
        add(bytemuck::cast_slice(self.fill_feature));
        add(bytemuck::cast_slice(self.fill_start));
        add(bytemuck::cast_slice(self.circle_points));
        add(bytemuck::cast_slice(self.circle_feature));
        add(bytemuck::cast_slice(self.circle_start));
        add(self.vertices);
        add(bytemuck::cast_slice(self.indices));
        add(bytemuck::cast_slice(self.fill_ranges));
        add(self.pieces);
        add(bytemuck::cast_slice(self.line_table));
        add(bytemuck::cast_slice(self.line_ranges));
        add(self.blocks);
        add(bytemuck::cast_slice(self.block_indices));
        add(bytemuck::cast_slice(self.block_ranges));
        add(bytemuck::cast_slice(self.bounds));
        add(self.layer_names);
        add(bytemuck::cast_slice(self.layer_name_lengths));
        add(bytemuck::cast_slice(self.label_layers));
        add(bytemuck::cast_slice(self.label_anchors));
        add(bytemuck::cast_slice(self.label_boxes));
        add(bytemuck::cast_slice(self.label_styles));
        add(bytemuck::cast_slice(self.label_quads));
        add(bytemuck::cast_slice(self.label_paths));
        add(self.label_fonts);
        add(bytemuck::cast_slice(self.label_ranks));
        add(bytemuck::cast_slice(self.label_glyphs));
        add(self.label_bitmaps);
        add(bytemuck::cast_slice(self.label_icons));
        add(self.label_icon_names);
        add(self.source.unwrap_or_default());

        let flags = [
            (self.source.is_some(), SOURCE_GIVEN),
            (self.restyled, RESTYLED),
            (self.labels_later, LABELS_LATER),
        ]
        .into_iter()
        .map(|(set, flag)| if set { flag } else { 0 })
        .sum::<u64>();

        [vec![flags], lengths, arrays].concat()
    }

    /// The tile packed in `words` (`pack`)
    ///
    /// # Errors
    ///
    /// The buffer is shorter than its header says, or an array's length is not a whole number of its numbers
    pub fn read(words: &'a [u64]) -> Result<Self, String> {
        let header = words
            .get(..=ARRAYS)
            .ok_or_else(|| format!("a packed vector tile of {} words has no header", words.len()))?;
        let mut at = (ARRAYS + 1) * 8;
        let bytes: &[u8] = bytemuck::cast_slice(words);
        let mut lengths = header[1..].iter();
        let mut next = || -> Result<&'a [u8], String> {
            let length = lengths.next().map_or(0, |&l| l as usize);
            let array = bytes
                .get(at..at.saturating_add(length))
                .ok_or_else(|| format!("a packed vector tile cut short at byte {at}"))?;

            at += length.div_ceil(8) * 8;

            Ok(array)
        };

        Ok(Self {
            restyled: header[0] & RESTYLED != 0,
            labels_later: header[0] & LABELS_LATER != 0,
            styles: numbers(next()?)?,
            features: numbers(next()?)?,
            sublayer: numbers(next()?)?,
            fill_points: numbers(next()?)?,
            ring_start: numbers(next()?)?,
            polygon_start: numbers(next()?)?,
            fill_feature: numbers(next()?)?,
            fill_start: numbers(next()?)?,
            circle_points: numbers(next()?)?,
            circle_feature: numbers(next()?)?,
            circle_start: numbers(next()?)?,
            vertices: next()?,
            indices: numbers(next()?)?,
            fill_ranges: numbers(next()?)?,
            pieces: next()?,
            line_table: numbers(next()?)?,
            line_ranges: numbers(next()?)?,
            blocks: next()?,
            block_indices: numbers(next()?)?,
            block_ranges: numbers(next()?)?,
            bounds: numbers(next()?)?,
            layer_names: next()?,
            layer_name_lengths: numbers(next()?)?,
            label_layers: numbers(next()?)?,
            label_anchors: numbers(next()?)?,
            label_boxes: numbers(next()?)?,
            label_styles: numbers(next()?)?,
            label_quads: numbers(next()?)?,
            label_paths: numbers(next()?)?,
            label_fonts: next()?,
            label_ranks: numbers(next()?)?,
            label_glyphs: numbers(next()?)?,
            label_bitmaps: next()?,
            label_icons: numbers(next()?)?,
            label_icon_names: next()?,
            source: (header[0] & SOURCE_GIVEN != 0).then_some(next()?),
        })
    }

    /// Its labels as the task made them (`labels::tile::TileLabels`), copied out of the buffer: the engine keeps them
    /// once the tile is drawn
    #[must_use]
    pub fn labels(&self) -> TileLabels {
        let lines = |bytes: &[u8]| -> Vec<String> {
            String::from_utf8_lossy(bytes)
                .split_terminator('\n')
                .map(str::to_owned)
                .collect()
        };

        TileLabels {
            layers: self.label_layers.to_vec(),
            ranks: self.label_ranks.to_vec(),
            anchors: self.label_anchors.to_vec(),
            boxes: self.label_boxes.to_vec(),
            styles: self.label_styles.to_vec(),
            quads: self.label_quads.to_vec(),
            paths: self.label_paths.to_vec(),
            fonts: lines(self.label_fonts),
            glyphs: self.label_glyphs.to_vec(),
            bitmaps: self.label_bitmaps.to_vec(),
            label_icons: self.label_icons.to_vec(),
            icons: lines(self.label_icon_names),
        }
    }

    /// Its buffers as the GPU takes them (`isard_graphic_engine::renderer::tiles::ReadyTile`), each sublayer's range of
    /// them clamped to their lengths
    ///
    /// # Errors
    ///
    /// Its vertices, pieces or blocks cut short
    pub fn ready(&self) -> Result<ReadyTile<'a>, String> {
        if !self.vertices.len().is_multiple_of(size_of::<Vertex>())
            || !self.pieces.len().is_multiple_of(size_of::<TilePiece>())
            || !self.blocks.len().is_multiple_of(size_of::<Block>())
        {
            return Err("vector tiles: vertices, pieces or blocks cut short".into());
        }

        let index_count = self.indices.len() as u32;
        let piece_count = (self.pieces.len() / size_of::<TilePiece>()) as u32;
        let block_count = self.block_indices.len() as u32;
        let circle_count = (self.circle_points.len() / 2).min(self.circle_feature.len()) as u32;
        let corner = |k: usize| {
            DVec2::new(
                self.bounds.get(k).copied().unwrap_or(0.0),
                self.bounds.get(k + 1).copied().unwrap_or(0.0),
            )
        };
        // The sublayers' boxes after the extent: their fills' (`set` 0), then their lines' (1); none in a tile packed
        // without them
        let sublayers = self.fill_ranges.len() / 2;
        let boxes = |set: usize| -> Vec<[DVec2; 2]> {
            let first = 4 + 4 * sublayers * set;

            self.bounds
                .get(first..first + 4 * sublayers)
                .unwrap_or_default()
                .as_chunks::<4>()
                .0
                .iter()
                .map(|&[west, north, east, south]| [DVec2::new(west, north), DVec2::new(east, south)])
                .collect()
        };
        let clamped = |numbers: &[u32], count: u32| -> Vec<(u32, u32)> {
            let pairs = numbers.as_chunks::<2>().0.iter();

            pairs.map(|&[first, end]| clamp_range((first, end), count)).collect()
        };

        Ok(ReadyTile {
            vertices: self.vertices,
            indices: self.indices,
            fill_ranges: clamped(self.fill_ranges, index_count),
            pieces: self.pieces,
            line_table: self.line_table,
            line_ranges: clamped(self.line_ranges, piece_count),
            blocks: self.blocks,
            block_indices: self.block_indices,
            block_ranges: clamped(self.block_ranges, block_count),
            circle_points: self.circle_points,
            circle_feature: self.circle_feature,
            circle_ranges: self
                .circle_start
                .windows(2)
                .map(|w| clamp_range((w[0], w[1]), circle_count))
                .collect(),
            min: corner(0),
            max: corner(2),
            fill_boxes: boxes(0),
            line_boxes: boxes(1),
        })
    }

    /// The names of the tile's layers read, which its features' layers number
    ///
    /// # Errors
    ///
    /// The names are cut short, or one is not UTF-8
    pub fn layer_names(&self) -> Result<Vec<String>, String> {
        let mut rest = self.layer_names;

        self.layer_name_lengths
            .iter()
            .map(|&length| {
                let (name, after) = rest
                    .split_at_checked(length as usize)
                    .ok_or("a packed vector tile's layer names cut short")?;

                rest = after;

                String::from_utf8(name.to_vec())
                    .map_err(|_| "a packed vector tile's layer name is not UTF-8".to_owned())
            })
            .collect()
    }
}

/// `bytes` as numbers of type `T` (aligned: an array starts at a whole word of the buffer)
fn numbers<T: Pod>(bytes: &[u8]) -> Result<&[T], String> {
    bytemuck::try_cast_slice(bytes).map_err(|e| format!("a packed vector tile's array: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::city::RoofMode;
    use crate::maplibre_style::Style;
    use crate::vector_tiles::styles::TileAt;
    use crate::vector_tiles::task::prepare;

    /// An empty tile, prepared under a style of a background, a fill and a line
    fn prepared() -> PreparedTile {
        let style = Style::parse(
            r##"[{"id":"bg","type":"background","paint":{"background-color":"#eee"}},
                {"id":"water","type":"fill","source-layer":"water","paint":{"fill-color":"#00f"}},
                {"id":"roads","type":"line","source-layer":"roads","paint":{"line-color":"#000"}}]"##,
        )
        .expect("a style");
        let at = TileAt {
            z: 1,
            x: 0,
            y: 0,
            source_max_zoom: 14,
            deepest: 18,
            covered: &[],
        };

        prepare(&style, &[], at, RoofMode::Flat).expect("prepared")
    }

    #[test]
    fn a_packed_tile_reads_back_as_it_was_prepared() {
        let tile = prepared();
        let words = pack(&tile, &TileLabels::default(), Some(b"mvt"));
        let packed = Packed::read(&words).expect("read");

        assert_eq!(packed.styles, &tile.styled.styles.to_floats()[..]);
        assert_eq!(packed.features, &tile.styled.sources()[..]);
        assert_eq!(packed.sublayer, &tile.cut.sublayer[..]);
        assert_eq!(packed.fill_points, &tile.cut.fills.points[..]);
        assert_eq!(packed.vertices, bytemuck::cast_slice::<_, u8>(&tile.mesh.vertices));
        assert_eq!(packed.indices, &tile.mesh.indices[..]);
        assert_eq!(packed.fill_ranges.len(), 2 * tile.mesh.fill_ranges.len());
        assert_eq!(
            packed.bounds[..4],
            [tile.mesh.min.x, tile.mesh.min.y, tile.mesh.max.x, tile.mesh.max.y]
        );
        // Then each sublayer's box, of its fills and of its lines: the background's fill is the whole tile's
        assert_eq!(packed.bounds.len(), 4 + 8 * tile.mesh.fill_ranges.len());
        assert_eq!(packed.bounds[4..8], tile.mesh.fill_boxes[0]);

        let ready = packed.ready().expect("a tile ready to upload");

        assert_eq!(ready.fill_boxes.len(), tile.mesh.fill_ranges.len());
        assert_eq!(ready.line_boxes.len(), tile.mesh.fill_ranges.len());
        assert_eq!(packed.layer_names(), Ok(tile.layer_names.clone()));
        assert_eq!(packed.source, Some(&b"mvt"[..]));
        assert_eq!(
            Packed::read(&pack(&tile, &TileLabels::default(), None)).map(|p| p.source),
            Ok(None)
        );
    }

    #[test]
    fn a_tile_marked_as_come_without_its_labels_keeps_the_rest() {
        let tile = prepared();
        let mut words = pack(&tile, &TileLabels::default(), Some(b"mvt"));

        assert!(!Packed::read(&words).expect("read").labels_later);
        labels_later(&mut words);

        let packed = Packed::read(&words).expect("read");

        assert!(packed.labels_later);
        assert!(!packed.restyled);
        assert_eq!(packed.source, Some(&b"mvt"[..]));
        assert_eq!(packed.indices, &tile.mesh.indices[..]);
    }

    #[test]
    fn a_buffer_cut_short_is_an_error() {
        let mut words = pack(&prepared(), &TileLabels::default(), None);

        assert!(Packed::read(&words[..ARRAYS]).is_err());
        // Its vertices said longer than the buffer
        words[12] = 1 << 40;
        assert!(Packed::read(&words).is_err());
    }
}
