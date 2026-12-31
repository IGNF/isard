//! The task of a vector tile, as the engine hands it to its `Tasks` (`isard_system::ports::tasks`): the shared state
//! (`TaskStyle`, the layer's style broadcast once to every worker), the input naming the tile and the style's version
//! (`VectorTileTask`), and the one function both the workers and the native threads run (`run`: the tile
//! prepared and packed, or its styles alone when the task restyles it, the style's paint changed). Each host downloads
//! the source tile its own way (the workers through their cache of decoded tiles, the native threads through
//! `download_or_read`).

use super::cut::cut_tile;
use super::mesh::mesh_of;
use super::packed::{self, PreparedTile, pack, pack_styles};
use super::regrid::Regrid;
use super::source::source_tile;
use super::styles::{self, StyledTile, TileAt};
use crate::city::RoofMode;
use crate::labels::candidates::{LabelStyle, LabelTile};
use crate::labels::tile::{GlyphRange, GlyphRanges, TileLabels};
use crate::maplibre_style::json::Json;
use crate::maplibre_style::{self, Drawn, Style};
use crate::mvt::{self, TileLayer};
use crate::tile_template::tile_url;
use crate::xyz::download::download_or_read;
use futures_util::future::try_join_all;
use glam::DVec2;
use isard_geodesy::body::Body;
use isard_map::camera::tiles::key_tile;
use isard_system::{Clock, Fetch, IntoBytes, Priority};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// What every task of a vector tile layer reads: its style's layers drawn (compiled), its source's tile URL and deepest
/// level, how its buildings' roofs are made
#[derive(Debug)]
pub struct TaskStyle {
    /// The layers drawn, numbered as the tiles' sublayers
    pub style: Style,
    /// The source's tile URL (`{z}`, `{x}`, `{y}`)
    pub tiles: String,
    /// The source's deepest level: a tile past it is cut from its tile there
    pub max_zoom: u8,
    /// How the buildings' roofs are made
    pub roofs: RoofMode,
    /// Its labels, when the layer shows them: each task labels its tile
    pub labels: Option<TaskLabels>,
    /// Its source where its tiles are in another grid (`regrid`), read from `tiles` by the first task that downloads
    /// its source tile itself (`download_and_run`: the native threads) and kept for the next ones; the page's workers
    /// keep theirs in the regrid module
    regrid: OnceLock<Result<Option<Regrid>, String>>,
}

/// What the tasks of a layer showing labels read: its labels' style layers, the glyph ranges of their fonts (read as
/// the tiles need them, kept for every tile of the worker), whether a label in a building stands on its roof
#[derive(Debug)]
pub struct TaskLabels {
    /// Its `symbol` and `fill-extrusion` layers, compiled
    pub style: LabelStyle,
    /// Its fonts' glyph ranges
    pub glyphs: GlyphRanges,
    /// Points in a building labelled on its roof (the labels hidden behind the buildings)
    pub roofs: bool,
    /// Whether a labels task has labelled its tile, its fonts' glyphs read: the tiles drawn come with their labels from
    /// then on. Before, they go without: labelling them would hold them for labels thrown away, their glyphs missing
    labelled: AtomicBool,
}

impl TaskStyle {
    /// The JSON the layer broadcasts: `{"tiles", "maxzoom", "roofs": "data" | "generated" | "flat", "layers"}`
    #[must_use]
    pub fn to_json(layers: &str, tiles: &str, max_zoom: u8, roofs: RoofMode) -> String {
        let roofs = match roofs {
            RoofMode::Data => "data",
            RoofMode::Generated => "generated",
            RoofMode::Flat => "flat",
        };
        let tiles = Json::String(tiles.to_owned());

        format!(r#"{{"tiles":{tiles},"maxzoom":{max_zoom},"roofs":"{roofs}","layers":{layers}}}"#)
    }

    /// The JSON `to_json` made, with `labels`: a JSON object of the style's `symbol` and `fill-extrusion` layers
    /// (`layers`, numbered as in the style), its `glyphs` URL, whether a label in a building stands on its roof
    /// (`roofs`) and its `sprites` (`VectorTileLayer::labels_of_style` writes it)
    #[must_use]
    pub fn with_labels(json: &str, labels: &str) -> String {
        let style = json.strip_suffix('}').unwrap_or(json);

        format!(r#"{style},"labels":{labels}}}"#)
    }

    /// Read from the bytes broadcast (`to_json`)
    ///
    /// # Errors
    ///
    /// Not JSON, its layers not a style's, or a field missing
    pub fn read(bytes: &[u8]) -> Result<Self, String> {
        let text = std::str::from_utf8(bytes).map_err(|_| "a vector tile style is not UTF-8".to_owned())?;
        let json = Json::parse(text).map_err(|e| format!("a vector tile style: {e:?}"))?;
        let field = |key: &str| {
            json.get(key)
                .ok_or_else(|| format!("a vector tile style without \"{key}\""))
        };
        let wrong = |key: &str| format!("a vector tile style whose \"{key}\" is not one");
        let roofs = match field("roofs")?.as_str() {
            Some("data") => RoofMode::Data,
            Some("generated") => RoofMode::Generated,
            Some("flat") => RoofMode::Flat,
            _ => return Err(wrong("roofs")),
        };

        Ok(Self {
            style: Style::from_json(&json).map_err(|e: maplibre_style::Error| e.to_string())?,
            tiles: field("tiles")?.as_str().ok_or_else(|| wrong("tiles"))?.to_owned(),
            max_zoom: field("maxzoom")?.as_f64().ok_or_else(|| wrong("maxzoom"))? as u8,
            roofs,
            labels: json.get("labels").map(|labels| TaskLabels {
                style: LabelStyle::from_json(labels).with_sprites(labels.get("sprites").unwrap_or(&Json::Null)),
                glyphs: GlyphRanges::new(labels.get("glyphs").and_then(Json::as_str).unwrap_or_default()),
                roofs: matches!(labels.get("roofs"), Some(Json::Bool(true))),
                labelled: AtomicBool::new(false),
            }),
            regrid: OnceLock::new(),
        })
    }

    /// The URL of `task`'s source tile
    #[must_use]
    pub fn source_url(&self, task: &VectorTileTask) -> String {
        let [z, x, y] = task.source_tile(self.max_zoom);

        // A level is under 256 (`tile_key`)
        tile_url(&self.tiles, (z as u8, x, y), &Body::EARTH)
    }
}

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
    let url = style.source_url(&task);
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
/// backgrounds alone) under `style`, cut, made ready for the GPU and packed (`packed::pack`), its source bytes in the
/// buffer if it asks for them; or, the task restyling it, its features' styles alone (`packed::pack_styles`, the same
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
        packed::labels_later(&mut packed);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vector_tiles::packed::Packed;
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
    fn a_style_reads_back_from_its_json() {
        let json = TaskStyle::to_json(
            r#"[{"id":"bg","type":"background"}]"#,
            "https://tiles/{z}/{x}/{y}.pbf",
            14,
            RoofMode::Flat,
        );
        let style = TaskStyle::read(json.as_bytes()).expect("a style");
        let task = VectorTileTask {
            version: 1,
            key: tile_key(15, 3, 5),
            deepest: 18,
            with_source: true,
            restyle: false,
            labels_alone: false,
        };

        assert_eq!(
            (style.max_zoom, style.roofs, style.style.layers.len()),
            (14, RoofMode::Flat, 1)
        );
        assert_eq!(style.source_url(&task), "https://tiles/14/1/2.pbf");
        assert!(TaskStyle::read(b"{}").is_err());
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
}
