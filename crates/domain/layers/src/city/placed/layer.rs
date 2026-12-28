//! The layer of the things placed in a vector basemap's tiles around the view (trees, street lamps, street furniture).
//! It follows the camera: the tiles of the source's deepest level around the view, a task each (`run`, on the page's
//! workers or the application's threads, through the `Tasks` port), and from what they placed the instances of
//! each of its model layers: all of them near the ground under the camera, past it fewer and fewer by rank (a
//! simplified model there when the kind has one), at most so many.

use super::{Placed, furniture, lamps, trees};
use crate::city::models::Instance;
use crate::maplibre_style::Style;
use crate::maplibre_style::json::Json;
use crate::mvt::TileLayer;
use glam::DVec2;
use isard_geodesy::crs::{mercator, wrap_degrees};
use isard_graphic_engine::renderer::view::FOV;
use isard_graphic_engine::streaming::retry_pause;
use isard_map::camera::Camera;
use isard_map::camera::tiles::{TileId, tile_key};
use isard_system::{HostedTasks, Output, Priority, Task, Tasks, next_task_id};
use std::collections::HashMap;

/// While the camera moves, the instances chosen again once it has gone this share of the near radius (or turned or
/// zoomed as much): going through the tiles' things at every frame of a drag would hold the frame
const CHOOSE_AGAIN_SHARE: f64 = 0.05;

/// What is placed in a tile, and how
#[derive(Clone, Debug, PartialEq)]
pub enum Placing {
    /// Trees over the polygons of the style's layers, `spacing[s]` metres apart on its layer `s` (0: none), at most
    /// about `max` in a tile (`trees::trees`)
    Trees {
        /// Metres between trees, per style layer
        spacing: Vec<f64>,
        /// Trees in a tile at most, about
        max: u32,
    },
    /// Street lamps along the lines of the style's layers, `spacing` metres apart, at most `max` in a tile
    /// (`lamps::lamps`)
    Lamps {
        /// Metres between lamps along a street
        spacing: f64,
        /// Lamps in a tile at most
        max: u32,
    },
    /// The street furniture of OpenMapTiles' layers (`furniture::LAYERS`), at most `max` in a tile
    /// (`furniture::furniture`)
    Furniture {
        /// Pieces in a tile at most
        max: u32,
    },
}

/// A task of the layer: what to place in which tile. Its bytes (`to_bytes`): what (0 trees, 1 lamps, 2 furniture), the
/// tile's level, column and row, the most in a tile, then the spacings (a number of them and each, little-endian)
#[derive(Clone, Debug, PartialEq)]
pub struct PlacingTask {
    /// What is placed
    pub placing: Placing,
    /// The tile it is placed in
    pub tile: TileId,
}

impl PlacingTask {
    /// The task as its host hands it over
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let (what, max, spacing): (u8, u32, &[f64]) = match &self.placing {
            Placing::Trees { spacing, max } => (0, *max, spacing),
            Placing::Lamps { spacing, max } => (1, *max, std::slice::from_ref(spacing)),
            Placing::Furniture { max } => (2, *max, &[]),
        };
        let mut bytes = vec![what, self.tile.z];

        for number in [self.tile.x, self.tile.y, max, spacing.len() as u32] {
            bytes.extend(number.to_le_bytes());
        }
        for metres in spacing {
            bytes.extend(metres.to_le_bytes());
        }
        bytes
    }

    /// The task its bytes (`to_bytes`) hand over
    ///
    /// # Errors
    ///
    /// The bytes are not a task's
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let malformed = || "not a placing task".to_owned();
        let (&[what, z], rest) = bytes.split_first_chunk::<2>().ok_or_else(malformed)?;
        let (words, rest) = rest.split_first_chunk::<16>().ok_or_else(malformed)?;
        let [x, y, max, count] = std::array::from_fn(|i| {
            u32::from_le_bytes([words[4 * i], words[4 * i + 1], words[4 * i + 2], words[4 * i + 3]])
        });
        let (spacing, []) = rest.as_chunks::<8>() else {
            return Err(malformed());
        };
        let spacing: Vec<f64> = spacing.iter().map(|b| f64::from_le_bytes(*b)).collect();

        if spacing.len() != count as usize {
            return Err(malformed());
        }
        let placing = match (what, spacing.as_slice()) {
            (0, _) => Placing::Trees { spacing, max },
            (1, &[spacing]) => Placing::Lamps { spacing, max },
            (2, []) => Placing::Furniture { max },
            _ => return Err(malformed()),
        };

        Ok(Self {
            placing,
            tile: TileId::new(z, x, y),
        })
    }

    /// The source layers of a tile it reads: the style's (`None`), or the furniture's own
    #[must_use]
    pub fn source_layers(&self) -> Option<&'static [&'static str]> {
        matches!(self.placing, Placing::Furniture { .. }).then_some(&furniture::LAYERS[..])
    }
}

