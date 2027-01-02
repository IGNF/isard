//! The task of a vector tile, run away from the frame's thread: by the page's workers, by the native application's
//! threads, one function for both. In the order a tile goes through them:
//!
//! 1. what a task takes: `VectorTileTask`, the input the engine hands to its `Tasks` (`isard_system::ports::tasks`),
//!    which tile, cut how, under which version of the style (`super::layer::TaskStyle`, broadcast once to every worker);
//! 2. its run: the source tile downloaded (natively `download_and_run`; the workers through their cache of decoded
//!    tiles), decoded, styled, cut and made ready for the GPU (`run_labelled`, `prepare_decoded`), or its styles alone
//!    when the task restyles it, the style's paint changed;
//! 3. what a task gives: the tile in one buffer (`pack`), as a worker hands it to the page and the page to the engine
//!    in one call, read back where it lies (`Packed::read`), without a copy.
//!
//! The buffer is of 8-byte words, so that every array in it starts aligned for its numbers: first a word of flags
//! (`SOURCE_GIVEN`, `RESTYLED`, `LABELS_LATER`), then the byte length of each array in `Packed`'s order, then the
//! arrays, each taking a whole number of words.

use super::geometry::{CutTile, TileMesh, TilePiece, cut_tile, mesh_of};
use super::layer::TaskStyle;
use super::regrid::Regrid;
use super::source::source_tile;
use super::style_layers::clamp_range;
use super::styles::{self, StyledTile, TileAt};
use crate::city::RoofMode;
use crate::city::extrusion::Block;
use crate::labels::candidates::LabelTile;
use crate::labels::tile::{GlyphRange, TileLabels};
use crate::maplibre_style::{Drawn, Style};
use crate::mvt::{self, TileLayer};
use crate::task_words::push_bytes;
use crate::tile_template::tile_url;
use crate::xyz::download::download_or_read;
use bytemuck::Pod;
use futures_util::future::try_join_all;
use glam::DVec2;
use isard_geodesy::body::Body;
use isard_graphic_engine::renderer::tiles::ReadyTile;
use isard_graphic_engine::scene::shapes::Vertex;
use isard_map::camera::tiles::key_tile;
use isard_system::{Clock, Fetch, IntoBytes, Priority};
use std::sync::atomic::Ordering;

/// A vector tile asked of a task: which tile, cut how, under which version of the shared style
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VectorTileTask {
    /// The version of the style it is cut under (`isard_system::Tasks::broadcast`)
    pub version: u32,
    /// Its key in the source's tree (`camera::tiles::tile_key`)
    pub key: u64,
    /// The deepest level tiles are cut at (past the source's, cut again from its tiles)
    pub deepest: u8,
    /// Its source tile's bytes given back with it (the engine keeps none of that tile yet)
    pub with_source: bool,
    /// Its features' styles alone, evaluated again under a style changed since it was cut (its geometry kept)
    pub restyle: bool,
    /// Its labels alone, for a tile not drawn whose labels show (`TiledLabels::label_tiles`): nothing cut for the GPU
    pub labels_alone: bool,
}

/// The bytes of a task's input
const INPUT_BYTES: usize = 14;

// The bits of its flags, the last of these bytes
const WITH_SOURCE: u8 = 1;
const RESTYLE: u8 = 2;
const LABELS_ALONE: u8 = 4;

impl VectorTileTask {
    /// Its level, column and row
    #[must_use]
    pub fn tile(&self) -> (u8, u32, u32) {
        key_tile(self.key)
    }

    /// The tile it is cut from (level, column, row): its own, or that of the source's deepest level `max_zoom` past it
    #[must_use]
    pub fn source_tile(&self, max_zoom: u8) -> [u32; 3] {
        source_tile(self.key, max_zoom)
    }

    /// The URL of its source tile in the source of `style`
    #[must_use]
    pub fn source_url(&self, style: &TaskStyle) -> String {
        let [z, x, y] = self.source_tile(style.max_zoom);

        // A level is under 256 (`tile_key`)
        tile_url(&style.tiles, (z as u8, x, y), &Body::EARTH)
    }

