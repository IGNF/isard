//! The places named, as Liberty's place labels name them (`label_city`, `label_town`, `label_village`,
//! `label_other`: their fonts, sizes past their last zoom stop, colors and white halos), drawn by the engine's symbol
//! layer, which places them (the collision grid, the fades) as it places a page's. Threads fetch the place layer of
//! OpenFreeMap's tiles around the view (the SDK's `MAX_TILES` nearest the center, at the camera's level up to the
//! source's deepest) and the glyph ranges their names need (OpenFreeMap's fonts, `isard_layers::labels::glyphs`); the frame's
//! thread packs the glyphs into the atlas and shapes the names (their lines wrapped at the style's `text-max-width`,
//! as the SDK's `shape`), then gives the engine every label at once when one comes or goes.

use super::network::{Shared, Wake};
use super::target::MapTarget;
use super::vectors::{SharedStyle, loaded_style};
use glam::DVec2;
use isard_core::cartography::vector_tiles::tiles_around;
use isard_graphic_engine::scene::text::{self, Anchor, BUFFER, Placed, TextLayout, TextPart};
use isard_layers::labels::glyphs::{self, Glyph};
use isard_layers::labels::placement::text_style;
use isard_layers::vector_tiles::mvt::{self, GeometryType, Value};
use isard_layers::xyz::download::download;
use isard_system::Priority;
use isard_system::native::{Thread, block_on};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

/// OpenFreeMap's fonts
const GLYPHS: &str = "https://tiles.openfreemap.org/fonts/{fontstack}/{range}.pbf";
/// The source's deepest level, and the tiles around the view the labels come from (the SDK's `MAX_TILES`)
const SOURCE_MAX_ZOOM: f64 = 14.0;
const MAX_TILES: usize = 36;
/// Milliseconds between two updates of the tiles while the camera moves
const MOVE_REFRESH_MS: f64 = 250.0;
/// The glyph atlas: one page this size, glyphs packed in rows
const ATLAS: u32 = 1024;
/// Its halo's width and the line height (ems)
const HALO: f32 = 1.0;
const LINE_HEIGHT: f64 = 1.2;
/// Threads fetching the tiles and the glyphs
const THREADS: usize = 2;

/// A tile: level, column, row
type Tile = (u8, u32, u32);

/// The fonts of the labels
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Font {
    Regular,
    Italic,
}

impl Font {
    fn stack(self) -> &'static str {
        match self {
            Self::Regular => "Noto%20Sans%20Regular",
            Self::Italic => "Noto%20Sans%20Italic",
        }
    }
}

/// How a class of places is named: Liberty's layer for it
#[derive(Clone, Copy, Debug)]
struct Naming {
    font: Font,
    /// CSS pixels
    size: f64,
    color: [f32; 4],
    /// The text above its point (`text-anchor: bottom`), else centered on it
    bottom: bool,
    /// `text-max-width` (ems)
    max_width: f64,
    /// Placed before the others (the style's layers from the top down)
    rank: u8,
}

impl Naming {
    /// How its text is laid out
    fn layout(self) -> TextLayout {
        TextLayout {
            size: self.size,
            max_width: self.max_width,
            line_height: LINE_HEIGHT,
            anchor: if self.bottom { Anchor::Bottom } else { Anchor::Center },
            offset: [0.0, 0.0],
        }
    }
}

/// A place of a tile: where, its name, how it is named
#[derive(Clone, Debug)]
struct Place {
    at: DVec2,
    name: String,
    kind: Naming,
}

/// Liberty's place layer for a class, if it names it at street level
fn kind_of(class: &str, capital: bool) -> Option<Naming> {
    let black = [0.0, 0.0, 0.0, 1.0];
    let named = |font, size, color, bottom, max_width, rank| Naming {
        font,
        size,
        color,
        bottom,
        max_width,
        rank,
    };

    match class {
        "city" => Some(named(
            Font::Regular,
            if capital { 19.0 } else { 18.0 },
            black,
            true,
            8.0,
            0,
        )),
        "town" => Some(named(Font::Regular, 14.0, black, true, 8.0, 1)),
        "village" => Some(named(Font::Regular, 12.0, black, true, 8.0, 2)),
        "continent" | "country" | "state" => None,
        _ => Some(named(Font::Italic, 10.0, [0.2, 0.2, 0.2, 1.0], false, 9.0, 3)),
    }
}

