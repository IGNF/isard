//! Domain · fields — the wind through a city's streets (`map.addStreetWind`): the layer (`StreetWindLayer`), which
//! follows the view with a square of streets around it, and the square solved away from the page's thread through
//! the `Tasks` port.
//!
//! A task's input is a square of the map (`StreetWindTask`: the basemap's style, the layers of buildings in its
//! tiles, the square in Mercator, its grid of cells). Its function loads the style to find the vector tiles, downloads
//! those over the square as any tile (`xyz::download`, a file's too), reads their buildings (`mvt`), lays them on the
//! square's cells and solves the flow round them for a wind towards the east and one towards the north
//! (`isard_analysis::street_wind`), given back as words (`to_words`, read back by `flows_from_words`). The layer mixes
//! the two by the wind far away (`set_wind`): a new wind needs no new solution.

use super::bytes::{Reader, Writer};
use super::layer::FlowLayer;
use super::wind::FlowField;
use crate::maplibre_style::load::{Archives, SourceTiles, StyleInput, load_style};
use crate::mvt::{self, GeometryType};
use crate::task_words::{bytes_of, push_bytes};
use crate::tile_template::{FileKind, tile_url};
use crate::xyz::archive;
use crate::xyz::download::download_or_read;
use futures_util::future::join_all;
use glam::DVec2;
use isard_geodesy::body::Body;
use isard_geodesy::crs::lon_lat;
use isard_graphic_engine::renderer::graph::Layering;
use isard_graphic_engine::renderer::graph::Listed;
use isard_graphic_engine::streaming::retry_pause;
use isard_map::camera::Camera;
use isard_map::map::failures::LayerFailures;
use isard_map::map::layer::FrameScene;
use isard_rhi::memory::Gpu;
use isard_system::retry::{AskAgain, ask_again};
use isard_system::{Clock, Fetch, HostedTasks, IntoBytes, Output, Priority, Task, next_task_id};
use serde::Deserialize;

/// A square of the map to solve
#[derive(Clone, Debug, PartialEq)]
pub struct StreetWindTask {
    /// The URL of the basemap's MapLibre style: its first vector source holds the buildings
    pub style: String,
    /// The tiles' layers holding the buildings (`building` in OpenMapTiles)
    pub layers: Vec<String>,
    /// The square in Mercator (0 to 1, y down): west, north, east, south
    pub bounds: [f64; 4],
    /// Its cells across and down
    pub size: (u32, u32),
    /// The solver's sweeps
    pub iterations: u32,
}

/// The flows of a square's streets for a wind of 1 m/s towards the east and one towards the north: the east and north
/// velocities of each cell, row after row from the north
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StreetFlows {
    /// For the wind towards the east: its east and north velocities
    pub east: (Vec<f32>, Vec<f32>),
    /// For the wind towards the north: its east and north velocities
    pub north: (Vec<f32>, Vec<f32>),
    /// Some of its buildings are missing, a failure that may pass having kept their tile away: to solve again later
    pub incomplete: bool,
    /// Why some of its buildings are missing, whether that may pass or not, for a person; empty when none is
    pub missing: String,
}

impl StreetWindTask {
    /// The task numbered `id` that solves it: behind the tiles of the view
    #[must_use]
    pub fn task(&self, id: u32) -> Task {
        Task {
            id,
            input: self.to_bytes(),
            affinity: None,
            priority: Priority::Low,
        }
    }

    /// The task in bytes, for the `Tasks` port: its fields in order
    #[must_use]
    pub fn to_bytes(&self) -> Box<[u8]> {
        let mut out = Writer::default();

        out.text(&self.style);
        out.count(self.layers.len());
        for layer in &self.layers {
            out.text(layer);
        }
        for bound in self.bounds {
            out.number(bound);
        }
        out.count(self.size.0 as usize);
        out.count(self.size.1 as usize);
        out.count(self.iterations as usize);

        out.0.into()
    }

    /// A task read back from its bytes (`to_bytes`)
    ///
    /// # Errors
    ///
    /// Bytes cut short or not made by `to_bytes`
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let mut read = Reader(bytes);
        let style = read.text()?;
        let layers = (0..read.count()?).map(|_| read.text()).collect::<Result<_, _>>()?;
        let bounds = [read.number()?, read.number()?, read.number()?, read.number()?];
        let size = (read.count()? as u32, read.count()? as u32);
        let iterations = read.count()? as u32;

        Ok(Self {
            style,
            layers,
            bounds,
            size,
            iterations,
        })
    }
}