    /// As a task's input: the version and key (little-endian), the deepest level, the flags
    #[must_use]
    pub fn to_bytes(&self) -> Box<[u8]> {
        let flags = [
            (self.with_source, WITH_SOURCE),
            (self.restyle, RESTYLE),
            (self.labels_alone, LABELS_ALONE),
        ]
        .into_iter()
        .map(|(set, flag)| if set { flag } else { 0 })
        .sum::<u8>();

        [
            &self.version.to_le_bytes()[..],
            &self.key.to_le_bytes(),
            &[self.deepest, flags],
        ]
        .concat()
        .into()
    }

    /// Read from a task's input (`to_bytes`)
    ///
    /// # Errors
    ///
    /// Not the length of a vector tile task's input
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let bytes: &[u8; INPUT_BYTES] = bytes
            .try_into()
            .map_err(|_| format!("a vector tile task of {} bytes, not {INPUT_BYTES}", bytes.len()))?;
        let (version, rest) = bytes.split_first_chunk::<4>().unwrap_or((&[0; 4], &[]));
        let (key, rest) = rest.split_first_chunk::<8>().unwrap_or((&[0; 8], &[]));
        let &[deepest, flags] = rest else {
            return Err("a vector tile task cut short".to_owned());
        };

        Ok(Self {
            version: u32::from_le_bytes(*version),
            key: u64::from_le_bytes(*key),
            deepest,
            with_source: flags & WITH_SOURCE != 0,
            restyle: flags & RESTYLE != 0,
            labels_alone: flags & LABELS_ALONE != 0,
        })
    }
}

/// The task of a tile (`input`) run where its source tile is downloaded too (the native threads; the page's workers
/// make the same two steps through the vector tiles module): its source tile downloaded through `fetch`, or read from
/// its file, or made of the tiles of a source in another grid (`source_bytes`; none there: its backgrounds alone), then
/// prepared and packed (`run`)
///
/// # Errors
///
/// `input` is not a task's, the source tile could not be downloaded or read: the engine asks for it again later
pub async fn download_and_run<F: Fetch<Body: AsRef<[u8]> + IntoBytes + for<'a> From<&'a [u8]>>>(
    fetch: &F,
    clock: &impl Clock,
    style: &TaskStyle,
    input: &[u8],
) -> Result<Vec<u64>, String> {
    let task = VectorTileTask::from_bytes(input)?;
    let url = task.source_url(style);
    let body = source_bytes(fetch, clock, style, &url).await?;
    let source = body.as_ref().map_or(&[][..], AsRef::as_ref);
    let (packed, _, _, missing) = run_labelled((style, task.version), &task, source, &[], clock.now())?;

    // Glyph ranges its labels lacked: read, then the tile labelled again (a thread's first tiles of a font)
    if let Some(labels) = &style.labels
        && !missing.is_empty()
    {
        for warning in labels.glyphs.load(fetch, clock, &missing).await {
            // Run by the native threads; the page's workers say it themselves
            #[cfg(all(feature = "native", not(target_arch = "wasm32")))]
            isard_system::platform::warn(&warning);
            #[cfg(not(all(feature = "native", not(target_arch = "wasm32"))))]
            drop(warning);
        }

        return Ok(run((style, task.version), &task, source, &[])?.0);
    }

    Ok(packed)
}

/// The bytes of the source tile at `url`, downloaded or read from its file (`download::download_or_read`); a tile of a
/// source in another grid (`regrid`, the source read once for the style) made from that source's tiles, downloaded or
/// read the same way, all together. None where the source has nothing
async fn source_bytes<F: Fetch<Body: AsRef<[u8]> + IntoBytes + for<'a> From<&'a [u8]>>>(
    fetch: &F,
    clock: &impl Clock,
    style: &TaskStyle,
    url: &str,
) -> Result<Option<F::Body>, String> {
    let read = async |url: &str| {
        download_or_read(fetch, clock, url, Priority::Auto)
            .await
            .map_err(|e| format!("{url}: {e}"))
    };
    let Some((_, tile)) = Regrid::asked(url)? else {
        return read(url).await;
    };
    let regrid = style.regrid.get_or_init(|| Regrid::of_template(&style.tiles));
    let Some(regrid) = regrid.as_ref().map_err(Clone::clone)? else {
        return read(url).await;
    };
    let sources = regrid.sources(tile);
    let bodies = try_join_all(sources.iter().map(|source| read(&source.url))).await?;
    let bodies: Vec<&[u8]> = bodies
        .iter()
        .map(|body| body.as_ref().map_or(&[][..], AsRef::as_ref))
        .collect();
    let made = regrid
        .tile(tile, &sources, &bodies)
        .map_err(|e| format!("{url}: {e}"))?;

    Ok((!made.is_empty()).then(|| F::Body::from(&made)))
}