/// What the threads are asked for
enum Job {
    Tile(Tile),
    Glyphs(Font, u32),
}

/// What they answer
enum Done {
    Tile(Tile, Vec<Place>),
    Glyphs(Font, Vec<Glyph>),
}

/// The glyphs packed in rows into the atlas's page
#[derive(Default)]
struct Atlas {
    glyphs: HashMap<(Font, u32), Placed>,
    ranges: HashSet<(Font, u32)>,
    /// The row being filled: its top, height, and where the next glyph goes
    row: (u32, u32, u32),
}

impl Atlas {
    /// A glyph put into the atlas (uploaded to the engine's page)
    fn add(&mut self, engine: &mut impl MapTarget, font: Font, glyph: &Glyph) {
        let (w, h) = (glyph.width + 2 * BUFFER, glyph.height + 2 * BUFFER);
        let at = (!glyph.bitmap.is_empty()).then(|| {
            let (top, height, x) = self.row;
            let (top, height, x) = if x + w > ATLAS {
                (top + height + 1, 0, 0)
            } else {
                (top, height, x)
            };

            self.row = (top, height.max(h), x + w + 1);

            (x, top)
        });
        let at = at.filter(|&(_, y)| y + h <= ATLAS);

        if let Some((x, y)) = at {
            engine.update_glyph_page(0, x as i32, y as i32, w as i32, h as i32, &glyph.bitmap);
        }
        self.glyphs.insert((font, glyph.id), glyph.placed(at));
    }
}

/// The layer: the places of the tiles around the view, the glyphs loaded
pub struct Labels {
    id: u32,
    tiles: HashMap<Tile, Vec<Place>>,
    asked: HashSet<Tile>,
    atlas: Atlas,
    jobs: Sender<Job>,
    done: Receiver<Done>,
    /// Glyph ranges on their way
    ranges_asked: usize,
    /// The labels given to the engine are no longer those of the tiles and glyphs held
    changed: bool,
    updated: Option<([u64; 5], f64)>,
}

