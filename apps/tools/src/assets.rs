//! `isard assets`: the files isard loads from third-party hosts by default gathered into one folder, for a closed
//! network: web-ifc, the labels' fonts, the known vector styles with their sprites and fonts, the styles rewritten to
//! take them from the folder (the Draco and KTX2 decoders are isard's own modules, served with the package). The
//! styles' sources (the vector tiles themselves) are left as they are: a closed network serves its own. Run where the
//! internet is reachable, the folder then copied to the network's server; it prints what to give the map.
//!
//!   isard assets <folder> --base <the URL it is served at> [--only ifc,fonts,styles] [--last-code 0x24f]

use crate::Args;
use isard_layers::vector_tiles::known_styles::style_urls;
use isard_layers::xyz::template::encode_component;
use serde_json::{Map, Value, json};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

/// web-ifc's folder on its CDN, as the SDK's workers load it (TS `WEB_IFC`, `decoding/protocol.ts`)
const WEB_IFC: &str = "https://cdn.jsdelivr.net/npm/web-ifc@0.0.78/";
/// web-ifc's files, as its worker loads them
const IFC_FILES: [&str; 2] = ["web-ifc-api.js", "web-ifc.wasm"];
/// The fonts of the labels by default (TS `GLYPHS_URL`, `cartography/glyphs.ts`)
const GLYPHS_URL: &str = "https://tiles.openfreemap.org/fonts/{fontstack}/{range}.pbf";
/// The fonts of the symbol layers that name none (TS `DEFAULT_FONT` and its bold and italic, `cartography/glyphs.ts`)
const LABEL_FONTS: [&str; 3] = ["Noto Sans Regular", "Noto Sans Bold", "Noto Sans Italic"];
/// The last character of the fonts' ranges fetched by default: every range
const LAST_CODE: u32 = 0xffff;
/// A sprite's files: their extension and pixel ratio, and their suffix in the folder; its index and its image first
const SPRITE_FILES: [(&str, u32, &str); 4] = [
    ("json", 1, ".json"),
    ("png", 1, ".png"),
    ("json", 2, "@2x.json"),
    ("png", 2, "@2x.png"),
];
/// Files fetched at once
const PARALLEL: usize = 8;

/// What can be gathered
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Ifc,
    Fonts,
    Styles,
}

impl Part {
    const ALL: [Self; 3] = [Self::Ifc, Self::Fonts, Self::Styles];

    fn parse(name: &str) -> Option<Self> {
        match name {
            "ifc" => Some(Self::Ifc),
            "fonts" => Some(Self::Fonts),
            "styles" => Some(Self::Styles),
            _ => None,
        }
    }
}

/// What to gather, and where it will be served
#[derive(Debug, PartialEq)]
pub(crate) struct Gather {
    /// The URL the folder will be served at, ending with `/`: written into the styles, given in the options
    pub base: String,
    pub parts: Vec<Part>,
    /// The last character of the fonts' ranges fetched (0x24f: Latin only)
    pub last_code: u32,
}

/// A file's bytes, none where its server has none (404); an error for any other failure
pub(crate) type Get<'a> = &'a (dyn Fn(&str) -> Result<Option<Vec<u8>>, String> + Sync);
/// Writes a file of the folder (a path relative to it)
pub(crate) type Write<'a> = &'a (dyn Fn(&str, &[u8]) -> Result<(), String> + Sync);

/// The glyph ranges up to `last_code`: `0-255`, `256-511`…
fn ranges(last_code: u32) -> Vec<String> {
    (0..=last_code / 256)
        .map(|i| format!("{}-{}", i * 256, i * 256 + 255))
        .collect()
}

/// A font named as MapLibre fetches it: with its weight (`Noto Sans` is `Noto Sans Regular`; TS `labelFont`)
fn label_font(font: &str) -> String {
    let weights = ["Regular", "Bold", "Italic", "Semibold", "Light", "Medium", "Black"];

    if weights.iter().any(|w| font.contains(w)) {
        font.to_owned()
    } else {
        format!("{font} Regular")
    }
}

