//! The buildings of OpenFreeMap's vector tiles raised in 3D, as the SDK's `vectorTiles(…).vectors()` raises a style's
//! `fill-extrusion` layers (here Liberty's, its style read once and evaluated as the browser's workers evaluate it:
//! `isard_layers::vector_tiles::styles`). The tiles in view are the engine's (`vectorTilesInView`, as the SDK asks for
//! them, past the source's deepest level cut again down to level 18); threads fetch each one, read it
//! (`isard_layers::vector_tiles::mvt`), style its features, cut its polygons to the tile and make it ready for the GPU
//! (`cartography::vector_tiles::tessellate`), as the browser's basemap workers do; the frame's thread only uploads it
//! (`setVectorTileMesh`, `setVectorTileStyles`). A tile out of view is kept until the tiles over its ground are all drawn, then parked on the
//! GPU, shown again as it is if the view comes back.

use super::network::{Shared, Wake};
use super::target::MapTarget;
use glam::DVec2;
use isard_core::cartography::vector_tiles::{self, TileFills, TileLines, TileMesh, cut};
use isard_core::city::extrusion::Roofs;
use isard_core::mesh::polylines::Polylines;
use isard_core::mesh::shapes::Polygons;
use isard_data::style::TileStyles;
use isard_layers::maplibre_style::{Drawn, Style};
use isard_layers::vector_tiles::mvt;
use isard_layers::vector_tiles::styles::{self, Source, TileAt};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};

/// OpenFreeMap's planet: its TileJSON names the tiles of its current version
const TILEJSON: &str = "https://tiles.openfreemap.org/planet";
/// OpenFreeMap's Liberty style, whose `fill-extrusion` layers are drawn
const STYLE: &str = "https://tiles.openfreemap.org/styles/liberty";
/// The source's deepest level, and the deepest the tiles are cut at past it (the SDK's `OVERZOOM_LEVEL`)
const SOURCE_MAX_ZOOM: u8 = 14;
const OVERZOOM_LEVEL: u8 = 18;
/// Liberty's `building-3d`'s first zoom
const MIN_ZOOM: f64 = 14.0;
/// The source's first level with buildings (OpenMapTiles' schema): the tiles above it are not fetched
const SOURCE_MIN_ZOOM: u8 = 13;
/// The last zoom a tile of the deepest level is drawn at
const LAST_ZOOM: f64 = 24.0;
/// Milliseconds between two updates of the tiles while the camera moves (the SDK's `VECTOR_MOVE_REFRESH_MS`)
const MOVE_REFRESH_MS: f64 = 250.0;
/// Tiles read and cut at the same time
const THREADS: usize = 4;

/// A tile: level, column, row
type Tile = (u8, u32, u32);

/// The URL template of the source's tiles, read once from its TileJSON by the first thread that needs it
pub type Template = Arc<OnceLock<Option<String>>>;
/// The style's `fill-extrusion` layers, read once by the first thread that needs them
type Extrusions = Arc<OnceLock<Option<Style>>>;

/// A tile cut and made ready, as `setVectorTileMesh` and `setVectorTileStyles` take it
struct Ready {
    points: Vec<f64>,
    ring_start: Vec<u32>,
    polygon_start: Vec<u32>,
    feature: Vec<u32>,
    mesh: TileMesh,
    styles: TileStyles,
}

/// A tile asked of the threads
struct Job {
    tile: Tile,
    /// Out of view since: not read if not yet
    dropped: Arc<AtomicBool>,
}

/// The layer: its tiles in view, asked for, drawn and parked
pub struct Buildings {
    id: u32,
    in_view: Vec<u32>,
    keys: HashMap<Tile, u32>,
    asked: HashMap<Tile, Arc<AtomicBool>>,
    drawn: HashSet<Tile>,
    parked: HashSet<Tile>,
    jobs: Sender<Job>,
    done: Receiver<(Tile, Option<Ready>)>,
    /// The camera at the last update, and when it was
    updated: Option<([u64; 5], f64)>,
}