impl Labels {
    /// The layer on `engine`, its tiles and glyphs fetched through `http` (the buildings' source tiles, shared),
    /// `wake` called once each is in
    pub fn new(
        engine: &mut impl MapTarget,
        http: &Arc<Shared>,
        style: &SharedStyle,
        wake: &Wake,
    ) -> Result<Self, String> {
        let id = engine.add_symbols()?;

        // A basemap's labels: under the application's own, over the layers added after them
        engine.keep_layer_on_top(id);
        let (jobs, queue) = channel::<Job>();
        let (finished, done) = channel();
        let queue = Arc::new(Mutex::new(queue));

        engine.set_glyph_pages(ATLAS as i32, ATLAS as i32, 1)?;
        // The sizes are per label: the layer's own scale and opacity 1, at every zoom, in front of the buildings
        engine.set_symbol_layer(
            id,
            &[0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
            &[0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
            0.0,
            24.0,
            true,
            false,
        );
        for n in 0..THREADS {
            let (queue, finished, wake) = (queue.clone(), finished.clone(), wake.clone());
            let (http, style) = (http.clone(), style.clone());

            std::thread::Builder::new()
                .name(format!("isard labels {n}"))
                .spawn(move || {
                    while let Ok(job) = queue.lock().map_err(|_| ()).and_then(|q| q.recv().map_err(|_| ())) {
                        let done = match job {
                            Job::Tile(tile) => Done::Tile(
                                tile,
                                loaded_style(&http, &style)
                                    .map(|loaded| places(&http, &loaded.tiles, tile))
                                    .unwrap_or_default(),
                            ),
                            Job::Glyphs(font, start) => Done::Glyphs(font, glyph_range(&http, font, start)),
                        };

                        if finished.send(done).is_err() {
                            return;
                        }
                        wake();
                    }
                })
                .map_err(|e| e.to_string())?;
        }

        Ok(Self {
            id,
            tiles: HashMap::new(),
            asked: HashSet::new(),
            atlas: Atlas::default(),
            jobs,
            done,
            ranges_asked: 0,
            changed: false,
            updated: None,
        })
    }

    /// Whether tiles or glyphs are on their way
    pub fn waiting(&self) -> bool {
        !self.asked.is_empty() || self.ranges_asked > 0
    }

    /// Once a frame, before it is drawn: what came in, the tiles around the view asked for (every `MOVE_REFRESH_MS`
    /// while the camera moves), the labels given again to the engine if they changed
    pub fn update(&mut self, engine: &mut impl MapTarget, now: f64) {
        while let Ok(done) = self.done.try_recv() {
            match done {
                Done::Tile(tile, places) => {
                    if self.asked.remove(&tile) {
                        self.tiles.insert(tile, places);
                    }
                }
                Done::Glyphs(font, glyphs) => {
                    self.ranges_asked -= 1;
                    for glyph in &glyphs {
                        self.atlas.add(engine, font, glyph);
                    }
                }
            }
            self.changed = true;
        }

        let camera = engine.camera_as_moved();
        let key = [
            camera.center.x,
            camera.center.y,
            camera.zoom,
            camera.pitch,
            camera.bearing,
        ]
        .map(f64::to_bits);

        if self
            .updated
            .is_none_or(|(last, at)| last != key && now - at >= MOVE_REFRESH_MS)
        {
            self.updated = Some((key, now));
            self.ask(engine);
        }
        if self.changed {
            self.changed = false;
            self.send(engine);
        }
    }

    /// The tiles around the view asked for, those out of it let go
    fn ask(&mut self, engine: &impl MapTarget) {
        let wanted = tiles_in_view(engine);

        self.tiles.retain(|tile, _| {
            let keep = wanted.contains(tile);

            self.changed |= !keep;
            keep
        });
        self.asked.retain(|tile| wanted.contains(tile));
        for tile in wanted {
            if !self.tiles.contains_key(&tile) && self.asked.insert(tile) {
                let _ = self.jobs.send(Job::Tile(tile));
            }
        }
    }

    /// Every label whose glyphs are loaded to the engine, the ranges of the others' asked for
    fn send(&mut self, engine: &mut impl MapTarget) {
        let mut places: Vec<&Place> = self.tiles.values().flatten().collect();
        let mut seen = HashSet::new();

        // The style's layers from the top down; a place on the edge of two tiles once
        places.sort_by_key(|p| p.kind.rank);
        places.retain(|p| seen.insert((p.name.clone(), (p.at * 1e6).round().as_i64vec2().to_array())));

        let (mut anchors, mut boxes, mut styles, mut quads) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());

        for place in places {
            let missing: Vec<u32> = place
                .name
                .chars()
                .map(u32::from)
                .filter(|&c| !self.atlas.glyphs.contains_key(&(place.kind.font, c)))
                .collect();

            if !missing.is_empty() {
                for start in missing.iter().map(|c| c / 256 * 256) {
                    if self.atlas.ranges.insert((place.kind.font, start))
                        && self.jobs.send(Job::Glyphs(place.kind.font, start)).is_ok()
                    {
                        self.ranges_asked += 1;
                    }
                }
                continue;
            }

            let font = place.kind.font;
            let glyph = |font, c: char| self.atlas.glyphs.get(&(font, u32::from(c))).copied();
            let name = [TextPart {
                text: &place.name,
                scale: 1.0,
                font,
            }];
            let Some(shaped) = text::shape(&name, glyph, &place.kind.layout()) else {
                continue;
            };
            let label = (anchors.len() / 2) as f32;
            let pad = HALO + 1.0;

            anchors.extend([place.at.x, place.at.y]);
            boxes.extend([
                shaped.bounds[0] - pad,
                shaped.bounds[1] - pad,
                shaped.bounds[2] + pad,
                shaped.bounds[3] + pad,
            ]);
            styles.extend(text_style(place.kind.color, [1.0; 4], HALO));
            for mut q in shaped.quads {
                q[0] = label;
                quads.extend(q);
            }
        }

        let paths = vec![0.0; anchors.len()];

        if let Err(error) = engine.set_symbols(self.id, &anchors, &boxes, &styles, &quads, &paths) {
            isard_wgpu::host::warn(&format!("labels: {error}"));
        }
    }
}

/// The tiles the labels come from: the `MAX_TILES` nearest the center at the camera's level (up to the source's
/// deepest) within the view's bounds
fn tiles_in_view(engine: &impl MapTarget) -> Vec<Tile> {
    let camera = engine.camera_as_moved();
    let z = camera.zoom.floor().clamp(0.0, SOURCE_MAX_ZOOM) as u8;

    let Ok(bounds) = <[f64; 4]>::try_from(&*engine.bounds()) else {
        return Vec::new();
    };

    tiles_around(z, camera.center, bounds, MAX_TILES)
        .into_iter()
        .map(|(x, y)| (z, x, y))
        .collect()
}

/// The places of a tile's place layer that Liberty names at street level, with their names (its `text-field`: the
/// Latin name and the other, else the English name, else the name)
fn places(http: &Shared, template: &str, (z, x, y): Tile) -> Vec<Place> {
    let url = template
        .replace("{z}", &z.to_string())
        .replace("{x}", &x.to_string())
        .replace("{y}", &y.to_string());
    let Ok(Some(body)) = block_on(download(http, &Thread, &url, Priority::Auto)) else {
        return Vec::new();
    };
    let Ok(layers) = mvt::decode(&body, |name| name == "place") else {
        return Vec::new();
    };
    let n = f64::from(1u32 << z);
    let corner = DVec2::new(f64::from(x), f64::from(y));

    layers
        .iter()
        .flat_map(|layer| {
            let extent = f64::from(layer.extent);

            layer
                .features()
                .filter(|f| f.geometry_type() == GeometryType::Point)
                .flat_map(move |f| {
                    let text = |key| f.property(key).and_then(Value::string).filter(|s| !s.is_empty());
                    let name = match (text("name:latin"), text("name:nonlatin")) {
                        (Some(latin), Some(other)) => Some(format!("{latin}\n{other}")),
                        _ => text("name_en").or_else(|| text("name")).map(str::to_owned),
                    };
                    let capital = f.property("capital").and_then(Value::number) == Some(2.0);
                    let kind = text("class").and_then(|class| kind_of(class, capital));

                    name.zip(kind).into_iter().flat_map(move |(name, kind)| {
                        f.geometry().flatten().filter_map(move |&[px, py]| {
                            let p = DVec2::new(f64::from(px), f64::from(py));

                            // A point on the tile's edge is the next tile's too: drawn once
                            (p.x >= 0.0 && p.y >= 0.0 && p.x < extent && p.y < extent).then(|| Place {
                                at: (corner + p / extent) / n,
                                name: name.clone(),
                                kind,
                            })
                        })
                    })
                })
        })
        .collect()
}

/// The glyphs of a font's range from `start`
fn glyph_range(http: &Shared, font: Font, start: u32) -> Vec<Glyph> {
    let url = GLYPHS
        .replace("{fontstack}", font.stack())
        .replace("{range}", &format!("{start}-{}", start + 255));

    http.get(&url)
        .map(|body| glyphs::read(&body).unwrap_or_default())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_named_as_liberty_names_them_at_street_level() {
        let city = kind_of("city", false).expect("named");
        let capital = kind_of("city", true).expect("named");
        let quarter = kind_of("neighbourhood", false).expect("named");

        assert_eq!((city.size, capital.size, city.font), (18.0, 19.0, Font::Regular));
        assert!(city.bottom && !quarter.bottom);
        assert_eq!((quarter.font, quarter.rank), (Font::Italic, 3));
        // Larger places first
        assert!(city.rank < kind_of("town", false).expect("named").rank);
        assert!(kind_of("country", false).is_none() && kind_of("state", true).is_none());
    }

    #[test]
    fn a_naming_lays_its_text_out_as_its_layer_does() {
        let layout = kind_of("town", false).expect("named").layout();

        assert_eq!(
            layout,
            TextLayout {
                size: 14.0,
                max_width: 8.0,
                line_height: LINE_HEIGHT,
                anchor: Anchor::Bottom,
                offset: [0.0, 0.0],
            }
        );
    }
}