/// The fonts of a style's labels: the first of each symbol layer's `text-font` (TS `styleFonts`)
fn style_fonts(style: &Value) -> Vec<String> {
    let mut fonts: Vec<String> = Vec::new();
    let layers = style["layers"].as_array().map_or(&[][..], Vec::as_slice);

    for layer in layers.iter().filter(|l| l["type"] == "symbol") {
        if let Some(font) = layer["layout"]["text-font"][0].as_str() {
            let font = label_font(font);

            if !fonts.contains(&font) {
                fonts.push(font);
            }
        }
    }

    fonts
}

/// A sprite's file of `extension` at `ratio` (`…@2x.png`), its query kept after it (TS `spriteFile`)
fn sprite_file(url: &str, extension: &str, ratio: u32) -> String {
    let suffix = format!("{}.{extension}", if ratio > 1 { "@2x" } else { "" });

    match url.find(['?', '#']) {
        Some(query) => format!("{}{suffix}{}", &url[..query], &url[query..]),
        None => format!("{url}{suffix}"),
    }
}

/// `task` done on each of `items`, `PARALLEL` at a time; the first error
fn pooled<T: Sync>(items: &[T], task: impl Fn(&T) -> Result<(), String> + Sync) -> Result<(), String> {
    let next = AtomicUsize::new(0);
    let work = || -> Result<(), String> {
        while let Some(item) = items.get(next.fetch_add(1, Ordering::Relaxed)) {
            task(item)?;
        }

        Ok(())
    };

    std::thread::scope(|scope| {
        let threads: Vec<_> = (0..PARALLEL).map(|_| scope.spawn(work)).collect();

        threads
            .into_iter()
            .try_for_each(|t| t.join().unwrap_or_else(|_| Err("a download thread failed".into())))
    })
}

/// A style taking its fonts (`glyphs`) and sprites from the folder at `base`, its sprites' files written there; a
/// sprite its server does not have kept as it is
fn local_style(
    name: &str,
    mut style: Value,
    (base, glyphs): (&str, &str),
    get: Get,
    write: Write,
) -> Result<Value, String> {
    let sprites: Vec<(String, String)> = match &style["sprite"] {
        Value::String(url) => vec![("default".into(), url.clone())],
        Value::Array(list) => list
            .iter()
            .filter_map(|s| Some((s["id"].as_str()?.to_owned(), s["url"].as_str()?.to_owned())))
            .collect(),
        _ => Vec::new(),
    };
    let mut local = Vec::new();

    for (id, url) in sprites {
        let mut found = Vec::new();

        for (extension, ratio, suffix) in SPRITE_FILES {
            let bytes = get(&sprite_file(&url, extension, ratio))?;

            if let Some(bytes) = &bytes {
                write(&format!("sprites/{name}/{id}{suffix}"), bytes)?;
            }
            found.push(bytes.is_some());
        }
        // Its index and its image at least: else the folder has none, the style keeps the server's
        let url = if found[0] && found[1] {
            format!("{base}sprites/{name}/{id}")
        } else {
            url
        };

        local.push((id, url));
    }

    if style["glyphs"].is_string() {
        style["glyphs"] = json!(glyphs);
    }
    if style["sprite"].is_string() {
        style["sprite"] = json!(local[0].1);
    } else if style["sprite"].is_array() {
        style["sprite"] = local.iter().map(|(id, url)| json!({ "id": id, "url": url })).collect();
    }

    Ok(style)
}