/// The task of a vector tile: `task`'s tile read from `source` (the MVT bytes of its source tile; empty: its
/// backgrounds alone) under `style`, cut, made ready for the GPU and packed (`pack`), its source bytes in the
/// buffer if it asks for them; or, the task restyling it, its features' styles alone (`pack_styles`, the same
/// features as when it was cut). `covered`: where 3D buildings stand in place of the style's raised ones (west, south,
/// east, north each, degrees). Its patterns' names with it, which the page places in its icon atlas
///
/// # Errors
///
/// The tile is malformed, or cut under a version of the style newer than `version`, the one the worker has
pub fn run(
    (style, version): (&TaskStyle, u32),
    task: &VectorTileTask,
    source: &[u8],
    covered: &[[f64; 4]],
) -> Result<(Vec<u64>, Vec<String>), String> {
    // The glyph ranges that failed stay blank: nothing here asks for them
    run_labelled((style, version), task, source, covered, f64::NEG_INFINITY)
        .map(|(packed, patterns, _, _)| (packed, patterns))
}

/// A tile packed, its patterns' names, its labels and the glyph ranges they lacked (`run_labelled`)
pub type Labelled = (Vec<u64>, Vec<String>, TileLabels, Vec<GlyphRange>);

/// `run`, with the tile's labels (also in the buffer, for the native engine) and the glyph ranges they lacked at
/// `now` (ms), to be read by this worker (`GlyphRanges::load`; then run again): the tile decoded once for its drawing
/// and its labels, as `MapLibre` builds all the style layers of a source's tile in one pass. A style without drawn
/// layers (`layers: []`, labels over a ground the source does not draw) gives its labels alone
///
/// # Errors
///
/// As `run`'s
pub fn run_labelled(
    (style, version): (&TaskStyle, u32),
    task: &VectorTileTask,
    source: &[u8],
    covered: &[[f64; 4]],
    now: f64,
) -> Result<Labelled, String> {
    if task.restyle {
        let styled = restyle((style, version), task, source, covered)?;

        return Ok((
            pack_styles(&styled.styles.to_floats()),
            styled.styles.patterns,
            TileLabels::default(),
            Vec::new(),
        ));
    }

    let at = tile_at(style, task, version, covered)?;
    let drawn = styles::source_layers(&style.style);
    let labels = style
        .labels
        .as_ref()
        .filter(|l| task.labels_alone || l.labelled.load(Ordering::Relaxed));
    let layers = mvt::decode(source, |name| {
        (drawn(name) && !task.labels_alone) || labels.is_some_and(|l| l.style.reads(name))
    })
    .map_err(|e| e.to_string())?;
    let (tile_labels, missing) = labels.map_or_else(Default::default, |l| {
        let (tile, within) = label_tile(task, style.max_zoom, l.roofs);

        l.glyphs.label(&l.style, &layers, &tile, within, now)
    });
    let tile = if task.labels_alone {
        PreparedTile::default()
    } else {
        prepare_decoded(&style.style, layers, at, style.roofs)
    };

    let mut packed = pack(&tile, &tile_labels, task.with_source.then_some(source));

    // Cut before its layer's labels were known (their style came after the first tiles were asked) or their glyphs
    // read: if the layer has some by the time it is there, a labels task of its tile brings them
    if labels.is_none() && !task.labels_alone {
        labels_later(&mut packed);
    }
    if let Some(l) = labels.filter(|_| missing.is_empty()) {
        l.labelled.store(true, Ordering::Relaxed);
    }

    Ok((packed, tile.styled.styles.patterns, tile_labels, missing))
}