/// A task run (`input`: `StreetWindTask::to_bytes`): the style loaded for its vector tiles, those over the square
/// downloaded together at their deepest level (`level_over`), their buildings laid on its cells, the flows solved, given back in words
/// (`to_words`). A tile with nothing there holds no building. The square is solved without the buildings of a tile that
/// failed (`StreetFlows::missing` says which), and is `incomplete` when that failure may pass (`ask_again`)
///
/// # Errors
///
/// `input` is not a task's, the style does not load, or every tile failed
pub async fn download_and_solve<F>(fetch: &F, clock: &impl Clock, input: &[u8]) -> Output
where
    F: Fetch<Body: IntoBytes + for<'a> From<&'a [u8]>>,
{
    let task = StreetWindTask::from_bytes(input)?;
    let style = load_style(fetch, &ReadArchives(fetch), StyleInput::Url(&task.style))
        .await
        .map_err(|e| e.to_string())?;
    let z = level_over(task.bounds, u32::from(style.max_zoom));
    let tiles = tiles_over(task.bounds, z);
    let template = &style.tiles;
    let bodies = join_all(tiles.iter().map(|&(column, row)| async move {
        let url = tile_url(template, (z as u8, world_column(column, z), row), &Body::EARTH);

        download_or_read(fetch, clock, &url, Priority::Auto).await.map_err(|e| {
            // Said without its query, where a server's key is
            let shown = url.split('?').next().unwrap_or_default();

            (format!("{shown}: {e}"), ask_again(&e) != AskAgain::Never)
        })
    }))
    .await;
    let mut rings = Rings::default();
    let mut failures = Vec::new();
    let mut incomplete = false;

    for (&tile, body) in tiles.iter().zip(bodies) {
        let added = match body {
            Ok(Some(body)) => rings.add_tile(&task, z, tile, &body.into_bytes()),
            Ok(None) => Ok(()),
            Err((error, may_pass)) => {
                incomplete |= may_pass;

                Err(error)
            }
        };

        failures.extend(added.err());
    }

    let missing = match failures.first() {
        Some(first) if failures.len() == tiles.len() => return Err(first.clone()),
        Some(first) => format!(
            "the streets' wind without the buildings of {} of its {} tiles ({first})",
            failures.len(),
            tiles.len()
        ),
        None => String::new(),
    };

    Ok(to_words(&StreetFlows {
        incomplete,
        missing,
        ..solve(&task, &rings)
    }))
}

/// The archives a style names, read through the `Fetch` its tiles are: a task has no page beside it to read them
struct ReadArchives<'a, F>(&'a F);

impl<F: Fetch<Body: IntoBytes>> Archives for ReadArchives<'_, F> {
    async fn tiles(&self, url: &str) -> Result<Option<SourceTiles>, String> {
        let file = url.strip_suffix("/{z}/{x}/{y}").unwrap_or(url);

        if !matches!(FileKind::of_url(file), Some((FileKind::Pmtiles | FileKind::Mbtiles, _))) {
            return Ok(None);
        }

        let description = archive::describe(self.0, file).await.map_err(|e| (*e).to_owned())?;

        Ok(Some(SourceTiles {
            tiles: format!("{file}/{{z}}/{{x}}/{{y}}"),
            max_zoom: Some(description.zooms.1),
        }))
    }
}

/// The level whose tiles a square is read from: `deepest`, or the first shallower one of at most `MAX_TILES` over it
fn level_over([west, north, east, south]: [f64; 4], deepest: u32) -> u32 {
    let tiles = |z: &u32| {
        let n = f64::from(1_u32 << z.min(&31));
        let across = |from: f64, to: f64| (to * n).floor() - (from * n).floor() + 1.0;

        across(west, east) * across(north, south)
    };

    (0..=deepest).rev().find(|z| tiles(z) <= MAX_TILES as f64).unwrap_or(0)
}

/// The tiles of level `z` over a square (Mercator: west, north, east, south): their column (past the antimeridian
/// beyond the world's columns) and row
#[must_use]
pub fn tiles_over([west, north, east, south]: [f64; 4], z: u32) -> Vec<(i64, u32)> {
    let n = f64::from(1_u32 << z.min(31));
    let last_row = (n - 1.0).max(0.0);
    let rows = (north * n).floor().clamp(0.0, last_row) as u32..=(south * n).floor().clamp(0.0, last_row) as u32;

    rows.flat_map(|row| ((west * n).floor() as i64..=(east * n).floor() as i64).map(move |column| (column, row)))
        .collect()
}

/// A column past the antimeridian brought back into the world's at level `z`
fn world_column(column: i64, z: u32) -> u32 {
    column.rem_euclid(1_i64 << z.min(31)) as u32
}

/// The buildings laid on a square's cells: their rings' points (x and y interleaved, in cells from the north-west
/// corner), where each ring starts, where each building's rings start, each with its end
#[derive(Debug, Default)]
pub struct Rings {
    points: Vec<f64>,
    ring_start: Vec<u32>,
    polygon_start: Vec<u32>,
}

impl Rings {
    /// The buildings of tile (`z`, `column`, `row`) (its `bytes`) near the square: each exterior ring and its holes,
    /// filled even-odd; the buildings away from the square left out
    ///
    /// # Errors
    ///
    /// The tile does not decode
    pub fn add_tile(
        &mut self,
        task: &StreetWindTask,
        z: u32,
        (column, row): (i64, u32),
        bytes: &[u8],
    ) -> Result<(), String> {
        let layers = mvt::decode(bytes, |name| task.layers.iter().any(|l| l == name)).map_err(|e| e.to_string())?;
        let n = f64::from(1_u32 << z.min(31));
        let [x0, y0, x1, y1] = task.bounds;
        let (width, height) = (f64::from(task.size.0), f64::from(task.size.1));

        for layer in &layers {
            let extent = f64::from(layer.extent.max(1));
            // A point of the tile in Mercator
            let mercator = |[x, y]: [i32; 2]| {
                (
                    (column as f64 + f64::from(x) / extent) / n,
                    (f64::from(row) + f64::from(y) / extent) / n,
                )
            };

            for feature in layer.features() {
                if feature.geometry_type() != GeometryType::Polygon {
                    continue;
                }

                for rings in mvt::polygons(feature.geometry()) {
                    let (mut min, mut max) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);

                    for &point in rings.iter().flat_map(|points| points.iter()) {
                        let (x, y) = mercator(point);

                        (min, max) = ([min[0].min(x), min[1].min(y)], [max[0].max(x), max[1].max(y)]);
                    }
                    if max[0] < x0 || min[0] > x1 || max[1] < y0 || min[1] > y1 {
                        continue;
                    }
                    self.polygon_start.push(self.ring_start.len() as u32);
                    for points in rings {
                        self.ring_start.push((self.points.len() / 2) as u32);
                        for &point in points {
                            let (x, y) = mercator(point);

                            self.points.push((x - x0) / (x1 - x0) * width);
                            self.points.push((y - y0) / (y1 - y0) * height);
                        }
                    }
                }
            }
        }

