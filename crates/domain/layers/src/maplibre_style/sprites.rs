//! A style's sprites (`MapLibre`'s sprite format: a JSON index and a PNG sheet, `@2x` on high-density screens, one
//! sprite or several with their ids): where their files are, and their images cut from their sheets into the map's
//! icon atlas the first time a label or a pattern shows one. The host fetches the files and decodes each sheet to RGBA
//! pixels; the index is read and the sheet cut here, the same on every host.

use super::json::Json;
use crate::xyz::download::download;
use isard_graphic_engine::renderer::glyph_atlas::IconAtlas;
use isard_graphic_engine::scene::text::IconImage;
use isard_system::{Clock, Fetch, IntoBytes, Priority};
use std::collections::HashMap;
use std::sync::Arc;

/// A sprite of a style: its id (`default`: its images keep their names, else `id:name`) and its URL without extension
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpriteSource {
    /// Its id in the style
    pub id: String,
    /// Its files' URL, without density or extension
    pub url: String,
}

/// The sprites of a style's `sprite`: one URL, or several with their ids (`MapLibre`'s style specification)
#[must_use]
pub fn sprite_sources(sprite: &Json) -> Vec<SpriteSource> {
    let source = |id: &str, url: &str| SpriteSource {
        id: id.to_owned(),
        url: url.to_owned(),
    };

    match sprite {
        Json::String(url) if !url.is_empty() => vec![source("default", url)],
        Json::Array(list) => list
            .iter()
            .filter_map(|entry| {
                let id = entry.get("id").and_then(Json::as_str)?;
                let url = entry.get("url").and_then(Json::as_str)?;

                Some(source(id, url))
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The URL of a sprite's index or sheet: `.json` or `.png` after `url`, `@2x` before it for a high-density screen,
/// before the query of the URL if it has one
#[must_use]
pub fn sprite_file(url: &str, extension: &str, high_density: bool) -> String {
    let density = if high_density { "@2x" } else { "" };
    let (path, query) = url
        .find(['?', '#'])
        .and_then(|at| url.split_at_checked(at))
        .unwrap_or((url, ""));

    format!("{path}{density}.{extension}{query}")
}

/// The name of an image of a sprite in the style: its own in the `default` sprite, `id:name` in another
#[must_use]
pub fn sprite_name(id: &str, name: &str) -> String {
    if id == "default" {
        name.to_owned()
    } else {
        format!("{id}:{name}")
    }
}

/// A sprite's sheet decoded by the host: RGBA pixels (not premultiplied), row after row
#[derive(Clone, Debug)]
pub struct Sheet {
    /// Pixels in a row
    pub width: u32,
    /// Rows
    pub height: u32,
    /// Four bytes a pixel
    pub rgba: Vec<u8>,
}

/// A sprite loaded: its id in the style, its index and its sheet
#[derive(Clone, Debug)]
pub struct Sprite {
    /// Its id in the style (`SpriteSource::id`)
    pub id: String,
    /// Its JSON index: each image's rectangle in the sheet and how it is drawn
    pub index: Json,
    /// Its sheet's pixels
    pub sheet: Sheet,
}

/// Loads a style's sprites (its `sprite` value) through `fetch`, each sheet decoded by the host's `decode` (PNG bytes
/// to pixels): the `@2x` files on a high-density screen, the plain ones if a server has none. A sprite that fails is
/// left out
pub async fn load_sprites<F: Fetch<Body: IntoBytes>>(
    (fetch, clock): (&F, &impl Clock),
    sprite: &Json,
    high_density: bool,
    decode: impl Fn(&[u8]) -> Option<Sheet>,
) -> Vec<Sprite> {
    let mut loaded = Vec::new();

    for source in sprite_sources(sprite) {
        let mut found = load_sprite((fetch, clock), &source, high_density, &decode).await;

        if found.is_none() && high_density {
            found = load_sprite((fetch, clock), &source, false, &decode).await;
        }
        loaded.extend(found);
    }

    loaded
}

/// One sprite at one density; None when a file is missing, the index is not a JSON object or the sheet not an image
async fn load_sprite<F: Fetch<Body: IntoBytes>>(
    (fetch, clock): (&F, &impl Clock),
    source: &SpriteSource,
    high_density: bool,
    decode: &impl Fn(&[u8]) -> Option<Sheet>,
) -> Option<Sprite> {
    let file = async |extension: &str| {
        let url = sprite_file(&source.url, extension, high_density);
        let body = download(fetch, clock, &url, Priority::Auto).await.ok()??;

        Some(body.into_bytes())
    };

    let index = Json::parse(std::str::from_utf8(&file("json").await?).ok()?).ok()?;

    if !index.is_object() {
        return None;
    }

    let sheet = decode(&file("png").await?)?;

    Some(Sprite {
        id: source.id.clone(),
        index,
        sheet,
    })
}

/// The labels' style's `sprites` (`[{"id", "index"}]`, each sprite's id and JSON index as it was fetched) as JSON
#[must_use]
pub fn sprites_json(sprites: &[Sprite]) -> String {
    let entries: Vec<String> = sprites
        .iter()
        .map(|sprite| {
            format!(
                r#"{{"id":{},"index":{}}}"#,
                Json::String(sprite.id.clone()),
                sprite.index
            )
        })
        .collect();

    format!("[{}]", entries.join(","))
}

/// The images of a sprite's index (`{"name": {"width", "height", "pixelRatio", "sdf", "stretchX", "stretchY",
/// "content"}}`, `MapLibre`'s sprite JSON), each at its own texels (its place in an atlas left out)
#[must_use]
pub fn sprite_images(index: &Json) -> HashMap<String, IconImage> {
    let pairs = |value: Option<&Json>| -> Vec<[f64; 2]> {
        value.and_then(Json::as_array).map_or_else(Vec::new, |list| {
            list.iter()
                .filter_map(|pair| match pair.as_array()?.as_slice() {
                    [a, b] => Some([a.as_f64()?, b.as_f64()?]),
                    _ => None,
                })
                .collect()
        })
    };

    let Json::Object(images) = index else {
        return HashMap::new();
    };

    images
        .iter()
        .map(|(name, image)| {
            let number = |key: &str, fallback: f64| image.get(key).and_then(Json::as_f64).unwrap_or(fallback);
            let content = match image.get("content").and_then(Json::as_array).map(Vec::as_slice) {
                Some([a, b, c, d]) => [a, b, c, d].map(Json::as_f64).into_iter().collect::<Option<Vec<f64>>>(),
                _ => None,
            };

            (
                name.clone(),
                IconImage {
                    at: [0.0, 0.0],
                    width: number("width", 0.0),
                    height: number("height", 0.0),
                    pixel_ratio: number("pixelRatio", 1.0),
                    sdf: matches!(image.get("sdf"), Some(Json::Bool(true))),
                    stretch_x: pairs(image.get("stretchX")),
                    stretch_y: pairs(image.get("stretchY")),
                    content: content.map(|c| [c[0], c[1], c[2], c[3]]),
                },
            )
        })
        .collect()
}

/// The images of a labels' style's `sprites` (`[{"id", "index"}]`) by their names in the style (`sprite_name`), each
/// at its own texels (`sprite_images`)
#[must_use]
pub fn images_of_sprites(sprites: &Json) -> HashMap<String, IconImage> {
    let mut images = HashMap::new();

    for sprite in sprites.as_array().into_iter().flatten() {
        let (Some(id), Some(index)) = (sprite.get("id").and_then(Json::as_str), sprite.get("index")) else {
            continue;
        };

        images.extend(
            sprite_images(index)
                .into_iter()
                .map(|(name, image)| (sprite_name(id, &name), image)),
        );
    }

    images
}

/// An image of a sprite: its rectangle in its sheet (pixels), and its place in the icon atlas once asked
#[derive(Debug)]
struct SheetImage {
    sheet: Arc<Sheet>,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    /// Image pixels per CSS pixel
    pixel_ratio: f32,
    packing: Packing,
}

/// Where an image of a sprite stands with the icon atlas
#[derive(Clone, Copy, Debug)]
enum Packing {
    /// No label or pattern has shown it yet
    NotAsked,
    /// Cut into the atlas: its texels' top left corner there
    Placed(u32, u32),
    /// Without a place: its rectangle leaves its sheet, or the atlas is full
    Refused,
}

/// The images of a map's sprites, by name: each cut from its sheet into the map's icon atlas the first time a label or
/// a pattern shows it. A name is a prefix its style's layers share (two basemaps may each have a `bus`), then the
/// image's name in the style
#[derive(Debug, Default)]
pub struct Sprites {
    images: HashMap<String, SheetImage>,
}

impl Sprites {
    /// The images of a sprite's `index` (`{"name": {"x", "y", "width", "height", "pixelRatio"}}`: an entry without
    /// its rectangle is left out), `prefix` then their names in the style (`sprite_name` of `id`), cut from `sheet` on
    /// first use. An image of the same name is replaced (its former place in the atlas stays taken), unless it is the
    /// same rectangle: a sprite given again (to the engine that took over another's atlas) keeps its images' places
    pub fn add(&mut self, prefix: &str, id: &str, index: &Json, sheet: Sheet) {
        let Json::Object(entries) = index else {
            return;
        };
        let sheet = Arc::new(sheet);

        for (name, image) in entries {
            let pixels = |key: &str| {
                let value = image.get(key).and_then(Json::as_f64)?;

                (value >= 0.0).then_some(value as u32)
            };
            let (Some(x), Some(y), Some(width), Some(height)) =
                (pixels("x"), pixels("y"), pixels("width"), pixels("height"))
            else {
                continue;
            };
            let pixel_ratio = image.get("pixelRatio").and_then(Json::as_f64).unwrap_or(1.0);
            let name = format!("{prefix}{}", sprite_name(id, name));
            let packing = self
                .images
                .get(&name)
                .filter(|known| (known.x, known.y, known.width, known.height) == (x, y, width, height))
                .map_or(Packing::NotAsked, |known| known.packing);

            self.images.insert(
                name,
                SheetImage {
                    sheet: sheet.clone(),
                    x,
                    y,
                    width,
                    height,
                    pixel_ratio: if pixel_ratio > 0.0 { pixel_ratio as f32 } else { 1.0 },
                    packing,
                },
            );
        }
    }

    /// Forgets the images whose names start with `prefix` (a basemap removed; their places in the atlas stay taken)
    pub fn remove(&mut self, prefix: &str) {
        self.images.retain(|name, _| !name.starts_with(prefix));
    }

    /// Where image `name` is in `atlas`, cut from its sheet and packed the first time; None for a name without image,
    /// an image outside its sheet, or once the atlas is full
    pub fn place(&mut self, name: &str, atlas: &mut IconAtlas) -> Option<(u32, u32)> {
        let image = self.images.get_mut(name)?;

        if matches!(image.packing, Packing::NotAsked) {
            let place = cut(image).and_then(|rgba| atlas.add((image.width, image.height), &rgba));

            image.packing = place.map_or(Packing::Refused, |(x, y)| Packing::Placed(x, y));
        }

        match image.packing {
            Packing::Placed(x, y) => Some((x, y)),
            Packing::NotAsked | Packing::Refused => None,
        }
    }

    /// Where a tile's labels' icons (`names`, under `prefix`) are in `atlas`, as `tile::in_atlases` takes them: x, y
    /// each, -1, -1 for an image the atlas does not have
    pub fn icon_places(&mut self, prefix: &str, names: &[String], atlas: &mut IconAtlas) -> Vec<i32> {
        names
            .iter()
            .flat_map(|name| match self.place(&format!("{prefix}{name}"), atlas) {
                Some((x, y)) => [x as i32, y as i32],
                None => [-1, -1],
            })
            .collect()
    }

    /// Where a tile's patterns (`names`, under `prefix`) are in `atlas`, as the vector tiles' styles take them: five
    /// numbers each, x, y, width, height (texels) and pixels per CSS pixel, zeros for an image the atlas does not have
    pub fn pattern_places(&mut self, prefix: &str, names: &[String], atlas: &mut IconAtlas) -> Vec<f32> {
        names
            .iter()
            .flat_map(|name| {
                let name = format!("{prefix}{name}");

                match (self.place(&name, atlas), self.images.get(&name)) {
                    (Some((x, y)), Some(image)) => [
                        x as f32,
                        y as f32,
                        image.width as f32,
                        image.height as f32,
                        image.pixel_ratio,
                    ],
                    _ => [0.0; 5],
                }
            })
            .collect()
    }
}

/// An image's rows out of its sheet (RGBA); None when its rectangle is empty or leaves the sheet
fn cut(image: &SheetImage) -> Option<Vec<u8>> {
    let sheet = &image.sheet;
    let inside = image.width > 0
        && image.height > 0
        && image.x + image.width <= sheet.width
        && image.y + image.height <= sheet.height
        && sheet.rgba.len() >= (sheet.width as usize) * (sheet.height as usize) * 4;

    if !inside {
        return None;
    }

    let row_bytes = image.width as usize * 4;
    let mut rgba = Vec::with_capacity(row_bytes * image.height as usize);

    for row in image.y..image.y + image.height {
        let from = (row as usize * sheet.width as usize + image.x as usize) * 4;

        rgba.extend_from_slice(&sheet.rgba[from..from + row_bytes]);
    }

    Some(rgba)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(text: &str) -> Json {
        Json::parse(text).unwrap()
    }

    /// A sheet of 4 × 2 pixels, each pixel's red its column and green its row
    fn sheet() -> Sheet {
        let rgba = (0..2u8)
            .flat_map(|y| (0..4u8).flat_map(move |x| [x, y, 0, 255]))
            .collect();

        Sheet {
            width: 4,
            height: 2,
            rgba,
        }
    }

    #[test]
    fn a_style_s_sprite_is_one_url_or_several_with_their_ids() {
        let one = sprite_sources(&json(r#""https://a/sprite""#));
        let several = sprite_sources(&json(
            r#"[{"id":"default","url":"https://a/s"},{"id":"roads","url":"https://b/s"},{"id":"no url"}]"#,
        ));

        assert_eq!(one.len(), 1);
        assert_eq!(
            (one[0].id.as_str(), one[0].url.as_str()),
            ("default", "https://a/sprite")
        );
        assert_eq!(
            several.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            ["default", "roads"]
        );
        assert_eq!(sprite_sources(&json(r#""""#)), []);
        assert_eq!(sprite_sources(&Json::Null), []);
    }

    #[test]
    fn a_sprite_s_file_takes_its_density_and_extension_before_the_query() {
        assert_eq!(sprite_file("https://a/sprite", "json", false), "https://a/sprite.json");
        assert_eq!(sprite_file("https://a/sprite", "png", true), "https://a/sprite@2x.png");
        assert_eq!(
            sprite_file("https://a/sprite?key=1", "png", true),
            "https://a/sprite@2x.png?key=1"
        );
    }

    #[test]
    fn the_images_of_a_sprite_other_than_the_default_are_named_with_its_id() {
        let images = images_of_sprites(&json(
            r#"[{"id":"default","index":{"bus":{"x":0,"y":0,"width":2,"height":2}}},
                {"id":"roads","index":{"shield":{"x":0,"y":0,"width":4,"height":2,"pixelRatio":2,"sdf":true}}}]"#,
        ));

        assert_eq!(images["bus"].width, 2.0);
        assert_eq!(images["roads:shield"].pixel_ratio, 2.0);
        assert!(images["roads:shield"].sdf);
    }

    #[test]
    fn an_image_is_cut_from_its_sheet_on_first_use_and_keeps_its_place() {
        let mut sprites = Sprites::default();
        let mut atlas = IconAtlas::default();
        let index = json(
            r#"{"right":{"x":2,"y":0,"width":2,"height":2,"pixelRatio":2},
                "outside":{"x":3,"y":0,"width":2,"height":2},
                "no rectangle":{"width":2}}"#,
        );

        sprites.add("map/", "default", &index, sheet());

        let place = sprites.place("map/right", &mut atlas);

        assert!(place.is_some());
        assert_eq!(sprites.place("map/right", &mut atlas), place);
        assert_eq!(sprites.place("map/outside", &mut atlas), None);
        assert_eq!(sprites.place("map/no rectangle", &mut atlas), None);
        assert_eq!(sprites.place("right", &mut atlas), None);

        let (x, y) = place.unwrap();
        let names = ["right".to_owned(), "missing".to_owned()];

        assert_eq!(
            sprites.icon_places("map/", &names, &mut atlas),
            [x as i32, y as i32, -1, -1]
        );
        assert_eq!(
            sprites.pattern_places("map/", &names, &mut atlas),
            [x as f32, y as f32, 2.0, 2.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0]
        );

        // The same sprite given again: its images keep their places
        sprites.add("map/", "default", &index, sheet());
        assert_eq!(sprites.place("map/right", &mut atlas), place);

        sprites.remove("map/");
        assert_eq!(sprites.place("map/right", &mut atlas), None);
    }

    #[test]
    fn an_image_s_rows_are_those_of_its_rectangle() {
        let mut sprites = Sprites::default();

        sprites.add(
            "",
            "default",
            &json(r#"{"right":{"x":2,"y":0,"width":2,"height":2}}"#),
            sheet(),
        );

        let rows = cut(&sprites.images["right"]).unwrap();

        assert_eq!(rows, [2, 0, 0, 255, 3, 0, 0, 255, 2, 1, 0, 255, 3, 1, 0, 255]);
    }
}
