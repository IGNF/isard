//! The buildings of OpenFreeMap's vector tiles raised in 3D, as the SDK's `vectorTiles(…).vectors()` raises a style's
//! `fill-extrusion` layers (here Liberty's, its style loaded once as the page loads it, `maplibre_style::load`, and
//! evaluated as the browser's workers evaluate it:
//! `isard_layers::vector_tiles::styles`). The engine streams the layer's tiles (`setVectorTileLoading`, as the SDK's
//! layer: past the source's deepest level cut again down to level 18) and says after each frame which to load, cancel
//! or let go (`take_vector_tile_work`); threads fetch each one and prepare it in one call
//! (`isard_layers::vector_tiles::prepare`: read, styled, cut to the tile and made ready for the GPU), as the browser's
//! basemap workers do; the frame's thread only uploads it (`setVectorTileMesh`, `setVectorTileStyles`).

use super::network::{Shared, Wake};
use super::target::MapTarget;
use isard_layers::city::RoofMode;
use isard_layers::maplibre_style::load::{LoadedStyle, NoArchives, StyleInput, load_style};
use isard_layers::maplibre_style::{Drawn, Style};
use isard_layers::vector_tiles::download::download;
use isard_layers::vector_tiles::prepare::{PreparedTile, prepare};
use isard_layers::vector_tiles::source::key_tile;
use isard_layers::vector_tiles::styles::TileAt;
use isard_system::Priority;
use isard_system::native::{Thread, block_on};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};

/// OpenFreeMap's Liberty style, whose `fill-extrusion` layers are drawn
const STYLE: &str = "https://tiles.openfreemap.org/styles/liberty";
/// The deepest level the tiles are cut at past the source's (the SDK's `OVERZOOM_LEVEL`)
const OVERZOOM_LEVEL: u8 = 18;
/// Liberty's `building-3d`'s first zoom
const MIN_ZOOM: f64 = 14.0;
/// The source's first level with buildings (OpenMapTiles' schema): the tiles above it are not fetched
const SOURCE_MIN_ZOOM: u8 = 13;
/// The last zoom a tile of the deepest level is drawn at
const LAST_ZOOM: f64 = 24.0;
/// Tiles read and cut at the same time
const THREADS: usize = 4;

/// A tile: level, column, row
type Tile = (u8, u32, u32);

/// The style, loaded once by the first thread that needs it as the page loads it (`maplibre_style::load`: its
/// source's tiles and deepest level from its TileJSON); None if it could not be
pub type SharedStyle = Arc<OnceLock<Option<LoadedStyle>>>;
/// The style's `fill-extrusion` layers, read once by the first thread that needs them
type Extrusions = Arc<OnceLock<Option<Style>>>;

/// A tile read: prepared, with its source tile (level, column, row) and that tile's bytes, which the picking reads a
/// feature's properties from
struct ReadTile {
    prepared: PreparedTile,
    source_tile: [u32; 3],
    source: Box<[u8]>,
}

/// A tile asked of the threads, by its key in the layer (the engine's)
struct Job {
    key: u32,
    tile: Tile,
    /// Cancelled since: not read if not yet
    cancelled: Arc<AtomicBool>,
}

/// The layer: its tiles asked of the threads
pub struct Buildings {
    id: u32,
    /// The tiles on the threads, by key, each with its flag of cancellation
    asked: HashMap<u32, Arc<AtomicBool>>,
    jobs: Sender<Job>,
    /// The tiles read, each with the flag of its job: a cancelled job's tile is not taken for a later request
    done: Receiver<(u32, Arc<AtomicBool>, Result<ReadTile, ()>)>,
}

impl Buildings {
    /// The layer on `engine`, its tiles fetched through `http`, `wake` called once each one is ready
    pub fn new(
        engine: &mut impl MapTarget,
        http: &Arc<Shared>,
        style: &SharedStyle,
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
        engine.set_vector_tile_loading(id, SOURCE_MIN_ZOOM, OVERZOOM_LEVEL, f64::INFINITY);
        for n in 0..THREADS {
            let (queue, finished, wake) = (queue.clone(), finished.clone(), wake.clone());
            let (http, style, extrusions) = (http.clone(), style.clone(), extrusions.clone());

            std::thread::Builder::new()
                .name(format!("isard buildings {n}"))
                .spawn(move || {
                    while let Ok(job) = queue.lock().map_err(|_| ()).and_then(|q| q.recv().map_err(|_| ())) {
                        if job.cancelled.load(Ordering::Relaxed) {
                            continue;
                        }

                        let ready = loaded_style(&http, &style)
                            .and_then(|loaded| Some((loaded, extrusion_layers(loaded, &extrusions)?)))
                            .ok_or(())
                            .and_then(|(loaded, layers)| prepare_tile(&http, loaded, layers, job.tile));

                        if finished.send((job.key, job.cancelled, ready)).is_err() {
                            return;
                        }
                        wake();
                    }
                })
                .map_err(|e| e.to_string())?;
        }

        Ok(Self {
            id,
            asked: HashMap::new(),
            jobs,
            done,
        })
    }