/// What a task places in its tile, read in `layers` (its source layers: `PlacingTask::source_layers`), the trees and
/// lamps over the features of `style`
///
/// # Errors
///
/// Trees or lamps without a style
pub fn run(task: &PlacingTask, layers: &[TileLayer], style: Option<&Style>) -> Result<Vec<Placed>, String> {
    let style = || style.ok_or_else(|| "trees and lamps are placed on a style's layers".to_owned());

    Ok(match &task.placing {
        Placing::Trees { spacing, max } => trees::trees(layers, style()?, task.tile, spacing, *max as usize),
        Placing::Lamps { spacing, max } => lamps::lamps(layers, style()?, task.tile, *spacing, *max as usize),
        Placing::Furniture { max } => furniture::furniture(layers, task.tile, *max as usize),
    })
}

/// The numbers of a thing placed in a task's output: longitude, latitude, scale, heading, rank, kind
const NUMBERS: usize = 6;

/// Things placed as a task's output (`Output`'s words: each number's bits)
#[must_use]
pub fn to_words(placed: &[Placed]) -> Box<[u64]> {
    placed
        .iter()
        .flat_map(|p| [p.lon, p.lat, p.scale, p.heading, p.rank, f64::from(p.kind)])
        .map(f64::to_bits)
        .collect()
}

/// The things a task's output holds (`to_words`)
#[must_use]
pub fn from_words(words: &[u64]) -> Vec<Placed> {
    words
        .as_chunks::<NUMBERS>()
        .0
        .iter()
        .map(|w| {
            let [lon, lat, scale, heading, rank, kind] = w.map(f64::from_bits);

            Placed {
                lon,
                lat,
                scale,
                heading,
                rank,
                kind: kind as u8,
            }
        })
        .collect()
}

/// Past the near radius, the kinds' simplified models
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Far {
    /// How much more densely they are drawn than the full models would be (a thing twice as far kept as often)
    pub density: f64,
    /// They are drawn at most this many times `max_instances`
    pub instances: f64,
}

/// How a layer places its things and chooses those drawn
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedOptions {
    /// What is placed in each tile
    pub placing: Placing,
    /// The full models, one per kind; a kind past them drawn with the first
    pub models: usize,
    /// The simplified models far away (as many as `models`); none: every thing in full
    pub far: Option<Far>,
    /// Metres around the ground under the camera where every thing is drawn, at zoom `near_zoom` (twice as far a zoom
    /// level out)
    pub near_metres: f64,
    /// The zoom `near_metres` is at
    pub near_zoom: f64,
    /// Nothing below this zoom
    pub min_zoom: f64,
    /// The tiles around the view at most
    pub max_tiles: usize,
    /// Things drawn at most, all kinds together (and `far.instances` times as many simplified)
    pub max_instances: f64,
    /// The level of the tiles things are placed in: the source's deepest
    pub level: u8,
}

