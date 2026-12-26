//! Domain · fields — the wind through a city's streets (`map.addStreetWind`): the layer (`StreetWindLayer`), which
//! follows the view with a square of streets around it, and the square solved away from the page's thread through
//! the `Tasks` port.
//!
//! A task's input is a square of the map (`StreetWindTask`: the basemap's style, the layers of buildings in its
//! tiles, the square in Mercator, its grid of cells). Its function loads the style to find the vector tiles, downloads
//! those over the square through the `Fetch` port, reads their buildings (`mvt`), lays them on the
//! square's cells and solves the flow round them for a wind towards the east and one towards the north
//! (`isard_analysis::street_wind`), given back as words (`to_words`, read back by `flows_from_words`). The layer mixes
//! the two by the wind far away (`set_wind`): a new wind needs no new solution.

use super::layer::FlowLayer;
use super::wind::FlowField;
use crate::maplibre_style::load::{NoArchives, StyleInput, load_style};
use crate::mvt::{self, GeometryType};
use isard_graphic_engine::renderer::graph::Layering;
use isard_graphic_engine::renderer::graph::Listed;
use isard_map::camera::Camera;
use isard_map::map::layer::FrameScene;
use isard_rhi::memory::Gpu;
use isard_system::{Fetch, HostedTasks, IntoBytes, Output, Priority, Request, Task, next_task_id};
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
    /// The wind towards the east's
    pub east: (Vec<f32>, Vec<f32>),
    /// The wind towards the north's
    pub north: (Vec<f32>, Vec<f32>),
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

    /// The task in bytes, for the `Tasks` port: its fields in order, numbers as f64, texts after their length (u32),
    /// little-endian
    #[must_use]
    pub fn to_bytes(&self) -> Box<[u8]> {
        let mut out = Vec::new();
        let text = |out: &mut Vec<u8>, text: &str| {
            out.extend_from_slice(&(text.len() as u32).to_le_bytes());
            out.extend_from_slice(text.as_bytes());
        };
        let number = |out: &mut Vec<u8>, x: f64| out.extend_from_slice(&x.to_le_bytes());

        text(&mut out, &self.style);
        number(&mut out, self.layers.len() as f64);
        for layer in &self.layers {
            text(&mut out, layer);
        }
        for bound in self.bounds {
            number(&mut out, bound);
        }
        number(&mut out, f64::from(self.size.0));
        number(&mut out, f64::from(self.size.1));
        number(&mut out, f64::from(self.iterations));
        out.into()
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
        let size = (read.number()? as u32, read.number()? as u32);
        let iterations = read.number()? as u32;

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
/// downloaded at their deepest level, their buildings laid on its cells, the flows solved, given back in words
/// (`to_words`). A tile with nothing there holds no building
///
/// # Errors
///
/// `input` is not a task's, the style does not load, a download failed, or a tile does not decode
pub async fn download_and_solve<F: Fetch<Body: IntoBytes>>(fetch: &F, input: &[u8]) -> Output {
    let task = StreetWindTask::from_bytes(input)?;
    let style = load_style(fetch, &NoArchives, StyleInput::Url(&task.style))
        .await
        .map_err(|e| e.to_string())?;
    let z = u32::from(style.max_zoom);
    let mut rings = Rings::default();

    for (column, row) in tiles_over(task.bounds, z) {
        let url = tile_url(&style.tiles, z, column, row);
        let Some(body) = fetch.fetch(&Request::new(url)).await.map_err(|e| e.to_string())? else {
            continue;
        };

        rings.add_tile(&task, z, (column, row), &body.into_bytes())?;
    }

    Ok(to_words(&solve(&task, &rings)))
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

/// The URL of a tile: its column brought back into the world's
#[must_use]
pub fn tile_url(template: &str, z: u32, column: i64, row: u32) -> String {
    let n = 1_i64 << z;

    template
        .replace("{z}", &z.to_string())
        .replace("{x}", &column.rem_euclid(n).to_string())
        .replace("{y}", &row.to_string())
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
            let (types, lists, features) = (
                layer.geometry_types(),
                layer.point_list_start(),
                layer.feature_list_start(),
            );

            for (feature, kind) in types.iter().enumerate() {
                if *kind != GeometryType::Polygon {
                    continue;
                }

                let (first, end) = (features[feature] as usize, features[feature + 1] as usize);
                let ring = |list: usize| &layer.points()[lists[list] as usize..lists[list + 1] as usize];
                let mut list = first;

                // A ring turning clockwise on screen starts a polygon, the others are its holes (the vector tile
                // specification); a ring of no area is left out
                while list < end {
                    let polygon = list;

                    list += 1;
                    while list < end && signed_area(ring(list)) <= 0 {
                        list += 1;
                    }

                    let rings: Vec<&[[i32; 2]]> = (polygon..list)
                        .map(ring)
                        .filter(|points| signed_area(points) != 0)
                        .collect();
                    let (mut min, mut max) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);

                    for &point in rings.iter().flat_map(|points| points.iter()) {
                        let (x, y) = mercator(point);

                        (min, max) = ([min[0].min(x), min[1].min(y)], [max[0].max(x), max[1].max(y)]);
                    }
                    if rings.is_empty() || max[0] < x0 || min[0] > x1 || max[1] < y0 || min[1] > y1 {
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

/// Twice a ring's signed area in tile units: positive when it turns clockwise on screen (y down), an exterior ring
fn signed_area(points: &[[i32; 2]]) -> i64 {
    let n = points.len();

    (0..n)
        .map(|i| {
            let ([x0, y0], [x1, y1]) = (points[i], points[(i + 1) % n]);

            i64::from(x0) * i64::from(y1) - i64::from(x1) * i64::from(y0)
        })
        .sum()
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
    }
}

/// The flows in words: the count of cells, then the four arrays of f32 (east u, east v, north u, north v), two values
/// a word
#[must_use]
pub fn to_words(flows: &StreetFlows) -> Box<[u64]> {
    let cells = flows.east.0.len();
    let values = [&flows.east.0, &flows.east.1, &flows.north.0, &flows.north.1]
        .into_iter()
        .flat_map(|array| array.iter().copied().chain((cells % 2 == 1).then_some(0.0)));
    let mut words = vec![cells as u64];
    let mut pair = None;

    for value in values {
        match pair.take() {
            None => pair = Some(value),
            Some(low) => words.push(u64::from(f32::to_bits(low)) | (u64::from(value.to_bits()) << 32)),
        }
    }

    words.into()
}

/// The flows of a task's words (`to_words`)
///
/// # Errors
///
/// Words cut short or not made by `to_words`
pub fn flows_from_words(words: &[u64]) -> Result<StreetFlows, String> {
    let cut = || "a street wind task's words: cut short".to_owned();
    let (&cells, words) = words.split_first().ok_or_else(cut)?;
    let cells = usize::try_from(cells).map_err(|_| cut())?;
    let per_array = cells.div_ceil(2);

    if words.len() != per_array * 4 {
        return Err(cut());
    }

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
    /// Side of a cell of its grid, metres (default 4): smaller, the narrow streets better seen, longer to solve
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
}

/// Pause before a square that failed is asked for again (ms)
const RETRY_FIRST_MS: f64 = 1000.0;

/// Longest pause before a square that failed again and again is asked for again (ms)
const RETRY_MAX_MS: f64 = 30_000.0;

/// The Earth's circumference at the equator in Web Mercator, metres
const EARTH_METRES: f64 = 40_075_016.686;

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
    /// The square shown or asked for; none below street level
    square: Option<Square>,
    /// The task solving it, until its flows arrive
    asked: Option<u32>,
    /// After a failure, no square asked for before this time (ms, the host's clock)
    retry_at: f64,
    /// The pause after the next failure (ms), doubled by each
    wait: f64,
}

impl StreetWindLayer {
    /// The street wind of `flow`, its streets not given yet (`set_streets`)
    #[must_use]
    pub fn new(flow: FlowLayer) -> Self {
        Self {
            flow,
            streets: Streets::default(),
            wind: (0.0, 0.0),
            square: None,
            asked: None,
            retry_at: f64::NEG_INFINITY,
            wait: RETRY_FIRST_MS,
        }
    }

    /// Where it reads its buildings and how it solves them: the square solved again at the next frame
    pub fn set_streets(&mut self, streets: Streets, tasks: &mut HostedTasks) {
        self.cancel(tasks);
        self.square = None;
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

    /// When the square that failed is asked for again (ms, the host's clock): a frame is due then though nothing
    /// moves. Minus infinity when none failed
    #[must_use]
    pub const fn retry_at(&self) -> f64 {
        self.retry_at
    }

    /// Its step for the view of `camera` at `now` (ms, the host's clock): the flows of the square solved shown once
    /// they arrived, a new square asked for when the view left the middle of the last one, none below street level.
    /// Whether what it shows changed
    ///
    /// # Errors
    ///
    /// The square was not solved (a download failed, no host to solve it on): asked for again a while later, the
    /// longer after each failure
    pub fn follow(&mut self, tasks: &mut HostedTasks, camera: &Camera, now: f64) -> Result<bool, String> {
        let mut changed = false;

        if let Some(output) = self.asked.and_then(|id| tasks.take(id)) {
            self.asked = None;
            match output.and_then(|words| flows_from_words(&words)) {
                Ok(flows) => {
                    self.show(flows);
                    self.wait = RETRY_FIRST_MS;
                    changed = true;
                }
                Err(error) => return Err(self.failed(&error, now)),
            }
        }

        let (x, y) = (camera.center.x, camera.center.y);

        if !self.at_street_level(camera) {
            if self.square.take().is_some() {
                self.cancel(tasks);
                let none = no_field(x, y);

                self.flow.set_basis(none.clone(), none);
                changed = true;
            }
            return Ok(changed);
        }

        // Half the square in Mercator, at the view's latitude
        let half = self.streets.size / 2.0 / (EARTH_METRES * latitude(y).to_radians().cos());

        if let Some(Square {
            bounds: [west, north, east, south],
            ..
        }) = self.square
            && (x - f64::midpoint(west, east)).abs() < half / 3.0
            && (y - f64::midpoint(north, south)).abs() < half / 3.0
        {
            return Ok(changed);
        }
        if now < self.retry_at {
            return Ok(changed);
        }

        let sides = (self.streets.size / self.streets.cell).round().max(8.0) as u32;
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
        if let Err(error) = tasks.start(task.task(id)) {
            return Err(self.failed(&error, now));
        }
        self.asked = Some(id);
        self.square = Some(square);

        Ok(changed)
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
        let bounds = [longitude(west), latitude(south), longitude(east), latitude(north)];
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
    }

    /// The task in flight no longer wanted
    fn cancel(&mut self, tasks: &mut HostedTasks) {
        if let Some(id) = self.asked.take() {
            tasks.cancel(id);
        }
    }

    /// A square failed: asked for again after a pause, doubled for the next failure; the error said
    fn failed(&mut self, error: &str, now: f64) -> String {
        self.square = None;
        self.retry_at = now + self.wait;
        self.wait = (self.wait * 2.0).min(RETRY_MAX_MS);

        format!("the streets' wind not computed, tried again: {error}")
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
    let (lon, lat) = (longitude(x), latitude(y));

    FlowField {
        width: 2,
        height: 2,
        u: vec![f32::NAN; 4],
        v: vec![f32::NAN; 4],
        bounds: [lon, lat, lon + 1e-4, lat + 1e-4],
    }
}

/// The longitude of Mercator's `x` (0 to 1), degrees
fn longitude(x: f64) -> f64 {
    x * 360.0 - 180.0
}

/// The latitude of Mercator's `y` (0 to 1, down), degrees
fn latitude(y: f64) -> f64 {
    (std::f64::consts::PI * (1.0 - 2.0 * y)).sinh().atan().to_degrees()
}

/// A task's fields read back in `to_bytes`' order
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8], String> {
        let (taken, rest) = self
            .0
            .split_at_checked(length)
            .ok_or_else(|| "a street wind task: cut short".to_owned())?;

        self.0 = rest;

        Ok(taken)
    }

    fn number(&mut self) -> Result<f64, String> {
        let bytes = self.take(8)?;

        Ok(f64::from_le_bytes(bytes.try_into().unwrap_or_default()))
    }

    fn count(&mut self) -> Result<usize, String> {
        Ok(self.number()? as usize)
    }

    fn text(&mut self) -> Result<String, String> {
        let length = u32::from_le_bytes(self.take(4)?.try_into().unwrap_or_default()) as usize;

        String::from_utf8(self.take(length)?.to_vec()).map_err(|e| format!("a street wind task: {e}"))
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
    fn a_column_past_the_antimeridian_asks_for_the_world_s_tile() {
        assert_eq!(tile_url("{z}/{x}/{y}", 2, -1, 3), "2/3/3");
        assert_eq!(tile_url("{z}/{x}/{y}", 2, 5, 0), "2/1/0");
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
        };

        assert_eq!(flows_from_words(&to_words(&flows)), Ok(flows));
        assert!(flows_from_words(&[3, 0]).is_err());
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
        let mut layer = StreetWindLayer::new(FlowLayer::new(&gpu, 4096, 4).unwrap());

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

        assert_eq!(layer.follow(&mut tasks, &camera, 0.0), Ok(false));
        assert!(layer.solving());
        assert_eq!(held.0.borrow().0.len(), 1);

        // A few metres away: the same square
        camera.center.x += 1e-7;
        layer.follow(&mut tasks, &camera, 1.0).unwrap();
        assert_eq!(held.0.borrow().0.len(), 1);

        // Half a kilometre away: a new square, the old one's task cancelled
        camera.center.x += 2e-5;
        layer.follow(&mut tasks, &camera, 2.0).unwrap();
        assert_eq!(held.0.borrow().0.len(), 2);
        assert_eq!(held.0.borrow().1.len(), 1);
    }

    #[test]
    fn no_square_below_street_level_and_a_failed_one_is_asked_for_again_later() {
        let mut tasks = HostedTasks::default();
        let mut layer = layer(&mut tasks);

        assert_eq!(layer.follow(&mut tasks, &Camera::new(2.3, 48.8, 12.0), 0.0), Ok(false));
        assert!(!layer.solving());

        // No host: failed, not asked for again before a second
        let street = Camera::new(2.3, 48.8, 16.0);

        assert!(layer.follow(&mut tasks, &street, 0.0).is_err());
        assert_eq!(layer.follow(&mut tasks, &street, 500.0), Ok(false));
        assert!(layer.follow(&mut tasks, &street, 1000.0).is_err());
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
}