    /// Once a frame, before it is drawn: the tiles ready uploaded (or said failed), then what the engine's streaming
    /// asked since the last frame done: tiles read, cancelled. Whether tiles are still on their way
    pub fn update(&mut self, engine: &mut impl MapTarget) -> bool {
        while let Ok((key, cancelled, ready)) = self.done.try_recv() {
            // Only the job the engine waits for under this key (not one cancelled, the key asked again since)
            if !self.asked.get(&key).is_some_and(|asked| Arc::ptr_eq(asked, &cancelled)) {
                continue;
            }
            self.asked.remove(&key);
            match ready {
                Ok(ready) => self.install(engine, key, ready),
                Err(()) => engine.vector_tile_failed(self.id, key),
            }
        }

        let work = engine.take_vector_tile_work(self.id);

        for key in work.cancel {
            if let Some(cancelled) = self.asked.remove(&key) {
                cancelled.store(true, Ordering::Relaxed);
            }
        }
        for load in work.load {
            let cancelled = Arc::new(AtomicBool::new(false));
            let job = Job {
                key: load.node,
                tile: key_tile(load.key),
                cancelled: cancelled.clone(),
            };

            if self.jobs.send(job).is_ok() {
                self.asked.insert(load.node, cancelled);
            } else {
                engine.vector_tile_failed(self.id, load.node);
            }
        }

        !self.asked.is_empty()
    }

    /// Whether tiles are on their way
    pub fn waiting(&self) -> bool {
        !self.asked.is_empty()
    }

    fn install(&mut self, engine: &mut impl MapTarget, key: u32, read: ReadTile) {
        let ready = &read.prepared;
        let (fills, mesh) = (&ready.cut.fills, &ready.mesh);
        let fill_ranges: Vec<u32> = mesh
            .fill_ranges
            .iter()
            .flat_map(|&[(a, b), (c, d)]| [a, b, c, d])
            .collect();
        let line_ranges: Vec<u32> = mesh.line_ranges.iter().flat_map(|&(a, b)| [a, b]).collect();
        let block_ranges: Vec<u32> = mesh.block_ranges.iter().flat_map(|&(a, b)| [a, b]).collect();
        let installed = engine.set_vector_tile_mesh(
            self.id,
            key,
            &fills.points,
            &fills.ring_start,
            &fills.polygon_start,
            &fills.feature,
            &fills.fill_start,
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
            &ready.cut.sublayer,
        );

        match installed {
            Ok(true) => {
                engine.set_vector_tile_styles(self.id, key, &ready.styled.styles);

                // The source tile's bytes given once, kept for the tiles cut from it (as the page's)
                let source = (!engine.has_vector_tile_source(self.id, read.source_tile)).then_some(read.source);

                // False only for a tile let go meanwhile: nothing to pick in it then
                engine.set_vector_tile_features(
                    (self.id, key),
                    (read.source_tile, source),
                    ready.layer_names.clone(),
                    &ready.styled.sources(),
                );
            }
            // Cancelled meanwhile
            Ok(false) => {}
            Err(error) => {
                isard_wgpu::host::warn(&format!("buildings: tile {key}: {error}"));
                engine.vector_tile_failed(self.id, key);
            }
        }
    }
}

/// The style loaded (once), its failure said once
pub fn loaded_style<'a>(http: &Shared, style: &'a OnceLock<Option<LoadedStyle>>) -> Option<&'a LoadedStyle> {
    style
        .get_or_init(|| {
            block_on(load_style(http, &NoArchives, StyleInput::Url(STYLE)))
                .inspect_err(|error| isard_wgpu::host::warn(&format!("buildings: {STYLE}: {error}")))
                .ok()
        })
        .as_ref()
}

/// The style's `fill-extrusion` layers (compiled once): the buildings' sublayer
fn extrusion_layers<'a>(loaded: &LoadedStyle, style: &'a OnceLock<Option<Style>>) -> Option<&'a Style> {
    style
        .get_or_init(|| {
            // A style it cannot read: no buildings, said once
            let mut style = Style::from_json(&loaded.style)
                .inspect_err(|error| isard_wgpu::host::warn(&format!("buildings: {STYLE}: {error}")))
                .ok()?;

            style.layers.retain(|l| l.drawn == Some(Drawn::Extrusion));

            Some(style)
        })
        .as_ref()
}

/// A tile prepared from its source tile (that of the source's deepest level past it): its buildings styled, cut to it
/// and made ready for the GPU, none where the source has no tile; an error if it could not be downloaded
/// (`vector_tiles::download`, as the workers do) or read: the engine asks for it again later
fn prepare_tile(http: &Shared, loaded: &LoadedStyle, style: &Style, (z, x, y): Tile) -> Result<ReadTile, ()> {
    let d = z.saturating_sub(loaded.max_zoom);
    let source_tile = [u32::from(z - d), x >> d, y >> d];
    let [sz, sx, sy] = source_tile;
    let url = loaded
        .tiles
        .replace("{z}", &sz.to_string())
        .replace("{x}", &sx.to_string())
        .replace("{y}", &sy.to_string());
    let body = block_on(download(http, &Thread, &url, Priority::Auto))
        .map_err(|_| ())?
        .unwrap_or_default();
    let at = TileAt {
        z,
        x,
        y,
        source_max_zoom: loaded.max_zoom,
        deepest: OVERZOOM_LEVEL,
        covered: &[],
    };

    let prepared = prepare(style, &body, at, RoofMode::Data, false).map_err(|_| ())?;

    Ok(ReadTile {
        prepared,
        source_tile,
        source: body.into(),
    })
}