/// What a kind of things is placed with when the page (`VectorTiles.trees`, `lamps`, `furniture`) or the application
/// does not say: the one place these numbers are written
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedDefaults {
    /// Metres around the ground under the camera where every thing is drawn, at zoom `near_zoom`
    pub near_metres: f64,
    /// The zoom `near_metres` is at
    pub near_zoom: f64,
    /// Nothing below this zoom
    pub min_zoom: f64,
    /// The tiles around the view at most
    pub max_tiles: usize,
    /// Things in a tile at most
    pub max_per_tile: u32,
    /// Things drawn at most
    pub max_instances: f64,
    /// The simplified models far away, for the built-in models that have them
    pub far: Option<Far>,
}

impl PlacedDefaults {
    /// Trees: every one in full within 350 m at zoom 16; past them simplified, kept four times as densely as the full
    /// ones would be (four times fewer triangles each: a tree twice as far kept as often), three times as many drawn at
    /// most; from the streets' zoom (15) on
    pub const TREES: Self = Self {
        near_metres: 350.0,
        near_zoom: 16.0,
        min_zoom: 15.0,
        max_tiles: 9,
        max_per_tile: 30_000,
        max_instances: 25_000.0,
        far: Some(Far {
            density: 4.0,
            instances: 3.0,
        }),
    };

    /// Street lamps: every one within 250 m at zoom 17, past them fewer and fewer; from zoom 16 on
    pub const LAMPS: Self = Self {
        near_metres: 250.0,
        near_zoom: 17.0,
        min_zoom: 16.0,
        max_tiles: 9,
        max_per_tile: 20_000,
        max_instances: 15_000.0,
        far: None,
    };

    /// Street furniture: every piece within 160 m at zoom 17; from zoom 16.5 on
    pub const FURNITURE: Self = Self {
        near_metres: 160.0,
        near_zoom: 17.0,
        min_zoom: 16.5,
        max_tiles: 9,
        max_per_tile: 20_000,
        max_instances: 12_000.0,
        far: None,
    };
}

/// Metres between two street lamps along a street by default (every other one on its other side)
pub const LAMP_SPACING: f64 = 30.0;

impl PlacedOptions {
    /// The options as the page writes them, a JSON object: `trees` (`{ spacing: [..], max }`), `lamps`
    /// (`{ spacing, max }`) or `furniture` (`{ max }`), `models`, `level`; and, each left out for the kind's
    /// `PlacedDefaults`: `far` (`{ density, instances }`, or `false` for none), `near` (`[metres, zoom]`), `minZoom`,
    /// `maxTiles`, `maxInstances`, the kind's `max` and the lamps' `spacing`
    ///
    /// # Errors
    ///
    /// Not such an object
    pub fn parse(text: &str) -> Result<Self, String> {
        let json = Json::parse(text).map_err(|e| format!("the placed things' options are not JSON (byte {})", e.at))?;
        let number = |of: &Json, key: &str| {
            of.get(key)
                .and_then(Json::as_f64)
                .ok_or_else(|| format!("the placed things' options have no number {key}"))
        };
        let given = |of: &Json, key: &str, default: f64| of.get(key).and_then(Json::as_f64).unwrap_or(default);
        let (placing, defaults) = match (json.get("trees"), json.get("lamps"), json.get("furniture")) {
            (Some(trees), None, None) => {
                let spacing = trees
                    .get("spacing")
                    .and_then(Json::as_array)
                    .ok_or("the trees' options have no spacing per style layer")?
                    .iter()
                    .map(|s| s.as_f64().unwrap_or(0.0))
                    .collect();
                let max = given(trees, "max", f64::from(PlacedDefaults::TREES.max_per_tile)) as u32;

                (Placing::Trees { spacing, max }, PlacedDefaults::TREES)
            }
            (None, Some(lamps), None) => {
                let spacing = given(lamps, "spacing", LAMP_SPACING);
                let max = given(lamps, "max", f64::from(PlacedDefaults::LAMPS.max_per_tile)) as u32;

                (Placing::Lamps { spacing, max }, PlacedDefaults::LAMPS)
            }
            (None, None, Some(furniture)) => {
                let max = given(furniture, "max", f64::from(PlacedDefaults::FURNITURE.max_per_tile)) as u32;

                (Placing::Furniture { max }, PlacedDefaults::FURNITURE)
            }
            _ => return Err("the placed things are trees, lamps or furniture".to_owned()),
        };
        let (near_metres, near_zoom) = match json.get("near").and_then(Json::as_array) {
            Some(near) => {
                let near: Vec<Option<f64>> = near.iter().map(Json::as_f64).collect();
                let &[Some(metres), Some(zoom)] = near.as_slice() else {
                    return Err("the placed things' near is not [metres, zoom]".to_owned());
                };

                (metres, zoom)
            }
            None => (defaults.near_metres, defaults.near_zoom),
        };
        let far = match json.get("far") {
            None => defaults.far,
            Some(Json::Bool(false)) => None,
            Some(far) => Some(Far {
                density: number(far, "density")?,
                instances: number(far, "instances")?,
            }),
        };

        Ok(Self {
            placing,
            models: number(&json, "models")?.max(1.0) as usize,
            far,
            near_metres,
            near_zoom,
            min_zoom: given(&json, "minZoom", defaults.min_zoom),
            max_tiles: given(&json, "maxTiles", defaults.max_tiles as f64) as usize,
            max_instances: given(&json, "maxInstances", defaults.max_instances),
            level: number(&json, "level")? as u8,
        })
    }