        Ok(())
    }
}

/// The flows of a square's streets round its buildings
#[must_use]
pub fn solve(task: &StreetWindTask, rings: &Rings) -> StreetFlows {
    let (width, height) = (task.size.0 as usize, task.size.1 as usize);
    let ring_start: Vec<u32> = rings
        .ring_start
        .iter()
        .copied()
        .chain([(rings.points.len() / 2) as u32])
        .collect();
    let polygon_start: Vec<u32> = rings
        .polygon_start
        .iter()
        .copied()
        .chain([rings.ring_start.len() as u32])
        .collect();
    let solid = isard_analysis::street_wind::mask(&rings.points, &ring_start, &polygon_start, width, height);
    let iterations = task.iterations as usize;

    StreetFlows {
        east: isard_analysis::street_wind::flow(&solid, width, height, true, iterations),
        north: isard_analysis::street_wind::flow(&solid, width, height, false, iterations),
        incomplete: false,
        missing: String::new(),
    }
}

/// The flows in words: the count of cells, whether they are `incomplete` (1), the length of `missing` in bytes, then
/// the four arrays of f32 (east u, east v, north u, north v), two values a word, and the bytes of `missing`
#[must_use]
pub fn to_words(flows: &StreetFlows) -> Box<[u64]> {
    let cells = flows.east.0.len();
    let values = [&flows.east.0, &flows.east.1, &flows.north.0, &flows.north.1]
        .into_iter()
        .flat_map(|array| array.iter().copied().chain((cells % 2 == 1).then_some(0.0)));
    let mut words = vec![cells as u64, u64::from(flows.incomplete), flows.missing.len() as u64];
    let mut pair = None;

    for value in values {
        match pair.take() {
            None => pair = Some(value),
            Some(low) => words.push(u64::from(f32::to_bits(low)) | (u64::from(value.to_bits()) << 32)),
        }
    }
    push_bytes(&mut words, flows.missing.as_bytes());

    words.into()
}

/// The flows of a task's words (`to_words`)
///
/// # Errors
///
/// Words cut short or not made by `to_words`
pub fn flows_from_words(words: &[u64]) -> Result<StreetFlows, String> {
    let cut = || "a street wind task's words: cut short".to_owned();
    let Some((&[cells, incomplete, missing], words)) = words.split_first_chunk() else {
        return Err(cut());
    };
    let cells = usize::try_from(cells).map_err(|_| cut())?;
    let per_array = cells.div_ceil(2);

    let (words, text) = per_array
        .checked_mul(4)
        .and_then(|arrays| words.split_at_checked(arrays))
        .ok_or_else(cut)?;
    let missing = usize::try_from(missing)
        .ok()
        .and_then(|length| bytes_of(text, length))
        .and_then(|bytes| String::from_utf8(bytes.to_vec()).ok())
        .ok_or_else(cut)?;

    let array = |i: usize| -> Vec<f32> {
        words[i * per_array..(i + 1) * per_array]
            .iter()
            .flat_map(|&word| [f32::from_bits(word as u32), f32::from_bits((word >> 32) as u32)])
            .take(cells)
            .collect()
    };

    Ok(StreetFlows {
        east: (array(0), array(1)),
        north: (array(2), array(3)),
        incomplete: incomplete != 0,
        missing,
    })
}

/// Where a street wind layer reads its buildings and how finely it solves their streets
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Streets {
    /// The URL of the basemap's MapLibre style: its first vector source holds the buildings
    pub style: String,
    /// The tiles' layers holding the buildings (default `building`, OpenMapTiles', and `bati_surf`, the IGN's)
    pub layers: Vec<String>,
    /// Side of the square solved around the view, metres (default 1200)
    pub size: f64,
    /// Side of a cell of its grid, metres (default 4; at most 1024 cells a side): smaller, the narrow streets better
    /// seen, longer to solve
    pub cell: f64,
    /// The solver's sweeps (default 300)
    pub iterations: u32,
    /// No square below this zoom (default 15, street level)
    pub min_zoom: f64,
}

impl Default for Streets {
    fn default() -> Self {
        Self {
            style: String::new(),
            layers: vec!["building".to_owned(), "bati_surf".to_owned()],
            size: 1200.0,
            cell: 4.0,
            iterations: 300,
            min_zoom: 15.0,
        }
    }
}

