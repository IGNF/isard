//! The task of a vector tile, as the engine hands it to its `Tasks` (`isard_system::ports::tasks`): the shared state
//! (`TaskStyle`, the layer's style broadcast once to every worker), the input naming the tile and the style's version
//! (`VectorTileTask`), and the one function both the basemap workers and the native threads run (`run`: the tile
//! prepared and packed, or its styles alone when the task restyles it, the style's paint changed). Each host downloads the source tile its own way (the workers through their cache of decoded
//! tiles, the native threads through `download_or_read`).

use super::mvt;
use super::packed::{pack, pack_styles};
use super::prepare::prepare;
use super::source::source_tile;
use super::styles::{self, StyledTile, TileAt};
use crate::city::RoofMode;
use crate::maplibre_style::json::Json;
use crate::maplibre_style::{self, Style};
use crate::xyz::download::download_or_read;
use isard_map::camera::tiles::key_tile;
use isard_system::{Clock, Fetch, IntoBytes, Priority};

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
        let roofs = match field("roofs")?.as_str() {
            Some("generated") => RoofMode::Generated,
            Some("flat") => RoofMode::Flat,
            _ => RoofMode::Data,
        };

        Ok(Self {
            style: Style::from_json(&json).map_err(|e: maplibre_style::Error| e.to_string())?,
            tiles: field("tiles")?.as_str().unwrap_or_default().to_owned(),
            max_zoom: field("maxzoom")?.as_f64().unwrap_or(0.0) as u8,
            roofs,
        })
    }

    /// The URL of `task`'s source tile
    #[must_use]
    pub fn source_url(&self, task: &VectorTileTask) -> String {
        let [z, x, y] = task.source_tile(self.max_zoom);

        self.tiles
            .replace("{z}", &z.to_string())
            .replace("{x}", &x.to_string())
            .replace("{y}", &y.to_string())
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
    /// Its fills with the prisms they need over the relief
    pub prism: bool,
    /// Its source tile's bytes given back with it (the engine keeps none of that tile yet)
    pub with_source: bool,
    /// Its features' styles alone, evaluated again under a style changed since it was cut (its geometry kept)
    pub restyle: bool,
}

/// The bytes of a task's input
const INPUT_BYTES: usize = 14;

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
        let flags = u8::from(self.prism) | (u8::from(self.with_source) << 1) | (u8::from(self.restyle) << 2);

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
            prism: flags & 1 != 0,
            with_source: flags & 2 != 0,
            restyle: flags & 4 != 0,
        })
    }
}

/// The task of a tile (`input`) run where its source tile is downloaded too (the native threads; the page's workers
/// make the same two steps through the vector tiles module): its source tile downloaded through `fetch`, or read from
/// its file (`download::download_or_read`; none there: its backgrounds alone), then prepared and packed (`run`)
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
    let body = download_or_read(fetch, clock, &url, Priority::Auto)
        .await
        .map_err(|e| format!("{url}: {e}"))?;
    let source = body.as_ref().map_or(&[][..], AsRef::as_ref);
    let (packed, _) = run((style, task.version), &task, source, &[])?;

    Ok(packed)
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
    if task.restyle {
        let styled = restyle((style, version), task, source, covered)?;

        return Ok((pack_styles(&styled.styles.to_floats()), styled.styles.patterns));
    }

    let at = tile_at(style, task, version, covered)?;
    let tile = prepare(&style.style, source, at, style.roofs, task.prism).map_err(|e: mvt::Error| e.to_string())?;
    Ok((
        pack(&tile, task.with_source.then_some(source)),
        tile.styled.styles.patterns,
    ))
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
            prism: true,
            with_source: false,
            restyle: true,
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
            prism: false,
            with_source: true,
            restyle: false,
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
            prism: false,
            with_source: true,
            restyle: false,
        };

        let (words, _) = run((&style, 2), &task, &[], &[]).expect("packed");
        assert_eq!(Packed::read(&words).map(|p| p.source), Ok(Some(&[][..])));
        assert!(run((&style, 1), &task, &[], &[]).is_err());

        task.with_source = false;
        let (words, _) = run((&style, 2), &task, &[], &[]).expect("packed");
        assert_eq!(Packed::read(&words).map(|p| p.source), Ok(None));

        task.restyle = true;
        let (words, _) = run((&style, 2), &task, &[], &[]).expect("restyled");
        let packed = Packed::read(&words).expect("a packed tile");
        assert!(packed.restyled && packed.vertices.is_empty());
        assert_ne!(packed.styles, &[] as &[f32]);
        assert!(run((&style, 1), &task, &[], &[]).is_err());
    }
}