    /// Metres around the ground under the camera where every thing is drawn, at `zoom`
    fn near_radius(&self, zoom: f64) -> f64 {
        self.near_metres * (self.near_zoom - zoom).exp2()
    }

    /// The model layers: the full models, then the simplified ones
    #[must_use]
    pub fn model_layers(&self) -> usize {
        self.models * if self.far.is_some() { 2 } else { 1 }
    }
}

/// A tile of the layer: its task, and what it placed once arrived
struct PlacedTile {
    task: u32,
    found: Option<Vec<Placed>>,
    /// Its failures in a row
    failures: u32,
    /// When it is asked for again after a failure (ms)
    retry_at: Option<f64>,
}

/// The layer of things placed around the view
pub struct PlacedLayer {
    options: PlacedOptions,
    tasks: HostedTasks,
    tiles: HashMap<TileId, PlacedTile>,
    /// The view the instances were last chosen for: center (metres east and north), zoom, bearing, pitch
    chosen_for: Option<[f64; 5]>,
}

impl PlacedLayer {
    /// A layer placing its things as `options` says, its tasks run by `host`
    #[must_use]
    pub fn new(options: PlacedOptions, host: Box<dyn Tasks>) -> Self {
        let mut tasks = HostedTasks::default();

        tasks.set_host(host);
        Self {
            options,
            tasks,
            tiles: HashMap::new(),
            chosen_for: None,
        }
    }

    /// Whether task `id` is one of its tiles'
    #[must_use]
    pub fn has_task(&self, id: u32) -> bool {
        self.tiles.values().any(|t| t.task == id)
    }

    /// Task `id` gave `output` (on the web, the page's call): taken in by the next frame
    pub fn arrived(&mut self, id: u32, output: Output) {
        self.tasks.arrived(id, output);
    }

    /// Its tiles' tasks no longer wanted: it is removed
    pub fn cancel_all(&mut self) {
        for tile in self.tiles.drain().map(|(_, t)| t) {
            self.tasks.cancel(tile.task);
        }
    }