impl Streets {
    /// Its options as the page gives them (JSON), those not given at their defaults
    ///
    /// # Errors
    ///
    /// Not an object of these options
    pub fn from_json(json: &str) -> Result<Self, String> {
        serde_json::from_str(json).map_err(|e| format!("a street wind layer's streets: {e}"))
    }

    /// Cells a side of a square: 8 to `MAX_SIDE`. A square and cells of size 0 give NaN, which is 0 as an integer: 8
    fn cells_a_side(&self) -> u32 {
        ((self.size / self.cell).round() as u32).clamp(8, MAX_SIDE)
    }
}

/// Cells a side of a square at most (the default's 300 are solved in a second or so): a cell too small for its square,
/// or of 0, is made larger
const MAX_SIDE: u32 = 1024;

/// Tiles downloaded for a square at most: past them, those of a shallower level, their buildings a little simpler
const MAX_TILES: usize = 64;

/// The square a layer solved or is solving: in Mercator (west, north, east, south), its cells across and down
#[derive(Clone, Copy, Debug, PartialEq)]
struct Square {
    bounds: [f64; 4],
    size: (u32, u32),
}

/// The wind through a city's streets around the view: a flow layer whose velocity is the flow round the buildings of
/// a square of streets, solved on a task when the view leaves the square's middle, mixed by the wind far away
pub struct StreetWindLayer {
    /// Its particles and trails, their basis the square's two flows
    pub flow: FlowLayer,
    streets: Streets,
    /// The wind far away (m/s towards the east and the north): the weights of each square's two flows
    wind: (f64, f64),
    /// The square solved or asked for; none below street level, nor once it failed
    square: Option<Square>,
    /// The square whose flows are shown, until another's or none
    shown: Option<Square>,
    /// The task solving it, until its flows arrive
    asked: Option<u32>,
    /// The square shown is `StreetFlows::incomplete`: solved again from `retry_at` on, though the view stays in it
    incomplete: bool,
    /// After a failure, no square asked for before this time (ms, the host's clock)
    retry_at: f64,
    /// Failures since the last square solved: the more, the longer the pause (`retry_pause`)
    failures: u32,
    /// Where its failures are told, a square solved whole being what arrives
    told: LayerFailures,
}

/// What a step of a street wind layer did (`StreetWindLayer::follow`)
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Followed {
    /// What it shows changed
    pub changed: bool,
    /// What failed, to say on the console: none when it is told to who holds the map, or was already
    pub to_say: Option<String>,
}

impl StreetWindLayer {
    /// The street wind of `flow`, its streets not given yet (`set_streets`), its failures told by `told`
    #[must_use]
    pub fn new(flow: FlowLayer, told: LayerFailures) -> Self {
        Self {
            flow,
            streets: Streets::default(),
            wind: (0.0, 0.0),
            square: None,
            shown: None,
            asked: None,
            incomplete: false,
            retry_at: f64::NEG_INFINITY,
            failures: 0,
            told,
        }
    }

    /// Where it reads its buildings and how it solves them: the square solved again at the next frame
    pub fn set_streets(&mut self, streets: Streets, tasks: &mut HostedTasks) {
        self.cancel(tasks);
        self.square = None;
        if streets.style.is_empty() {
            self.clear();
        }
        self.retry_at = f64::NEG_INFINITY;
        self.streets = streets;
    }

    /// The wind far away, `u` m/s towards the east and `v` towards the north: the two flows mixed at once, and those
    /// of each square solved later
    pub fn set_wind(&mut self, u: f64, v: f64) {
        self.wind = (u, v);
        self.flow.set_weights(u, v);
    }

    /// A square is being solved (the map is not idle)
    #[must_use]
    pub fn solving(&self) -> bool {
        self.asked.is_some()
    }

    /// When the square that failed, or that lacks some of its buildings, is asked for again (ms, the host's clock): a
    /// frame is due then though nothing moves. Minus infinity when none failed
    #[must_use]
    pub const fn retry_at(&self) -> f64 {
        self.retry_at
    }