impl Buildings {
    /// The layer on `engine`, its tiles fetched through `http`, `wake` called once each one is ready
    pub fn new(
        engine: &mut impl MapTarget,
        http: &Arc<Shared>,
        template: &Template,
        wake: &Wake,
    ) -> Result<Self, String> {
        let id = engine.add_vector_tiles()?;
        let (jobs, queue) = channel::<Job>();
        let (finished, done) = channel();
        let queue = Arc::new(Mutex::new(queue));
        let extrusions = Extrusions::default();

        // One extrusion sublayer from its first zoom, solid, round caps and joins, nothing translated
        engine.set_vector_sublayers(
            id,
            &[2],
            &[MIN_ZOOM, LAST_ZOOM],
            &[1],
            &[0.0; 4],
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
        );
        for n in 0..THREADS {
            let (queue, finished, wake) = (queue.clone(), finished.clone(), wake.clone());
            let (http, template, extrusions) = (http.clone(), template.clone(), extrusions.clone());

            std::thread::Builder::new()
                .name(format!("isard buildings {n}"))
                .spawn(move || {
                    while let Ok(job) = queue.lock().map_err(|_| ()).and_then(|q| q.recv().map_err(|_| ())) {
                        if job.dropped.load(Ordering::Relaxed) {
                            continue;
                        }

                        let ready = tile_template(&http, &template)
                            .zip(extrusion_layers(&http, &extrusions))
                            .and_then(|(t, style)| cut_tile(&http, t, style, job.tile));

                        if finished.send((job.tile, ready)).is_err() {
                            return;
                        }
                        wake();
                    }
                })
                .map_err(|e| e.to_string())?;
        }

        Ok(Self {
            id,
            in_view: Vec::new(),
            keys: HashMap::new(),
            asked: HashMap::new(),
            drawn: HashSet::new(),
            parked: HashSet::new(),
            jobs,
            done,
            updated: None,
        })
    }