    /// The frame's part of the layer at `camera`, whose view covers `bounds` (`[west, south, east, north]`, degrees):
    /// the tiles around the view asked for, those out of it let go, what
    /// arrived taken in; the instances of each model layer (`PlacedOptions::model_layers`) when chosen again (a tile
    /// arrived or left, the camera gone far enough). A tile that failed is told to `warn` at its first failure and asked
    /// for again after a pause, as the streamed layers' tiles are (`retry_pause`, from `now`, ms)
    pub fn frame(
        &mut self,
        camera: &Camera,
        bounds: [f64; 4],
        (now, warn): (f64, &dyn Fn(&str)),
    ) -> Option<Vec<Vec<Instance>>> {
        let wanted = if camera.zoom < self.options.min_zoom {
            Vec::new()
        } else {
            tiles_around(camera, self.options.level, self.options.max_tiles, bounds)
        };
        let before = self.tiles.len();

        self.tiles.retain(|tile, placed| {
            let keep = wanted.contains(tile);

            if !keep {
                self.tasks.cancel(placed.task);
            }
            keep
        });
        let mut changed = self.tiles.len() != before;

        for (index, &tile) in wanted.iter().enumerate() {
            let failures = match self.tiles.get(&tile) {
                Some(PlacedTile {
                    failures,
                    retry_at: Some(at),
                    ..
                }) if *at <= now => *failures,
                Some(_) => continue,
                None => 0,
            };
            let id = next_task_id();
            let task = PlacingTask {
                placing: self.options.placing.clone(),
                tile,
            };
            let started = self.tasks.start(Task {
                id,
                input: task.to_bytes().into(),
                // Its tile's tasks on the worker that keeps the tile
                affinity: Some(tile_key(tile.z, tile.x, tile.y)),
                priority: if index < 4 { Priority::High } else { Priority::Low },
            });

            if started.is_ok() {
                self.tiles.insert(
                    tile,
                    PlacedTile {
                        task: id,
                        found: None,
                        failures,
                        retry_at: None,
                    },
                );
            }
        }
        for (tile, placed) in self.tiles.iter_mut().filter(|(_, t)| t.found.is_none()) {
            match self.tasks.take(placed.task) {
                Some(Ok(words)) => placed.found = Some(from_words(&words)),
                // Nothing in it until it is asked for again
                Some(Err(error)) => {
                    if placed.failures == 0 {
                        warn(&format!(
                            "The things placed in tile {}/{}/{}: {error}",
                            tile.z, tile.x, tile.y
                        ));
                    }
                    placed.found = Some(Vec::new());
                    placed.retry_at = Some(now + retry_pause(placed.failures));
                    placed.failures += 1;
                }
                None => continue,
            }
            changed = true;
        }

        let view = view_of(camera);

        if !changed && self.chosen_for.is_some_and(|chosen| !self.moved_enough(chosen, view)) {
            return None;
        }
        self.chosen_for = Some(view);

        Some(self.choose(camera))
    }

    /// When the first of its failed tiles is asked for again (ms): a frame is wanted then
    #[must_use]
    pub fn retry_at(&self) -> Option<f64> {
        self.tiles.values().filter_map(|tile| tile.retry_at).reduce(f64::min)
    }

    /// Whether the camera went far enough from view `chosen` to choose the instances again: a share of the near radius,
    /// or turned or zoomed as much
    fn moved_enough(&self, chosen: [f64; 5], [x, y, zoom, bearing, pitch]: [f64; 5]) -> bool {
        (x - chosen[0]).hypot(y - chosen[1]) >= CHOOSE_AGAIN_SHARE * self.options.near_radius(zoom)
            || (zoom - chosen[2]).abs() >= CHOOSE_AGAIN_SHARE
            || (bearing - chosen[3]).abs() >= 45.0 * CHOOSE_AGAIN_SHARE
            || (pitch - chosen[4]).abs() >= 45.0 * CHOOSE_AGAIN_SHARE
    }