/// Per layer of `style`, whether its polygons are raised into buildings (`fill-extrusion`)
fn raised(style: &Style) -> Vec<bool> {
    style.layers.iter().map(|l| l.drawn == Some(Drawn::Extrusion)).collect()
}

/// The tile `at` prepared from `bytes` (its tile of the source's deepest level past it; none: its backgrounds alone)
/// under `style`, its buildings' roofs made by `roofs`
///
/// # Errors
///
/// The tile is malformed (`mvt::Error`)
pub fn prepare(style: &Style, bytes: &[u8], at: TileAt, roofs: RoofMode) -> Result<PreparedTile, mvt::Error> {
    let layers = mvt::decode(bytes, styles::source_layers(style))?;

    Ok(prepare_decoded(style, layers, at, roofs))
}

/// The tile `at` prepared from its decoded `layers` (`prepare`), which may hold more layers than `style` reads (those
/// its labels read)
#[must_use]
pub fn prepare_decoded(style: &Style, layers: Vec<TileLayer>, at: TileAt, roofs: RoofMode) -> PreparedTile {
    let styled = styles::style_tile(style, &layers, at);
    let cut = cut_tile(&styled.features, &layers, &at, roofs, style.layers.len());
    let mesh = mesh_of(&cut, &raised(style));

    PreparedTile {
        styled,
        layer_names: layers.into_iter().map(|l| l.name).collect(),
        cut,
        mesh,
    }
}

/// The tile `task`'s labels are listed on, its source tile evaluated at the task's level, and past the source's
/// deepest level the task's own tile (its Mercator box), which keeps the labels placed in it
fn label_tile(task: &VectorTileTask, max_zoom: u8, roofs: bool) -> (LabelTile, Option<[DVec2; 2]>) {
    let (z, x, y) = task.tile();
    let [source_z, source_x, source_y] = task.source_tile(max_zoom);
    let tile = LabelTile {
        z: source_z,
        x: source_x,
        y: source_y,
        zoom: f64::from(z),
        roofs,
    };
    let tiles_across = f64::from(1_u32 << z);
    let within = (u32::from(z) > source_z).then(|| {
        [
            DVec2::new(f64::from(x), f64::from(y)) / tiles_across,
            DVec2::new(f64::from(x + 1), f64::from(y + 1)) / tiles_across,
        ]
    });

    (tile, within)
}

/// The styles alone of `task`'s features (`styles::style_tile`), the same features as when it was cut, its style's
/// paint changed since: the tile read without its geometry when no style layer needs it
fn restyle(
    (style, version): (&TaskStyle, u32),
    task: &VectorTileTask,
    source: &[u8],
    covered: &[[f64; 4]],
) -> Result<StyledTile, String> {
    let at = tile_at(style, task, version, covered)?;
    let wanted = styles::source_layers(&style.style);
    let layers = if styles::reads_geometry(&style.style, &at) {
        mvt::decode(source, wanted)
    } else {
        mvt::decode_without_geometry(source, wanted)
    }
    .map_err(|e| e.to_string())?;

    Ok(styles::style_tile(&style.style, &layers, at))
}