    /// Once a frame, before it is drawn: the tiles ready uploaded, those in view asked for (every `MOVE_REFRESH_MS`
    /// while the camera moves, once it stops), those no longer needed let go. Whether tiles are still on their way
    pub fn update(&mut self, engine: &mut impl MapTarget, now: f64) -> bool {
        let mut arrived = false;

        while let Ok((tile, ready)) = self.done.try_recv() {
            if self.asked.remove(&tile).is_none() {
                continue;
            }
            if let Some(ready) = ready {
                self.install(engine, tile, &ready);
            }
            // A tile that could not be read counts as drawn: nothing to wait for over its ground
            self.drawn.insert(tile);
            arrived = true;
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
        let due = match self.updated {
            None => true,
            Some((last, at)) => last != key && now - at >= MOVE_REFRESH_MS,
        };

        if due {
            self.updated = Some((key, now));
            self.ask(engine);
        }
        if arrived || due {
            self.release(engine);
        }

        !self.asked.is_empty()
    }

    /// Whether tiles are on their way
    pub fn waiting(&self) -> bool {
        !self.asked.is_empty()
    }

    /// The tiles in view asked for: shown again if parked, else read; those asked for out of view dropped
    fn ask(&mut self, engine: &mut impl MapTarget) {
        self.in_view = engine.vector_tiles_in_view(0, OVERZOOM_LEVEL, f64::INFINITY, &self.in_view);

        let view: Vec<Tile> = tiles_of(&self.in_view).collect();

        self.asked.retain(|tile, dropped| {
            let keep = view.contains(tile);

            if !keep {
                dropped.store(true, Ordering::Relaxed);
            }

            keep
        });
        for tile in view {
            if self.drawn.contains(&tile) || self.asked.contains_key(&tile) {
                continue;
            }
            // No building in the source at that level: nothing to fetch
            if tile.0 < SOURCE_MIN_ZOOM {
                self.drawn.insert(tile);
                continue;
            }
            if self.parked.remove(&tile) && engine.restore_vector_tile(self.id, self.key(tile)) {
                self.drawn.insert(tile);
                continue;
            }

            let dropped = Arc::new(AtomicBool::new(false));

            if self
                .jobs
                .send(Job {
                    tile,
                    dropped: dropped.clone(),
                })
                .is_ok()
            {
                self.asked.insert(tile, dropped);
            }
        }
    }

    /// The tiles drawn out of view whose ground the view's tiles all cover now: parked
    fn release(&mut self, engine: &mut impl MapTarget) {
        let view: Vec<Tile> = tiles_of(&self.in_view).collect();
        let gone: Vec<Tile> = self
            .drawn
            .iter()
            .copied()
            .filter(|old| !view.contains(old))
            .filter(|&old| view.iter().filter(|&&t| nested(t, old)).all(|t| self.drawn.contains(t)))
            .collect();

        for tile in gone {
            self.drawn.remove(&tile);
            if let Some(&key) = self.keys.get(&tile) {
                engine.remove_vector_tile(self.id, key, true);
                self.parked.insert(tile);
            }
        }
    }

    /// A tile's key in the layer, the same each time it comes
    fn key(&mut self, tile: Tile) -> u32 {
        let next = self.keys.len() as u32;

        *self.keys.entry(tile).or_insert(next)
    }

    fn install(&mut self, engine: &mut impl MapTarget, tile: Tile, ready: &Ready) {
        let key = self.key(tile);
        let mesh = &ready.mesh;
        let fill_ranges: Vec<u32> = mesh
            .fill_ranges
            .iter()
            .flat_map(|&[(a, b), (c, d)]| [a, b, c, d])
            .collect();
        let line_ranges: Vec<u32> = mesh.line_ranges.iter().flat_map(|&(a, b)| [a, b]).collect();
        let block_ranges: Vec<u32> = mesh.block_ranges.iter().flat_map(|&(a, b)| [a, b]).collect();
        let fill_start = [0, ready.polygon_start.len().saturating_sub(1) as u32];
        let sublayer = vec![0u16; ready.styles.features.len()];
        let installed = engine.set_vector_tile_mesh(
            self.id,
            key,
            &ready.points,
            &ready.ring_start,
            &ready.polygon_start,
            &ready.feature,
            &fill_start,
            bytemuck::cast_slice(&mesh.vertices),
            &mesh.indices,
            &fill_ranges,
            mesh.prism,
            bytemuck::cast_slice(&mesh.pieces),
            &mesh.line_table,
            &line_ranges,
            bytemuck::cast_slice(&mesh.blocks),
            &mesh.block_indices,
            &block_ranges,
            &[mesh.min.x, mesh.min.y, mesh.max.x, mesh.max.y],
            &sublayer,
        );

        match installed {
            Ok(()) => engine.set_vector_tile_styles(self.id, key, &ready.styles),
            Err(error) => isard_wgpu::host::warn(&format!("buildings: tile {tile:?}: {error}")),
        }
    }
}

/// The tiles of the engine's flat list of z, x, y triples
fn tiles_of(list: &[u32]) -> impl Iterator<Item = Tile> + '_ {
    list.as_chunks::<3>().0.iter().map(|&[z, x, y]| (z as u8, x, y))
}

/// Whether tile `a` holds tile `b` or `b` holds `a`
fn nested((za, xa, ya): Tile, (zb, xb, yb): Tile) -> bool {
    let d = u32::from(za.abs_diff(zb));

    if za <= zb {
        xb >> d == xa && yb >> d == ya
    } else {
        xa >> d == xb && ya >> d == yb
    }
}

/// The URL template of the source's tiles, from its TileJSON (read once)
pub fn tile_template<'a>(http: &Shared, template: &'a OnceLock<Option<String>>) -> Option<&'a str> {
    template
        .get_or_init(|| {
            let (status, body) = http.get(TILEJSON)?;
            let json: serde_json::Value = serde_json::from_slice(&body).ok().filter(|_| status == 200)?;

            json["tiles"][0].as_str().map(str::to_owned)
        })
        .as_deref()
}

