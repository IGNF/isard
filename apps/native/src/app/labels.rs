//! The places named, as Liberty's place labels name them (`label_city`, `label_town`, `label_village`,
//! `label_other`: their fonts, sizes past their last zoom stop, colors and white halos), drawn by the engine's symbol
//! layer, which places them (the collision grid, the fades) as it places a page's. Threads fetch the place layer of
//! OpenFreeMap's tiles around the view (the SDK's `MAX_TILES` nearest the center, at the camera's level up to the
//! source's deepest) and the glyph ranges their names need (OpenFreeMap's fonts, `cartography::glyphs`); the frame's
//! thread packs the glyphs into the atlas and shapes the names (their lines wrapped at the style's `text-max-width`,
//! as the SDK's `shape`), then gives the engine every label at once when one comes or goes.

use super::buildings::{Template, tile_template};
use super::network::{Shared, Wake};
use glam::DVec2;
use isard_core::cartography::glyphs::{self, BUFFER, EM, Glyph};
use isard_core::data::mvt::{self, Kind, Value};
use isard_core::view::camera::mercator;
use isard_wgpu::Engine;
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
/// Floats per label and per quad (`isard_core::cartography::symbols`)
const LABEL_FLOATS: usize = 37;
/// A label with a text (`symbols::flag::TEXT`)
const TEXT_FLAG: f32 = 64.0;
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

/// A glyph in the atlas: its metrics and place (texels)
#[derive(Clone, Copy)]
struct Placed {
    width: u32,
    height: u32,
    left: i32,
    top: i32,
    advance: u32,
    at: Option<(u32, u32)>,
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
    fn add(&mut self, engine: &mut Engine, font: Font, glyph: &Glyph) {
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
        self.glyphs.insert(
            (font, glyph.id),
            Placed {
                width: glyph.width,
                height: glyph.height,
                left: glyph.left,
                top: glyph.top,
                advance: glyph.advance,
                at,
            },
        );
    }
}