/// Gathers the files into the folder (`write`), each fetched once (`get`); returns what to give the map (`glyphs`,
/// `webIfc`, `styles`). A file its server does not have (a font's empty range, a sprite without `@2x`) is left out;
/// one the folder needs fails
pub(crate) fn gather(what: &Gather, get: Get, write: Write, log: &mut dyn FnMut(&str)) -> Result<Value, String> {
    let base = &what.base;
    let glyphs = format!("{base}fonts/{{fontstack}}/{{range}}.pbf");
    let mut hosted = Map::new();
    let required = |url: &str| get(url)?.ok_or_else(|| format!("{url}: not found"));

    if what.parts.contains(&Part::Ifc) {
        for file in IFC_FILES {
            write(&format!("web-ifc/{file}"), &required(&format!("{WEB_IFC}{file}"))?)?;
        }
        hosted.insert("webIfc".into(), json!(format!("{base}web-ifc/")));
        log("web-ifc");
    }

    let styles: Vec<(String, Value)> = if what.parts.contains(&Part::Styles) {
        style_urls()
            .into_iter()
            .map(|(name, url)| {
                let style: Value =
                    serde_json::from_slice(&required(&url)?).map_err(|e| format!("{url}: not JSON ({e})"))?;

                if style["version"] != 8 || !style["layers"].is_array() {
                    return Err(format!("{url}: not a MapLibre style"));
                }

                Ok((name, style))
            })
            .collect::<Result<_, String>>()?
    } else {
        Vec::new()
    };

    // The fonts to fetch, each from the glyphs of the first style naming it (or the default's)
    let mut fonts: Vec<(String, String)> = Vec::new();

    if what.parts.contains(&Part::Fonts) {
        fonts.extend(LABEL_FONTS.map(|font| (font.to_owned(), GLYPHS_URL.to_owned())));
        hosted.insert("glyphs".into(), json!(glyphs));
    }
    for (_, style) in &styles {
        let Some(from) = style["glyphs"].as_str() else {
            continue;
        };

        for font in style_fonts(style) {
            if !fonts.iter().any(|(f, _)| *f == font) {
                fonts.push((font, from.to_owned()));
            }
        }
    }
    if !fonts.is_empty() {
        let files: Vec<(&str, &str, String)> = fonts
            .iter()
            .flat_map(|(font, url)| {
                ranges(what.last_code)
                    .into_iter()
                    .map(move |r| (font.as_str(), url.as_str(), r))
            })
            .collect();

        pooled(&files, |(font, url, range)| {
            let url = url
                .replace("{fontstack}", &encode_component(font))
                .replace("{range}", range);

            match get(&url)? {
                Some(bytes) => write(&format!("fonts/{font}/{range}.pbf"), &bytes),
                None => Ok(()),
            }
        })?;
        log(&format!(
            "fonts: {}",
            fonts.iter().map(|(f, _)| f.as_str()).collect::<Vec<_>>().join(", ")
        ));
    }

    // Each style taking its fonts and sprites from the folder
    let mut written = Map::new();

    for (name, style) in styles {
        let style = local_style(&name, style, (base, &glyphs), get, write)?;

        write(&format!("styles/{name}.json"), style.to_string().as_bytes())?;
        written.insert(name.clone(), json!(format!("{base}styles/{name}.json")));
    }
    if !written.is_empty() {
        let names: Vec<&str> = written.keys().map(String::as_str).collect();

        log(&format!(
            "styles: {} (their sources left as they are)",
            names.join(", ")
        ));
        hosted.insert("styles".into(), Value::Object(written));
    }

    Ok(Value::Object(hosted))
}

/// What to gather of the options `--base <url>`, `--only <parts>` and `--last-code <n>` (decimal or `0x…`)
fn options(args: &Args) -> Result<Gather, String> {
    let base = args
        .option("--base")
        .ok_or("--base: the URL the folder will be served at")?;
    let parts = match args.option("--only") {
        None => Part::ALL.to_vec(),
        Some(only) => only
            .split(',')
            .map(|p| Part::parse(p).ok_or_else(|| format!("--only {p}: ifc, fonts or styles")))
            .collect::<Result<_, _>>()?,
    };
    let last_code = match args.option("--last-code") {
        None => LAST_CODE,
        Some(n) => match n.strip_prefix("0x") {
            Some(hex) => u32::from_str_radix(hex, 16),
            None => n.parse(),
        }
        .map_err(|_| format!("--last-code {n}: a number"))?,
    };

    Ok(Gather {
        base: if base.ends_with('/') {
            base.to_owned()
        } else {
            format!("{base}/")
        },
        parts,
        last_code,
    })
}