    /// The instances drawn, per model layer: all of them near the ground under the camera; past it those of a rank
    /// under `density` × (near / distance)², simplified; at most `max_instances` near, `far.instances` times as many
    /// past (beyond, the rank kept lowered in proportion: no sort)
    fn choose(&self, camera: &Camera) -> Vec<Vec<Instance>> {
        let options = &self.options;
        let [lon, lat] = isard_geodesy::crs::lon_lat(camera.center).to_array();
        let cos = lat.to_radians().cos();
        let degree = metres_per_degree(camera);
        let (east, north, back) = ground_under_camera(camera, lat);
        let near = options.near_radius(camera.zoom) + back;
        let density = options.far.map_or(1.0, |f| f.density);
        // Each thing that may be drawn: in full or simplified, and its score (the lowest kept first)
        let candidates = self
            .tiles
            .values()
            .filter_map(|t| t.found.as_deref())
            .flatten()
            .filter_map(|p| {
                let dx = wrap_degrees(p.lon - lon) * degree * cos - east;
                let dy = (p.lat - lat) * degree - north;
                let distance = (dx * dx + dy * dy) / (near * near);

                if distance <= 1.0 {
                    Some((p, true, p.rank))
                } else {
                    let score = p.rank * (distance / density);

                    (score < 1.0).then_some((p, options.far.is_none(), score))
                }
            });
        let (full, far) = candidates.clone().fold(
            (0usize, 0usize),
            |(f, n), (_, full, _)| if full { (f + 1, n) } else { (f, n + 1) },
        );
        let far_instances = options.far.map_or(1.0, |f| f.instances);
        let limits = [
            (options.max_instances / full.max(1) as f64).min(1.0),
            (options.max_instances * far_instances / far.max(1) as f64).min(1.0),
        ];
        let mut layers = vec![Vec::new(); options.model_layers()];

        for (p, full, score) in candidates {
            if score >= limits[usize::from(!full)] {
                continue;
            }
            let kind = usize::from(p.kind);
            let layer = if full { 0 } else { options.models } + if kind < options.models { kind } else { 0 };

            if let Some(instances) = layers.get_mut(layer) {
                instances.push(Instance {
                    lon: p.lon,
                    lat: p.lat,
                    altitude: 0.0,
                    heading: p.heading,
                    pitch: 0.0,
                    roll: 0.0,
                    scale: p.scale,
                });
            }
        }
        layers
    }
}

/// Metres in a degree of latitude on the camera's body
fn metres_per_degree(camera: &Camera) -> f64 {
    camera.body.circumference() / 360.0
}

/// The camera's center (metres east and north), zoom, bearing and pitch
fn view_of(camera: &Camera) -> [f64; 5] {
    let [lon, lat] = isard_geodesy::crs::lon_lat(camera.center).to_array();

    [
        lon * metres_per_degree(camera) * lat.to_radians().cos(),
        lat * metres_per_degree(camera),
        camera.zoom,
        camera.bearing,
        camera.pitch,
    ]
}

/// The ground under the camera at latitude `lat`: east and north metres from the view's center, and its distance from
/// it (the camera stands behind the center of a tilted view). The camera's own scale at the center (512 pixels a
/// tile), not the ground's under it: the things chosen the same before and after the relief there has come
fn ground_under_camera(camera: &Camera, lat: f64) -> (f64, f64, f64) {
    let metres_per_pixel = camera.body.circumference() * lat.to_radians().cos() / (512.0 * camera.zoom.exp2());
    let back = (0.5 * camera.height / (FOV / 2.0).tan()) * camera.pitch.to_radians().sin() * metres_per_pixel;
    let bearing = camera.bearing.to_radians();

    (-back * bearing.sin(), -back * bearing.cos(), back)
}