/// A label shaped: its glyphs' quads (9 floats each, as `QUAD_FLOATS` past the label's index and before the angle)
/// and its ink's box, CSS pixels from the anchor
struct Shaped {
    quads: Vec<[f32; 9]>,
    bounds: [f32; 4],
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
    pub fn new(engine: &mut Engine, http: &Arc<Shared>, template: &Template, wake: &Wake) -> Result<Self, String> {
        let id = engine.add_symbols()?;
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
            let (http, template) = (http.clone(), template.clone());

            std::thread::Builder::new()
                .name(format!("isard labels {n}"))
                .spawn(move || {
                    while let Ok(job) = queue.lock().map_err(|_| ()).and_then(|q| q.recv().map_err(|_| ())) {
                        let done = match job {
                            Job::Tile(tile) => Done::Tile(
                                tile,
                                tile_template(&http, &template)
                                    .map(|t| places(&http, t, tile))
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
    pub fn update(&mut self, engine: &mut Engine, now: f64) {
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
    fn ask(&mut self, engine: &Engine) {
        let wanted = tiles_around(engine);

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
    fn send(&mut self, engine: &mut Engine) {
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

            let Some(shaped) = shape(&place.name, place.kind, &self.atlas.glyphs) else {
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
            styles.extend(style(place.kind));
            for q in shaped.quads {
                quads.push(label);
                quads.extend(q);
                quads.push(0.0);
            }
        }

        let paths = vec![0.0; anchors.len()];

        if let Err(error) = engine.set_symbols(self.id, &anchors, &boxes, &styles, &quads, &paths) {
            isard_wgpu::host::warn(&format!("labels: {error}"));
        }
    }
}

/// A label's style (`LABEL_FLOATS`): its fill, its white halo, a text, no direction, its own size at every zoom, no
/// icon, on the ground
fn style(kind: Naming) -> [f32; LABEL_FLOATS] {
    let mut out = [0.0; LABEL_FLOATS];
    let one = [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];

    out[..4].copy_from_slice(&kind.color);
    out[4..8].copy_from_slice(&[1.0; 4]);
    out[8] = HALO;
    out[9] = TEXT_FLAG;
    out[12..20].copy_from_slice(&one);
    out[28..36].copy_from_slice(&one);

    out
}

/// A name's glyphs on their lines (wrapped at spaces past the kind's `max_width`, each line centered), placed around
/// the anchor by their ink's box: above it, or centered on it. None if no glyph has ink
fn shape(text: &str, kind: Naming, glyphs: &HashMap<(Font, u32), Placed>) -> Option<Shaped> {
    let k = kind.size / EM;
    let chars: Vec<(char, Option<&Placed>)> = text
        .chars()
        .map(|c| (c, glyphs.get(&(kind.font, u32::from(c)))))
        .collect();
    let advance = |&(c, g): &(char, Option<&Placed>)| {
        g.map_or(if c.is_whitespace() { EM / 4.0 } else { 0.0 }, |g| f64::from(g.advance))
    };
    // Greedy wrapping at spaces
    let limit = kind.max_width * EM;
    let mut lines: Vec<Vec<(char, Option<&Placed>)>> = Vec::new();
    let mut line = Vec::new();
    let (mut width, mut last_space) = (0.0, None);

    for c in chars {
        width += advance(&c);
        if c.0.is_whitespace() {
            last_space = Some(line.len());
        }
        line.push(c);
        if width > limit
            && let Some(space) = last_space.filter(|&s| s > 0)
        {
            let rest = line.split_off(space + 1);

            line.pop();
            lines.push(std::mem::replace(&mut line, rest));
            width = line.iter().map(advance).sum();
            last_space = None;
        }
    }
    lines.push(line);

    let mut quads = Vec::new();
    let (mut lo, mut hi) = (DVec2::INFINITY, DVec2::NEG_INFINITY);
    let buffer = f64::from(BUFFER);

    for (i, line) in lines.iter().enumerate() {
        let baseline = i as f64 * LINE_HEIGHT * EM;
        let mut pen = -line.iter().map(advance).sum::<f64>() / 2.0;

        for c in line {
            if let Some(g) = c.1
                && let Some((u, v)) = g.at
            {
                let (w, h) = (f64::from(g.width) + 2.0 * buffer, f64::from(g.height) + 2.0 * buffer);
                let corner = DVec2::new(pen + f64::from(g.left) - buffer, baseline - f64::from(g.top) - buffer);

                quads.push([
                    corner.x as f32,
                    corner.y as f32,
                    w as f32,
                    h as f32,
                    u as f32,
                    v as f32,
                    (f64::from(u) + w) as f32,
                    (f64::from(v) + h) as f32,
                    1.0,
                ]);
                lo = lo.min(corner + buffer);
                hi = hi.max(corner + DVec2::new(w, h) - buffer);
            }
            pen += advance(c);
        }
    }
    if quads.is_empty() {
        return None;
    }

    // Above the anchor, or centered on it
    let shift = DVec2::new(
        -(lo.x + hi.x) / 2.0,
        if kind.bottom { -hi.y } else { -(lo.y + hi.y) / 2.0 },
    );

    for q in &mut quads {
        q[0] = ((f64::from(q[0]) + shift.x) * k) as f32;
        q[1] = ((f64::from(q[1]) + shift.y) * k) as f32;
        q[2] = (f64::from(q[2]) * k) as f32;
        q[3] = (f64::from(q[3]) * k) as f32;
        q[8] = k as f32;
    }

    let (lo, hi) = ((lo + shift) * k, (hi + shift) * k);

    Some(Shaped {
        quads,
        bounds: [lo.x as f32, lo.y as f32, hi.x as f32, hi.y as f32],
    })
}

/// The tiles the labels come from: the `MAX_TILES` nearest the center at the camera's level (up to the source's
/// deepest) within the view's bounds (the SDK's `tilesAround`)
fn tiles_around(engine: &Engine) -> Vec<Tile> {
    let camera = engine.camera_as_moved();
    let z = camera.zoom.floor().clamp(0.0, SOURCE_MAX_ZOOM) as u8;
    let n = f64::from(1u32 << z);
    let bounds = engine.bounds();
    let (west_north, east_south) = (mercator(bounds[0], bounds[3]) * n, mercator(bounds[2], bounds[1]) * n);
    let center = camera.center * n;
    let reach = (MAX_TILES as f64).sqrt().ceil() + 2.0;
    let (x0, x1) = (
        (center.x.floor() - reach).max(west_north.x.floor()).max(0.0),
        (center.x.floor() + reach).min(east_south.x.floor()).min(n - 1.0),
    );
    let (y0, y1) = (
        (center.y.floor() - reach).max(west_north.y.floor()).max(0.0),
        (center.y.floor() + reach).min(east_south.y.floor()).min(n - 1.0),
    );
    let mut tiles: Vec<(f64, Tile)> = Vec::new();

    for y in y0 as u32..=y1.max(y0) as u32 {
        for x in x0 as u32..=x1.max(x0) as u32 {
            let d = (DVec2::new(f64::from(x), f64::from(y)) + 0.5 - center).length();

            tiles.push((d, (z, x, y)));
        }
    }
    tiles.sort_by(|a, b| a.0.total_cmp(&b.0));
    tiles.into_iter().take(MAX_TILES).map(|(_, t)| t).collect()
}

/// The places of a tile's place layer that Liberty names at street level, with their names (its `text-field`: the
/// Latin name and the other, else the English name, else the name)
fn places(http: &Shared, template: &str, (z, x, y): Tile) -> Vec<Place> {
    let url = template
        .replace("{z}", &z.to_string())
        .replace("{x}", &x.to_string())
        .replace("{y}", &y.to_string());
    let Some((200, body)) = http.get(&url) else {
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
                .features
                .iter()
                .filter(|f| f.kind == Kind::Point)
                .flat_map(move |f| {
                    let text = |key| layer.property(f, key).and_then(Value::string).filter(|s| !s.is_empty());
                    let name = match (text("name:latin"), text("name:nonlatin")) {
                        (Some(latin), Some(other)) => Some(format!("{latin}\n{other}")),
                        _ => text("name_en").or_else(|| text("name")).map(str::to_owned),
                    };
                    let capital = layer.property(f, "capital").and_then(Value::number) == Some(2.0);
                    let kind = text("class").and_then(|class| kind_of(class, capital));

                    name.zip(kind).into_iter().flat_map(move |(name, kind)| {
                        f.geometry.iter().flatten().filter_map(move |&[px, py]| {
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

    match http.get(&url) {
        Some((200, body)) => glyphs::read(&body).unwrap_or_default(),
        _ => Vec::new(),
    }
}