/// Where `task`'s tile is, as the styles take it; an error if it names a newer style than `version`, the worker's
fn tile_at<'a>(
    style: &TaskStyle,
    task: &VectorTileTask,
    version: u32,
    covered: &'a [[f64; 4]],
) -> Result<TileAt<'a>, String> {
    if task.version > version {
        return Err(format!(
            "a vector tile asked under the style's version {}, the worker's is {version}",
            task.version
        ));
    }

    let (z, x, y) = task.tile();

    Ok(TileAt {
        z,
        x,
        y,
        source_max_zoom: style.max_zoom,
        deepest: task.deepest,
        covered,
    })
}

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
    /// Its fills' vertices (`geometry::Vertex`, as bytes)
    pub vertices: &'a [u8],
    /// Its fills' triangles
    pub indices: &'a [u32],
    /// Per sublayer, the first and end of its fills' triangles
    pub fill_ranges: &'a [u32],
    /// Its lines' pieces (`geometry::TilePiece`, as bytes)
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
            push_bytes(&mut arrays, bytes);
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
    use isard_map::camera::tiles::tile_key;

    #[test]
    fn a_task_reads_back_from_its_bytes() {
        let task = VectorTileTask {
            version: 7,
            key: tile_key(16, 33_200, 22_550),
            deepest: 18,
            with_source: false,
            restyle: true,
            labels_alone: true,
        };

        assert_eq!(VectorTileTask::from_bytes(&task.to_bytes()), Ok(task));
        assert!(VectorTileTask::from_bytes(&[0; 3]).is_err());
        assert_eq!(task.source_tile(14), [14, 33_200 >> 2, 22_550 >> 2]);
    }

    #[test]
    fn a_task_s_source_tile_past_the_source_s_deepest_level_is_its_tile_there() {
        let json = TaskStyle::to_json("[]", "https://tiles/{z}/{x}/{y}.pbf", 14, RoofMode::Flat);
        let style = TaskStyle::read(json.as_bytes()).expect("a style");
        let task = VectorTileTask {
            version: 1,
            key: tile_key(15, 3, 5),
            deepest: 18,
            with_source: true,
            restyle: false,
            labels_alone: false,
        };

        assert_eq!(task.source_url(&style), "https://tiles/14/1/2.pbf");
    }

    #[test]
    fn a_task_packs_its_source_bytes_if_asked_and_refuses_a_newer_style() {
        let json = TaskStyle::to_json(
            r#"[{"id":"bg","type":"background"}]"#,
            "t/{z}/{x}/{y}",
            14,
            RoofMode::Data,
        );
        let style = TaskStyle::read(json.as_bytes()).expect("a style");
        let mut task = VectorTileTask {
            version: 2,
            key: tile_key(3, 1, 1),
            deepest: 18,
            with_source: true,
            restyle: false,
            labels_alone: false,
        };

        let (words, _) = run((&style, 2), &task, &[], &[]).expect("packed");
        assert_eq!(Packed::read(&words).map(|p| p.source), Ok(Some(&[][..])));
        assert!(run((&style, 1), &task, &[], &[]).is_err());

        task.with_source = false;
        let (words, _) = run((&style, 2), &task, &[], &[]).expect("packed");
        assert_eq!(Packed::read(&words).map(|p| p.source), Ok(None));
        // Cut under a style without labels: marked so, for a layer given labels before it is there
        assert_eq!(Packed::read(&words).map(|p| p.labels_later), Ok(true));

        let labelled = TaskStyle::with_labels(&json, r#"{"glyphs":"","roofs":false,"layers":[]}"#);
        let labelled = TaskStyle::read(labelled.as_bytes()).expect("a style with labels");
        let later = |task: &VectorTileTask| {
            let (words, _) = run((&labelled, 2), task, &[], &[]).expect("packed");

            Packed::read(&words).map(|p| p.labels_later)
        };
        let alone = VectorTileTask {
            labels_alone: true,
            ..task
        };

        // Under a style with labels: without them too, until a labels task has read their glyphs
        assert_eq!(later(&task), Ok(true));
        assert_eq!(later(&alone), Ok(false));
        assert_eq!(later(&task), Ok(false));

        task.restyle = true;
        let (words, _) = run((&style, 2), &task, &[], &[]).expect("restyled");
        let packed = Packed::read(&words).expect("a packed tile");
        assert!(packed.restyled && packed.vertices.is_empty());
        assert_ne!(packed.styles, &[] as &[f32]);
        assert!(run((&style, 1), &task, &[], &[]).is_err());
    }

    #[test]
    fn a_task_of_labels_alone_cuts_nothing_for_the_gpu() {
        let json = TaskStyle::to_json(
            r#"[{"id":"bg","type":"background"}]"#,
            "t/{z}/{x}/{y}",
            14,
            RoofMode::Data,
        );
        let style = TaskStyle::read(json.as_bytes()).expect("a style");
        let task = VectorTileTask {
            version: 1,
            key: tile_key(3, 1, 1),
            deepest: 18,
            with_source: false,
            restyle: false,
            labels_alone: true,
        };
        let (words, _) = run((&style, 1), &task, &[], &[]).expect("packed");

        // No labels in this style: an empty tile
        assert_eq!(words, pack(&PreparedTile::default(), &TileLabels::default(), None));
    }

    /// A source in longitudes and latitudes whose every tile is one square of land, and the URLs asked of it
    #[derive(Default)]
    struct LandTiles(std::cell::RefCell<Vec<String>>);

    impl Fetch for LandTiles {
        type Body = Vec<u8>;

        #[expect(clippy::unused_async_trait_impl, reason = "answered at once")]
        async fn fetch(&self, request: &isard_system::Request) -> Result<Option<Vec<u8>>, isard_system::FetchError> {
            let mut layer = crate::mvt::writer::LayerWriter::default();
            let mut tile = Vec::new();
            let square = vec![[0, 0], [4096, 0], [4096, 4096], [0, 4096]];

            self.0.borrow_mut().push(request.url.clone());
            layer.feature(None, mvt::GeometryType::Polygon, std::iter::empty(), &[square]);
            layer.finish("land", 4096, &mut tile);

            Ok(Some(tile))
        }
    }

    /// Never waited on
    struct NoPause;

    impl Clock for NoPause {
        fn now(&self) -> f64 {
            0.0
        }

        async fn sleep(&self, _: std::time::Duration) {}
    }

    #[test]
    fn a_tile_of_a_source_in_another_grid_is_made_of_that_source_s_tiles() {
        use crate::xyz::tile_matrix_set::{TileMatrix, TileMatrixSet};
        use std::task::{Context, Poll, Waker};

        // One level of tiles in longitudes and latitudes, 22.5° a side
        let grid = TileMatrixSet {
            crs: "EPSG:4326".to_owned(),
            matrices: vec![TileMatrix {
                id: "3".to_owned(),
                resolution: 22.5 / 256.0,
                resolution_y: None,
                origin: [-180.0, 90.0],
                tile_width: 256.0,
                tile_height: 256.0,
                matrix_width: Some(16.0),
                matrix_height: Some(8.0),
                limits: None,
            }],
            bounds: None,
            name: None,
        };
        let json = TaskStyle::to_json(
            r##"[{"id":"land","type":"fill","source-layer":"land","paint":{"fill-color":"#080"}}]"##,
            &Regrid::template("https://s/{z}/{y}/{x}.pbf", &grid).expect("a template"),
            14,
            RoofMode::Data,
        );
        let style = TaskStyle::read(json.as_bytes()).expect("a style");
        let task = VectorTileTask {
            version: 0,
            key: tile_key(4, 12, 6),
            deepest: 18,
            with_source: true,
            restyle: false,
            labels_alone: false,
        };
        let fetch = LandTiles::default();
        // Nothing waits: done at the first poll
        let Poll::Ready(words) = std::pin::pin!(download_and_run(&fetch, &NoPause, &style, &task.to_bytes()))
            .poll(&mut Context::from_waker(Waker::noop()))
        else {
            panic!("a task that waits on nothing is done at once");
        };
        let words = words.expect("packed");
        let packed = Packed::read(&words).expect("a packed tile");
        let asked = fetch.0.take();

        // The Mercator tile spans 90° to 112.5° east and 21.9° to 41° north, a little more with its buffer
        assert!(asked.contains(&"https://s/3/2/12.pbf".to_owned()), "{asked:?}");
        assert!(asked.iter().all(|url| url.starts_with("https://s/3/")), "{asked:?}");
        assert_ne!(packed.fill_points.len(), 0);
        // Its source bytes are those of the tile made: a pick reads its features from them
        let kept = mvt::decode(packed.source.expect("its source"), |_| true).expect("a tile");
        assert_eq!((kept.len(), kept[0].name.as_str()), (1, "land"));
    }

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