/// The tiles of level `z` around the camera's center in the view's `bounds` (`[west, south, east, north]`, degrees),
/// the nearest first, at most `max_tiles`, each once (at a low level the square around it can go round the whole
/// world, its columns then not cut to the bounds)
#[must_use]
pub fn tiles_around(camera: &Camera, z: u8, max_tiles: usize, [west, south, east, north]: [f64; 4]) -> Vec<TileId> {
    let n = f64::from(z).exp2();
    let center: DVec2 = camera.center * n;
    let reach = (max_tiles as f64).sqrt().ceil() as i64 + 2;
    let (cx, cy) = (center.x.floor() as i64, center.y.floor() as i64);
    let column = |lon: f64| (mercator(lon, 0.0).x * n).floor() as i64;
    let row = |lat: f64| (mercator(0.0, lat).y * n).floor() as i64;
    let (left, right) = (cx - reach, cx + reach);
    let across = left < 0 || right > n as i64 - 1;
    let columns = if across {
        left..=right
    } else {
        left.max(column(west))..=right.min(column(east))
    };
    let rows = (cy - reach).max(0).max(row(north))..=(cy + reach).min(n as i64 - 1).min(row(south));
    let mut wanted: Vec<(i64, i64)> = rows.flat_map(|y| columns.clone().map(move |x| (x, y))).collect();

    wanted.sort_by(|a, b| {
        let distance = |(x, y): (i64, i64)| (x as f64 + 0.5 - center.x).hypot(y as f64 + 0.5 - center.y);

        distance(*a).total_cmp(&distance(*b))
    });
    let mut tiles: Vec<TileId> = Vec::new();

    for (x, y) in wanted {
        let tile = TileId::new(z, x.rem_euclid(n as i64) as u32, y as u32);

        if tiles.len() == max_tiles {
            break;
        }
        if !tiles.contains(&tile) {
            tiles.push(tile);
        }
    }
    tiles
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_map::camera::METRES_PER_DEGREE;

    #[test]
    fn a_task_reads_back_as_written() {
        for placing in [
            Placing::Trees {
                spacing: vec![9.0, 25.0],
                max: 30_000,
            },
            Placing::Lamps {
                spacing: 30.0,
                max: 20_000,
            },
            Placing::Furniture { max: 12 },
        ] {
            let task = PlacingTask {
                placing,
                tile: TileId::new(14, 8298, 5636),
            };

            assert_eq!(PlacingTask::from_bytes(&task.to_bytes()), Ok(task));
        }
        assert!(PlacingTask::from_bytes(&[1, 2, 3]).is_err());
    }

    #[test]
    fn options_read_from_the_page_json() {
        let options = PlacedOptions::parse(
            r#"{"trees":{"spacing":[9,25],"max":30000},"models":2,"far":{"density":4,"instances":3},
            "near":[350,16],"minZoom":16,"maxTiles":9,"maxInstances":25000,"level":14}"#,
        )
        .unwrap();

        assert_eq!(options.model_layers(), 4);
        assert_eq!(options.near_radius(15.0), 700.0);
        assert!(PlacedOptions::parse(r#"{"lamps":{"max":1},"models":1}"#).is_err());
    }

    #[test]
    fn options_left_out_are_the_kinds_defaults() {
        let lamps = PlacedOptions::parse(r#"{"lamps":{},"models":1,"level":14}"#).unwrap();
        let trees = PlacedOptions::parse(r#"{"trees":{"spacing":[9]},"far":false,"models":1,"level":14}"#).unwrap();

        assert_eq!(
            lamps.placing,
            Placing::Lamps {
                spacing: LAMP_SPACING,
                max: PlacedDefaults::LAMPS.max_per_tile
            }
        );
        assert_eq!(lamps.min_zoom, PlacedDefaults::LAMPS.min_zoom);
        assert_eq!(
            PlacedOptions::parse(r#"{"trees":{"spacing":[9]},"models":2,"level":14}"#)
                .unwrap()
                .far,
            PlacedDefaults::TREES.far
        );
        assert_eq!(trees.far, None);
    }

    /// The bounds of a view of the whole world
    const WORLD: [f64; 4] = [-180.0, -85.0, 180.0, 85.0];

    #[test]
    fn the_tiles_around_the_center_come_nearest_first_each_once() {
        let mut camera = Camera::new(0.0, 0.0, 14.0);

        camera.center = DVec2::new((8298.0 + 0.5) / 16384.0, (5636.0 + 0.5) / 16384.0);
        let tiles = tiles_around(&camera, 14, 9, WORLD);

        assert_eq!(tiles.len(), 9);
        assert_eq!(tiles[0], TileId::new(14, 8298, 5636));
        assert_eq!(
            tiles_around(&camera, 1, 9, WORLD).len(),
            4,
            "the world at level 1 has four tiles"
        );
    }

    #[test]
    fn near_things_are_all_drawn_far_ones_simplified_by_rank() {
        let options = PlacedOptions::parse(
            r#"{"furniture":{"max":100},"models":2,"far":{"density":1,"instances":1},
            "near":[100,16],"minZoom":0,"maxTiles":1,"maxInstances":1000,"level":16}"#,
        )
        .unwrap();
        let mut camera = Camera::new(0.0, 0.0, 16.0);

        camera.pitch = 0.0;
        let placed = |lon: f64, rank: f64, kind: u8| Placed {
            lon,
            lat: 0.0,
            scale: 1.0,
            heading: 0.0,
            rank,
            kind,
        };
        let mut layer = PlacedLayer::new(options, Box::new(Nowhere));

        layer.tiles.insert(
            TileId::new(16, 0, 0),
            PlacedTile {
                task: 1,
                found: Some(vec![
                    placed(0.0, 0.9, 1),
                    // 200 metres away: twice the radius, kept below a rank of a quarter
                    placed(200.0 / Body::EARTH.metres_per_degree(), 0.2, 0),
                    placed(200.0 / Body::EARTH.metres_per_degree(), 0.3, 0),
                ]),
                failures: 0,
                retry_at: None,
            },
        );
        let layers = layer.choose(&camera);

        assert_eq!(layers.iter().map(Vec::len).collect::<Vec<_>>(), [0, 1, 1, 0]);
    }

    #[test]
    fn things_across_the_antimeridian_are_drawn_from_either_side() {
        let options = PlacedOptions::parse(
            r#"{"furniture":{"max":100},"models":1,"far":false,"near":[100,16],"minZoom":0,"maxTiles":1,"maxInstances":1000,"level":16}"#,
        )
        .unwrap();
        let mut layer = PlacedLayer::new(options, Box::new(Nowhere));

        layer.tiles.insert(
            TileId::new(16, 0, 0),
            PlacedTile {
                task: 1,
                found: Some(vec![Placed {
                    lon: -179.9999,
                    lat: 0.0,
                    scale: 1.0,
                    heading: 0.0,
                    rank: 0.9,
                    kind: 0,
                }]),
                failures: 0,
                retry_at: None,
            },
        );

        // 22 metres away
        assert_eq!(layer.choose(&Camera::new(179.9999, 0.0, 16.0))[0].len(), 1);
    }

    /// A host whose tasks all fail
    #[derive(Default)]
    struct Failing(Vec<(u32, Output)>);

    impl Tasks for Failing {
        fn broadcast(&mut self, _: u32, _: &[u8]) {}
        fn start(&mut self, task: Task) {
            self.0.push((task.id, Err("503".to_owned())));
        }
        fn cancel(&mut self, _: u32) {}
        fn forget(&mut self, _: u32) {}
        fn finished(&mut self) -> Vec<(u32, Output)> {
            std::mem::take(&mut self.0)
        }
    }

    #[test]
    fn a_tile_that_failed_is_told_once_and_asked_for_again_after_a_pause_longer_each_time() {
        let options = PlacedOptions::parse(
            r#"{"furniture":{"max":100},"models":1,"far":false,"near":[100,16],"minZoom":0,"maxTiles":1,"maxInstances":1000,"level":16}"#,
        )
        .unwrap();
        let mut layer = PlacedLayer::new(options, Box::new(Failing::default()));
        let camera = Camera::new(2.35, 48.85, 16.0);
        let told = std::cell::RefCell::new(Vec::new());
        let warn = |message: &str| told.borrow_mut().push(message.to_owned());
        let mut frame = |now: f64| {
            layer.frame(&camera, camera.view_bounds(), (now, &warn));

            layer.retry_at()
        };

        assert_eq!(frame(0.0), Some(1_000.0));
        assert_eq!(frame(500.0), Some(1_000.0), "not before its pause");
        assert_eq!(
            frame(1_000.0),
            Some(3_000.0),
            "asked again, failed again: twice the pause"
        );
        assert_eq!(told.borrow().len(), 1);
        assert!(told.borrow()[0].contains("503"), "{told:?}");
    }

    /// A host that runs nothing
    struct Nowhere;

    impl Tasks for Nowhere {
        fn broadcast(&mut self, _: u32, _: &[u8]) {}
        fn start(&mut self, _: Task) {}
        fn cancel(&mut self, _: u32) {}
        fn forget(&mut self, _: u32) {}
        fn finished(&mut self) -> Vec<(u32, Output)> {
            Vec::new()
        }
    }
}