/// The style's `fill-extrusion` layers (read once): the buildings' sublayer
fn extrusion_layers<'a>(http: &Shared, style: &'a OnceLock<Option<Style>>) -> Option<&'a Style> {
    style
        .get_or_init(|| {
            let (status, body) = http.get(STYLE)?;
            let text = std::str::from_utf8(&body).ok().filter(|_| status == 200)?;
            // A style it cannot read: no buildings, said once
            let mut style = Style::parse(text)
                .inspect_err(|error| isard_wgpu::host::warn(&format!("buildings: {STYLE}: {error}")))
                .ok()?;

            style.layers.retain(|l| l.drawn == Some(Drawn::Extrusion));

            Some(style)
        })
        .as_ref()
}

/// A tile read from its source tile (that of the source's deepest level past it), its buildings styled, cut to it and
/// made ready for the GPU; None if it could not be fetched or read
fn cut_tile(http: &Shared, template: &str, style: &Style, (z, x, y): Tile) -> Option<Ready> {
    let d = u32::from(z.saturating_sub(SOURCE_MAX_ZOOM));
    let (sz, sx, sy) = (z - d as u8, x >> d, y >> d);
    let url = template
        .replace("{z}", &sz.to_string())
        .replace("{x}", &sx.to_string())
        .replace("{y}", &sy.to_string());
    let (status, body) = http.get(&url)?;

    if status != 200 {
        return None;
    }

    let layers = mvt::decode(&body, styles::source_layers(style)).ok()?;
    let at = TileAt {
        z,
        x,
        y,
        source_max_zoom: SOURCE_MAX_ZOOM,
        deepest: OVERZOOM_LEVEL,
        covered: &[],
    };
    let styled = styles::style_tile(style, &layers, at);
    let n = f64::from(1u32 << z);
    let corner = DVec2::new(f64::from(x), f64::from(y));
    let offset = (x - (sx << d), y - (sy << d));
    let mut points = Vec::new();
    let (mut ring_start, mut polygon_start, mut feature) = (Vec::new(), Vec::new(), Vec::new());
    let mut kept = TileStyles {
        features: Vec::new(),
        ..styled.styles.clone()
    };

    for (f, style) in styled.features.iter().zip(&styled.styles.features) {
        let Source::Feature { layer, feature: index } = f.source else {
            continue;
        };
        let layer = &layers[layer as usize];
        let extent = f64::from(layer.extent);
        let Some(source) = layer.features().nth(index as usize) else {
            continue;
        };
        let polygons = cut::polygons(source.geometry(), extent, d, offset);

        if polygons.is_empty() {
            continue;
        }

        let styled_index = kept.features.len() as u32;

        for polygon in polygons {
            polygon_start.push(ring_start.len() as u32);
            feature.push(styled_index);
            for ring in polygon {
                ring_start.push((points.len() / 2) as u32);
                points.extend(ring.iter().flat_map(|p| {
                    let m = (corner + *p / extent) / n;

                    [m.x, m.y]
                }));
            }
        }
        kept.features.push(*style);
    }
    ring_start.push((points.len() / 2) as u32);
    polygon_start.push(ring_start.len() as u32 - 1);

    let merc = vector_tiles::points(&points);
    let tile = [corner / n, (corner + 1.0) / n];
    let fills = TileFills {
        polygons: Polygons {
            points: &merc,
            ring_start: &ring_start,
            polygon_start: &polygon_start,
        },
        feature: &feature,
        start: &[0, polygon_start.len() as u32 - 1],
        raised: &[1],
        tile: Some(tile),
        roofs: Roofs::default(),
    };
    let lines = TileLines {
        lines: Polylines {
            points: &[],
            start: &[0],
            feature: &[],
        },
        start: &[0, 0],
    };
    let mesh = vector_tiles::tessellate(&fills, &lines, false);

    Some(Ready {
        points,
        ring_start,
        polygon_start,
        feature,
        mesh,
        styles: kept,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_nest_in_their_ancestors() {
        assert!(nested((14, 8000, 5000), (16, 32_001, 20_003)));
        assert!(nested((16, 32_001, 20_003), (14, 8000, 5000)));
        assert!(!nested((14, 8001, 5000), (16, 32_001, 20_003)));
        assert!(nested((15, 3, 4), (15, 3, 4)));
    }
}