    /// Its step for the view of `camera` at `now` (ms, the host's clock): the flows of the square solved shown once
    /// they arrived, a new square asked for when the view left the middle of the last one, none below street level.
    /// A square not solved (a download failed, no host to solve it on) is asked for again a while later, the longer
    /// after each failure
    pub fn follow(&mut self, tasks: &mut HostedTasks, camera: &Camera, now: f64) -> Followed {
        let mut followed = Followed::default();

        if let Some(output) = self.asked.and_then(|id| tasks.take(id)) {
            self.asked = None;
            match output.and_then(|words| flows_from_words(&words)) {
                Ok(flows) => {
                    if flows.incomplete {
                        self.incomplete = true;
                        self.pause(now);
                    } else {
                        self.failures = 0;
                    }
                    if !flows.missing.is_empty() {
                        followed.to_say = self.tell(&flows.missing, now);
                    }
                    // Its server answers, though a tile it gave cannot be read
                    if !flows.incomplete {
                        self.told.arrived();
                    }
                    self.show(flows);
                    followed.changed = true;
                }
                Err(error) => {
                    followed.to_say = self.failed(&error, now);

                    return followed;
                }
            }
        }

        let (x, y) = (camera.center.x, camera.center.y);

        if !self.at_street_level(camera) {
            self.square = None;
            self.cancel(tasks);

            followed.changed |= self.clear();

            return followed;
        }

        // Half the square in Mercator, at the view's latitude
        let half =
            self.streets.size / 2.0 / (camera.body.circumference() * lon_lat(camera.center).y.to_radians().cos());

        if let Some(Square {
            bounds: [west, north, east, south],
            ..
        }) = self.square
            && (x - f64::midpoint(west, east)).abs() < half / 3.0
            && (y - f64::midpoint(north, south)).abs() < half / 3.0
            && !(self.incomplete && now >= self.retry_at)
        {
            return followed;
        }
        // An incomplete square makes no other one wait
        if now < self.retry_at && !self.incomplete {
            return followed;
        }

        let sides = self.streets.cells_a_side();
        let square = Square {
            bounds: [x - half, y - half, x + half, y + half],
            size: (sides, sides),
        };
        let task = StreetWindTask {
            style: self.streets.style.clone(),
            layers: self.streets.layers.clone(),
            bounds: square.bounds,
            size: square.size,
            iterations: self.streets.iterations,
        };
        let id = next_task_id();

        self.cancel(tasks);
        self.incomplete = false;
        if let Err(error) = tasks.start(task.task(id)) {
            followed.to_say = self.failed(&error, now);

            return followed;
        }
        self.asked = Some(id);
        self.square = Some(square);

        followed
    }

    /// Its particles' step in a frame at `now` (ms, the host's clock) for the view of `camera`, after `follow`: none
    /// below street level, where it shows nothing (the map idles); whether it asks for another frame
    pub fn advance(&mut self, gpu: &dyn Gpu, now: f64, camera: &Camera) -> bool {
        self.at_street_level(camera) && self.flow.advance(gpu, now, camera)
    }

    /// The view of `camera` is close enough to the streets for them to be solved and shown
    fn at_street_level(&self, camera: &Camera) -> bool {
        camera.zoom >= self.streets.min_zoom && !self.streets.style.is_empty()
    }

    /// The square's flows as the flow layer's basis, on the square's grid of longitudes and latitudes
    fn show(&mut self, flows: StreetFlows) {
        let Some(Square {
            bounds: [west, north, east, south],
            size: (width, height),
        }) = self.square
        else {
            return;
        };
        // The flows are at the middles of the cells: the field's corner points lie half a cell inside the square
        let half = DVec2::new((east - west) / f64::from(width), (south - north) / f64::from(height)) / 2.0;
        let north_west = lon_lat(DVec2::new(west, north) + half);
        let south_east = lon_lat(DVec2::new(east, south) - half);
        let bounds = [north_west.x, south_east.y, south_east.x, north_west.y];
        let field = |(u, v): (Vec<f32>, Vec<f32>)| FlowField {
            width: width as usize,
            height: height as usize,
            u,
            v,
            bounds,
        };

        // A basis on a new grid starts from the weights of a field alone: the wind far away mixed in again
        self.flow.set_basis(field(flows.east), field(flows.north));
        self.flow.set_weights(self.wind.0, self.wind.1);
        self.shown = self.square;
    }

    /// Nothing shown any more; whether something was
    fn clear(&mut self) -> bool {
        let Some(square) = self.shown.take() else {
            return false;
        };
        let [west, north, ..] = square.bounds;
        let none = no_field(west, north);

        self.flow.set_basis(none.clone(), none);

        true
    }

    /// The task in flight no longer wanted
    fn cancel(&mut self, tasks: &mut HostedTasks) {
        if let Some(id) = self.asked.take() {
            tasks.cancel(id);
        }
    }

    /// No square asked for again before a pause from `now` (ms), the longer after each failure
    fn pause(&mut self, now: f64) {
        self.retry_at = now + retry_pause(self.failures);
        self.failures = self.failures.saturating_add(1);
    }

    /// A square failed: asked for again after a pause, doubled for the next failure; what is to say on the console
    fn failed(&mut self, error: &str, now: f64) -> Option<String> {
        self.square = None;
        self.pause(now);

        self.tell(&format!("the streets' wind not computed, tried again: {error}"), now)
    }

    /// Tells a failure at `now` (ms); given back when it is to say on the console
    fn tell(&self, message: &str, now: f64) -> Option<String> {
        self.told
            .tell(now, message, &self.streets.style)
            .then(|| message.to_owned())
    }
}

impl isard_map::map::layer::Layer for StreetWindLayer {
    // Its flow's trails; a square being solved keeps the map from idling
    fn update(&mut self, frame: &crate::Frame<'_>, _loading: &isard_map::map::update::FrameLoading<'_>) -> bool {
        self.flow.trails.prepare(frame);

        self.solving()
    }

    /// Its list of the frame (`update`'s), its handles its own
    fn lists<'a>(&'a self, scene: &mut FrameScene<'a>, layering: Layering) {
        scene.layers.push(Listed {
            list: self.flow.trails.list(),
            resources: &self.flow.trails,
            layering,
        });
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
}