/// The report of `isard assets`: the files fetched from the internet, written into the folder
pub(crate) fn run(args: &Args) -> Result<String, String> {
    let [folder] = args.positional.as_slice() else {
        return Err("a folder to gather the files into".into());
    };
    let what = options(args)?;
    let network = isard_system::native::Network::new("isard-assets", None);
    let get = |url: &str| {
        network
            .get_blocking(&isard_system::Request::new(url))
            .map_err(|e| format!("{url}: {e}"))
    };
    let write = |path: &str, bytes: &[u8]| {
        let file = Path::new(folder).join(path);

        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        std::fs::write(&file, bytes).map_err(|e| format!("{}: {e}", file.display()))
    };
    let hosted = gather(&what, &get, &write, &mut |line| println!("{line}"))?;
    let hosted = serde_json::to_string_pretty(&hosted).map_err(|e| e.to_string())?;

    Ok(format!("\n{folder}, to serve at {}: give the map\n{hosted}", what.base))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    const BASE: &str = "https://maps.example.mil/isard/";
    const OFM: &str = "https://tiles.openfreemap.org/fonts/{fontstack}/{range}.pbf";
    const PLAN: &str = "https://data.geopf.fr/annexes/ressources/vectorTiles/fonts/{fontstack}/{range}.pbf";

    /// A style of `glyphs` and `sprite`, its labels in `font`
    fn style(font: &str, glyphs: &str, sprite: &str) -> String {
        json!({
            "version": 8,
            "sources": { "tiles": { "type": "vector", "tiles": ["https://tiles.example.org/{z}/{x}/{y}.pbf"] } },
            "layers": [{ "id": "names", "type": "symbol", "source": "tiles", "layout": { "text-font": [font] } }],
            "glyphs": glyphs,
            "sprite": sprite,
        })
        .to_string()
    }

    /// The internet as `files` gives it (others 404), and the folder written
    fn run(
        files: &HashMap<String, String>,
        parts: &[Part],
        last_code: u32,
    ) -> Result<(Value, HashMap<String, String>), String> {
        let written = Mutex::new(HashMap::new());
        let get = |url: &str| Ok(files.get(url).map(|f| f.as_bytes().to_vec()));
        let write = |path: &str, bytes: &[u8]| {
            written
                .lock()
                .unwrap()
                .insert(path.to_owned(), String::from_utf8_lossy(bytes).into_owned());

            Ok(())
        };
        let what = Gather {
            base: BASE.into(),
            parts: parts.to_vec(),
            last_code,
        };
        let hosted = gather(&what, &get, &write, &mut |_| ())?;

        Ok((hosted, written.into_inner().unwrap()))
    }

    fn args(words: &[&str]) -> Args {
        Args::parse(words.iter().map(|w| (*w).to_owned())).unwrap()
    }

    #[test]
    fn web_ifc_copied_and_what_to_give_the_map_returned() {
        let files = IFC_FILES
            .iter()
            .map(|f| (format!("{WEB_IFC}{f}"), (*f).to_owned()))
            .collect();
        let (hosted, written) = run(&files, &[Part::Ifc], LAST_CODE).unwrap();
        let mut paths: Vec<_> = written.keys().cloned().collect();

        paths.sort();
        assert_eq!(hosted, json!({ "webIfc": format!("{BASE}web-ifc/") }));
        assert_eq!(paths, ["web-ifc/web-ifc-api.js", "web-ifc/web-ifc.wasm"]);
    }

    #[test]
    fn a_file_the_folder_needs_missing_fails() {
        let error = run(&HashMap::new(), &[Part::Ifc], LAST_CODE).unwrap_err();

        assert!(error.ends_with("web-ifc-api.js: not found"), "{error}");
    }

    #[test]
    fn fonts_by_range_and_styles_rewritten_to_the_folder_their_sources_kept() {
        let font = |url: &str, name: &str, range: &str| {
            url.replace("{fontstack}", &encode_component(name))
                .replace("{range}", range)
        };
        let mut files = HashMap::from([
            (font(OFM, "Noto Sans Regular", "0-255"), "noto 0".to_owned()),
            (font(OFM, "Noto Sans Regular", "256-511"), "noto 256".to_owned()),
            (font(PLAN, "Source Sans Pro Regular", "0-255"), "source 0".to_owned()),
            (
                "https://tiles.openfreemap.org/sprites/ofm.json".to_owned(),
                "{}".to_owned(),
            ),
            (
                "https://tiles.openfreemap.org/sprites/ofm.png".to_owned(),
                "png".to_owned(),
            ),
        ]);

        for (name, url) in style_urls() {
            let file = if url.contains("openfreemap") {
                style(
                    if name == "liberty" {
                        "Noto Sans Regular"
                    } else {
                        "Noto Sans Bold"
                    },
                    OFM,
                    "https://tiles.openfreemap.org/sprites/ofm",
                )
            } else {
                style("Source Sans Pro", PLAN, "https://data.geopf.fr/sprite/PlanIgn")
            };

            files.insert(url, file);
        }

        let (hosted, written) = run(&files, &[Part::Fonts, Part::Styles], 511).unwrap();

        assert_eq!(hosted["glyphs"], format!("{BASE}fonts/{{fontstack}}/{{range}}.pbf"));
        assert_eq!(hosted["styles"]["standard"], format!("{BASE}styles/standard.json"));
        assert_eq!(written["fonts/Noto Sans Regular/256-511.pbf"], "noto 256");
        // `Source Sans Pro` fetched as MapLibre names it, an empty range left out
        assert_eq!(written["fonts/Source Sans Pro Regular/0-255.pbf"], "source 0");
        assert!(!written.contains_key("fonts/Source Sans Pro Regular/256-511.pbf"));
        assert_eq!(written["sprites/liberty/default.png"], "png");
        assert!(!written.contains_key("sprites/liberty/default@2x.png"));

        let standard: Value = serde_json::from_str(&written["styles/standard.json"]).unwrap();
        let liberty: Value = serde_json::from_str(&written["styles/liberty.json"]).unwrap();

        assert_eq!(standard["glyphs"], format!("{BASE}fonts/{{fontstack}}/{{range}}.pbf"));
        // Its sprite not on its server: kept as the style gives it, not pointed at files the folder has not
        assert_eq!(standard["sprite"], "https://data.geopf.fr/sprite/PlanIgn");
        assert_eq!(liberty["sprite"], format!("{BASE}sprites/liberty/default"));
        assert_eq!(
            standard["sources"]["tiles"]["tiles"][0],
            "https://tiles.example.org/{z}/{x}/{y}.pbf"
        );
    }

    #[test]
    fn a_sprite_s_files_keep_its_query() {
        assert_eq!(
            sprite_file("https://s.org/sprite?key=1", "png", 2),
            "https://s.org/sprite@2x.png?key=1"
        );
        assert_eq!(
            sprite_file("https://s.org/sprite", "json", 1),
            "https://s.org/sprite.json"
        );
        assert_eq!(ranges(511), ["0-255", "256-511"]);
    }

    #[test]
    fn the_options() {
        let what = options(&args(&[
            "out",
            "--base",
            "https://maps.example.mil/isard",
            "--only",
            "fonts,styles",
        ]))
        .unwrap();

        assert_eq!(
            what,
            Gather {
                base: "https://maps.example.mil/isard/".into(),
                parts: vec![Part::Fonts, Part::Styles],
                last_code: LAST_CODE,
            }
        );
        assert_eq!(
            options(&args(&["--last-code", "0x24f", "--base", "/isard/", "out"]))
                .unwrap()
                .last_code,
            0x24f
        );
        assert_eq!(
            options(&args(&["out", "--base=https://maps.example.mil/isard/"]))
                .unwrap()
                .base,
            "https://maps.example.mil/isard/"
        );
        assert!(options(&args(&["out"])).is_err());
        assert!(options(&args(&["out", "--base", "/i/", "--last-code", "abc"])).is_err());
        assert!(options(&args(&["out", "--base", "/i/", "--only", "nothing"])).is_err());
    }
}