/// A field of no value at Mercator (`x`, `y`): no particle is born there nor moves (the map idles)
fn no_field(x: f64, y: f64) -> FlowField {
    let DVec2 { x: lon, y: lat } = lon_lat(DVec2::new(x, y));

    FlowField {
        width: 2,
        height: 2,
        u: vec![f32::NAN; 4],
        v: vec![f32::NAN; 4],
        bounds: [lon, lat, lon + 1e-4, lat + 1e-4],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task() -> StreetWindTask {
        StreetWindTask {
            style: "https://tiles.example.org/styles/liberty".into(),
            layers: vec!["building".into()],
            bounds: [0.5, 0.36, 0.5001, 0.3601],
            size: (8, 8),
            iterations: 20,
        }
    }

    /// A tile of one layer `building`, 4096 units across, holding one polygon feature of `rings` (MVT's commands:
    /// `MoveTo`, `LineTo`, `ClosePath`, each coordinate a zigzag delta)
    fn building_tile(rings: &[&[[i32; 2]]]) -> Vec<u8> {
        let varint = |mut v: u64| {
            let mut out = Vec::new();

            while v >= 0x80 {
                out.push((v & 0x7f) as u8 | 0x80);
                v >>= 7;
            }
            out.push(v as u8);

            out
        };
        let field =
            |number: u64, bytes: &[u8]| [varint(number << 3 | 2), varint(bytes.len() as u64), bytes.to_vec()].concat();
        let zigzag = |n: i32| u64::from(((n << 1) ^ (n >> 31)) as u32);
        let mut geometry = Vec::new();
        let mut cursor = [0, 0];

        for ring in rings {
            for (i, &[x, y]) in ring.iter().enumerate() {
                if i == 0 {
                    geometry.extend(varint(1 | 1 << 3));
                } else if i == 1 {
                    geometry.extend(varint(2 | ((ring.len() - 1) as u64) << 3));
                }
                geometry.extend(varint(zigzag(x - cursor[0])));
                geometry.extend(varint(zigzag(y - cursor[1])));
                cursor = [x, y];
            }
            geometry.extend(varint(7 | 1 << 3));
        }

        let feature = [varint(3 << 3), varint(3), field(4, &geometry)].concat();
        let layer = [field(1, b"building"), field(2, &feature), varint(5 << 3), varint(4096)].concat();

        field(3, &layer)
    }

    #[test]
    fn each_exterior_ring_starts_a_building_and_rings_of_no_area_are_left_out() {
        // Clockwise on screen (y down): an exterior ring; the other way round: a hole of the ring before it
        let outer: &[[i32; 2]] = &[[0, 0], [2048, 0], [2048, 2048], [0, 2048]];
        let hole: &[[i32; 2]] = &[[512, 512], [512, 1024], [1024, 1024], [1024, 512]];
        let flat: &[[i32; 2]] = &[[0, 3000], [100, 3000], [200, 3000]];
        let second: &[[i32; 2]] = &[[2500, 2500], [3500, 2500], [3500, 3500], [2500, 3500]];
        let whole_world = StreetWindTask {
            bounds: [0.0, 0.0, 1.0, 1.0],
            ..task()
        };
        let mut rings = Rings::default();

        rings
            .add_tile(&whole_world, 0, (0, 0), &building_tile(&[outer, hole, flat, second]))
            .expect("a tile");

        assert_eq!(rings.polygon_start, [0, 2]);
        assert_eq!(rings.ring_start, [0, 5, 10]);
        // Each ring closed by its first point again; the second building's first corner in cells of the 8 × 8 square
        assert_eq!(rings.points[20..22], [2500.0 / 512.0, 2500.0 / 512.0]);
    }

    #[test]
    fn a_task_reads_back_from_its_bytes() {
        assert_eq!(StreetWindTask::from_bytes(&task().to_bytes()), Ok(task()));
        assert!(StreetWindTask::from_bytes(&[1, 2]).is_err());
    }

    #[test]
    fn a_courtyard_stays_one_in_a_tile_whose_rings_turn_the_other_way() {
        let turned = |ring: &[[i32; 2]]| ring.iter().rev().copied().collect::<Vec<_>>();
        let outer = turned(&[[0, 0], [2048, 0], [2048, 2048], [0, 2048]]);
        let courtyard = turned(&[[512, 512], [512, 1024], [1024, 1024], [1024, 512]]);
        let mut rings = Rings::default();

        rings
            .add_tile(&task(), 14, (8192, 5898), &building_tile(&[&outer, &courtyard]))
            .expect("a tile");
        assert_eq!(rings.polygon_start.len(), 1);
        assert_eq!(rings.ring_start.len(), 2);
    }

    #[test]
    fn a_column_past_the_antimeridian_asks_for_the_world_s_tile() {
        assert_eq!([-1, 3, 5].map(|column| world_column(column, 2)), [3, 3, 1]);
    }

    #[test]
    fn a_square_across_the_antimeridian_takes_the_tiles_on_both_sides() {
        assert_eq!(tiles_over([-0.1, 0.3, 0.1, 0.3], 2), vec![(-1, 1), (0, 1)]);
        assert_eq!(tiles_over([0.5, -0.1, 0.5, 0.0], 1), vec![(1, 0)]);
    }

    #[test]
    fn flows_read_back_from_their_words() {
        let flows = StreetFlows {
            east: (vec![1.0, 2.0, 3.0], vec![-1.0, 0.5, 0.0]),
            north: (vec![0.0, 0.25, 9.0], vec![4.0, 5.0, 6.0]),
            incomplete: true,
            missing: "1 of its 2 tiles (é)".into(),
        };

        assert_eq!(flows_from_words(&to_words(&flows)), Ok(flows));
        assert!(flows_from_words(&[3, 0, 0]).is_err());
    }

    #[test]
    fn a_square_without_buildings_lets_the_wind_through() {
        let flows = solve(&task(), &Rings::default());

        assert_eq!(flows.east.0.len(), 64);
        assert!(flows.east.0.iter().all(|&u| (u - 1.0).abs() < 1e-3));
        assert!(flows.north.1.iter().all(|&v| (v - 1.0).abs() < 1e-3));
    }

    /// A host that runs nothing: the tasks started, and those cancelled
    #[derive(Clone, Default)]
    struct Held(std::rc::Rc<std::cell::RefCell<(Vec<u32>, Vec<u32>)>>);

    impl isard_system::Tasks for Held {
        fn broadcast(&mut self, _: u32, _: &[u8]) {}

        fn start(&mut self, task: Task) {
            self.0.borrow_mut().0.push(task.id);
        }

        fn cancel(&mut self, id: u32) {
            self.0.borrow_mut().1.push(id);
        }

        fn forget(&mut self, _: u32) {}

        fn finished(&mut self) -> Vec<(u32, Output)> {
            Vec::new()
        }
    }

    fn layer(tasks: &mut HostedTasks) -> StreetWindLayer {
        let gpu = isard_rhi::memory::Numbers::default();
        let mut layer = StreetWindLayer::new(FlowLayer::new(&gpu, 4096, 4).unwrap(), LayerFailures::default());

        layer.set_streets(
            Streets {
                style: "https://tiles.example.org/styles/liberty".into(),
                ..Streets::default()
            },
            tasks,
        );
        layer
    }

    #[test]
    fn a_square_is_solved_at_street_level_and_again_only_once_the_view_left_its_middle() {
        let (held, mut tasks) = (Held::default(), HostedTasks::default());

        tasks.set_host(Box::new(held.clone()));

        let mut layer = layer(&mut tasks);
        let mut camera = Camera::new(2.3376, 48.8606, 16.0);

        assert_eq!(layer.follow(&mut tasks, &camera, 0.0), Followed::default());
        assert!(layer.solving());
        assert_eq!(held.0.borrow().0.len(), 1);

        // A few metres away: the same square
        camera.center.x += 1e-7;
        layer.follow(&mut tasks, &camera, 1.0);
        assert_eq!(held.0.borrow().0.len(), 1);

        // Half a kilometre away: a new square, the old one's task cancelled
        camera.center.x += 2e-5;
        layer.follow(&mut tasks, &camera, 2.0);
        assert_eq!(held.0.borrow().0.len(), 2);
        assert_eq!(held.0.borrow().1.len(), 1);
    }

    #[test]
    fn no_square_below_street_level_and_a_failed_one_is_asked_for_again_later() {
        let mut tasks = HostedTasks::default();
        let mut layer = layer(&mut tasks);

        assert_eq!(
            layer.follow(&mut tasks, &Camera::new(2.3, 48.8, 12.0), 0.0),
            Followed::default()
        );
        assert!(!layer.solving());

        // No host: failed, not asked for again before a second
        let street = Camera::new(2.3, 48.8, 16.0);

        assert!(layer.follow(&mut tasks, &street, 0.0).to_say.is_some());
        layer.follow(&mut tasks, &street, 500.0);
        assert_eq!(layer.retry_at(), 1000.0);
        assert_eq!(layer.follow(&mut tasks, &street, 1000.0).to_say, None, "said already");
        // Failed again: twice as long
        assert_eq!(layer.retry_at(), 3000.0);
    }

    #[test]
    fn the_square_shown_is_cleared_below_street_level_though_the_next_one_failed() {
        let mut tasks = HostedTasks::default();

        tasks.set_host(Box::new(Held::default()));

        let mut layer = layer(&mut tasks);
        let mut camera = Camera::new(2.3, 48.8, 16.0);
        let flow = || (vec![1.0; 300 * 300], vec![0.0; 300 * 300]);

        layer.follow(&mut tasks, &camera, 0.0);
        layer.asked = None;
        layer.show(StreetFlows {
            east: flow(),
            north: flow(),
            ..StreetFlows::default()
        });
        camera.center.x += 2e-5;
        // No host any more: the next square fails
        layer.follow(&mut HostedTasks::default(), &camera, 1.0);
        assert_eq!(layer.square, None);

        camera.zoom = 12.0;
        assert!(layer.follow(&mut tasks, &camera, 2.0).changed);
        assert_eq!(layer.shown, None);
    }

    #[test]
    fn a_square_lacking_buildings_is_shown_told_once_and_asked_for_again_after_each_pause() {
        let (held, mut tasks) = (Held::default(), HostedTasks::default());

        tasks.set_host(Box::new(held.clone()));

        let mut layer = layer(&mut tasks);
        let camera = Camera::new(2.3, 48.8, 16.0);
        let asked = || held.0.borrow().0.clone();
        let flows = |incomplete| {
            let flow = || (vec![1.0; 300 * 300], vec![0.0; 300 * 300]);

            Ok(to_words(&StreetFlows {
                east: flow(),
                north: flow(),
                incomplete,
                missing: if incomplete { "HTTP 503".into() } else { String::new() },
            }))
        };

        layer.follow(&mut tasks, &camera, 0.0);
        tasks.arrived(asked()[0], flows(true));

        let shown = layer.follow(&mut tasks, &camera, 10.0);

        assert!(shown.changed, "shown all the same");
        assert_eq!(shown.to_say.as_deref(), Some("HTTP 503"));
        assert_eq!(layer.retry_at(), 1010.0);
        layer.follow(&mut tasks, &camera, 1000.0);
        assert_eq!(asked().len(), 1, "before the pause is over");

        layer.follow(&mut tasks, &camera, 1010.0);
        layer.follow(&mut tasks, &camera, 1020.0);
        assert_eq!(asked().len(), 2, "asked again, once");
        assert!(layer.shown.is_some(), "the former one shown meanwhile");

        // Without the same tile again, more than a minute later: nothing more to say
        tasks.arrived(asked()[1], flows(true));
        assert_eq!(layer.follow(&mut tasks, &camera, 90_000.0).to_say, None);
        layer.follow(&mut tasks, &camera, 92_000.0);
        assert_eq!(asked().len(), 3);

        tasks.arrived(asked()[2], flows(false));
        layer.follow(&mut tasks, &camera, 92_010.0);
        layer.follow(&mut tasks, &camera, 200_000.0);
        assert_eq!(asked().len(), 3, "whole: kept");
    }

    #[test]
    fn a_square_has_8_to_1024_cells_a_side_whatever_its_sizes() {
        let sides = |size: f64, cell: f64| {
            Streets {
                size,
                cell,
                ..Streets::default()
            }
            .cells_a_side()
        };

        assert_eq!(sides(1200.0, 4.0), 300);
        assert_eq!((sides(10.0, 4.0), sides(1200.0, 0.0)), (8, 1024));
        assert_eq!(sides(0.0, 0.0), 8);
    }

    #[test]
    fn a_failed_square_asks_for_its_frame_at_every_step_until_then() {
        let gpu = isard_rhi::memory::Numbers::default();
        let mut tasks = HostedTasks::default();
        let mut layer = layer(&mut tasks);
        let street = Camera::new(2.3, 48.8, 16.0);
        let mut wake = |now| {
            let layers = std::iter::once(&mut layer as &mut dyn std::any::Any);

            crate::fields::step::advance(layers, &mut tasks, (&gpu, &street, now)).wake_at
        };

        assert_eq!(wake(0.0), Some(1000.0), "failed: no host");
        // A host may have dropped the frame asked for first, for an earlier one of another layer
        assert_eq!(wake(80.0), Some(1000.0));
    }

    #[test]
    fn below_street_level_the_particles_neither_move_nor_ask_for_a_frame() {
        let gpu = isard_rhi::memory::Numbers::default();
        let mut tasks = HostedTasks::default();
        let mut layer = layer(&mut tasks);
        let mut camera = Camera::new(2.3376, 48.8606, 16.0);
        // A wind of 1 m/s towards the east over the view and well past it
        let field = |u: f32, v: f32| FlowField {
            width: 2,
            height: 2,
            u: vec![u; 4],
            v: vec![v; 4],
            bounds: [2.3, 48.8, 2.4, 48.9],
        };

        camera.width = 800.0;
        camera.height = 600.0;
        layer.flow.set_basis(field(1.0, 0.0), field(0.0, 1.0));
        layer.flow.set_weights(1.0, 0.0);
        layer.flow.set_playing(true);
        assert!(layer.advance(&gpu, 0.0, &camera));
        assert!(layer.advance(&gpu, 20.0, &camera));

        let ring = layer.flow.trails.flow.ring();

        camera.zoom = 12.0;
        assert!(!layer.advance(&gpu, 40.0, &camera));
        assert!(!layer.advance(&gpu, 60.0, &camera));
        assert_eq!(layer.flow.trails.flow.ring(), ring);

        // Back at street level, they move again
        camera.zoom = 16.0;
        assert!(layer.advance(&gpu, 80.0, &camera));
    }

    #[test]
    fn a_flow_with_no_value_in_view_asks_for_no_frame() {
        let gpu = isard_rhi::memory::Numbers::default();
        let mut tasks = HostedTasks::default();
        let mut layer = layer(&mut tasks);
        let mut camera = Camera::new(2.3376, 48.8606, 16.0);

        camera.width = 800.0;
        camera.height = 600.0;
        layer.flow.set_basis(no_field(0.5, 0.5), no_field(0.5, 0.5));
        layer.flow.set_playing(true);
        assert!(!layer.flow.advance(&gpu, 0.0, &camera));
        assert!(!layer.flow.advance(&gpu, 20.0, &camera));
    }

    #[test]
    fn a_square_is_read_from_the_deepest_level_of_few_enough_tiles() {
        // 1 200 m at 48.86° north: 0.0000455 of the world, 12 tiles of level 18 across, 6 of level 17
        let half = 1200.0 / 2.0 / (40_075_016.686 * 48.86_f64.to_radians().cos());
        let square = [0.5 - half, 0.344 - half, 0.5 + half, 0.344 + half];

        assert_eq!([14, 17, 18].map(|deepest| level_over(square, deepest)), [14, 17, 17]);
        assert!(tiles_over(square, 17).len() <= MAX_TILES && tiles_over(square, 18).len() > MAX_TILES);
    }
}
