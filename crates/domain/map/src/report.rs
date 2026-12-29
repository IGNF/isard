//! What a map recorded for a few seconds (`GeoMap.report`), read: its frames, their GPU time by part, the main
//! thread's long tasks, the requests by server, and the causes of slowness found in them, each with what to do about
//! it. The page records and gives everything at once, as JSON; a layer is named by its place in the page's list: the
//! layers recorded (`Recording::layers`), then those timed that are not among them (removed or added meanwhile).

use serde::{Deserialize, Serialize};
use std::fmt;

/// Frames further apart than this (ms) were not drawn one after the other: the map stood still between them
const RUN_GAP_MS: f64 = 100.0;
/// Frames slower than this on average (ms, under 40 a second) are slow
const SLOW_FRAME_MS: f64 = 25.0;
/// Frames slower than this on average (ms, under 55 a second) miss the display's rate, taken as 60 Hz: what
/// takes their time holds the map back
const DISPLAY_FRAME_MS: f64 = 18.0;
/// The engine's work on the main thread a frame past which the frames wait on the CPU (ms)
const CPU_FRAME_MS: f64 = 12.0;
/// A server slower than this at its median (ms)
const SLOW_SERVER_MS: f64 = 1000.0;
/// Requests heavier than this at their median (bytes)
const HEAVY_BYTES: f64 = MEGABYTE;
/// Requests to a server from which its pace is judged
const ENOUGH_REQUESTS: u32 = 5;
/// 3D Tiles drawn at once past which the dataset lacks coarse levels
const MANY_TILES: u32 = 400;
/// The share of a frame's time the GPU works past which the frames wait on it: under it, something else holds them
const GPU_BOUND_SHARE: f64 = 0.8;
/// A layer is reported when it takes more than this of the GPU a frame (ms, a quarter of a frame at 60 Hz), and more
/// than this share of all the frame's: making it lighter would show
const COSTLY_LAYER_MS: f64 = 4.0;
const COSTLY_LAYER_SHARE: f64 = 0.4;
/// Frames drawn while nothing changed, past which something asks for them all the time (half a second at 60 Hz)
const STILL_FRAMES: u32 = 30;
/// Raster tiles still waited for at the end of a recording, past which the servers do not follow
const WAITING_TILES: u32 = 60;
/// The share of the memory budget held past which the tiles start to be thrown away and loaded again
const FULL_MEMORY_SHARE: f64 = 0.9;
/// Long tasks are reported past these: the time the longest held the thread (ms, a pause one feels), all of them
/// together; and the longest from which it is severe (half a second without an answer)
const LONG_TASK_MS: f64 = 200.0;
const LONG_TASKS_MS: f64 = 250.0;
const SEVERE_TASK_MS: f64 = 500.0;
const MEGABYTE: f64 = 1_048_576.0;

/// What the page recorded
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Recording {
    frames: Vec<Frame>,
    /// The frames timed on the GPU, none where it cannot
    gpu: Vec<GpuFrame>,
    /// The duration of each long task (ms), absent where the browser does not report them
    long_tasks: Option<Vec<f64>>,
    requests: Vec<Request>,
    layers: Vec<RecordedLayer>,
    memory: Memory,
}

/// A frame drawn: when, the engine's time on the main thread, whether nothing moved nor loaded (ms)
#[derive(Deserialize)]
struct Frame {
    now: f64,
    ms: f64,
    still: bool,
}

#[derive(Deserialize)]
struct GpuFrame {
    parts: Vec<GpuPart>,
}

/// The GPU time of a part of the frame (ms), with its layer's place if it is a layer's
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
struct GpuPart {
    part: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    layer: Option<usize>,
    ms: f64,
}

/// A request done: its bytes and status 0 where the server hides them
#[derive(Deserialize)]
struct Request {
    host: String,
    url: String,
    ms: f64,
    bytes: f64,
    status: u16,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecordedLayer {
    /// Its id in the engine, as the messages name it
    id: u32,
    kind: String,
    /// The tiles a 3D Tiles layer draws
    tiles_drawn: Option<u32>,
    /// The tiles a raster layer waits for
    tiles_waiting: Option<u32>,
}

/// The GPU memory the layers may hold and what they hold (bytes)
#[derive(Deserialize)]
struct Memory {
    budget: f64,
    held: f64,
}

/// What a recording says: the numbers of a `MapReport`, without the layers' handles
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Analysis {
    frames: MapReportFrames,
    #[serde(skip_serializing_if = "Option::is_none")]
    gpu: Option<Gpu>,
    #[serde(skip_serializing_if = "Option::is_none")]
    long_tasks: Option<LongTasks>,
    requests: Requests,
    layers: Vec<LayerTime>,
    limit: MapReportLimit,
    causes: Vec<Cause>,
}

/// The frames a report recorded
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(isard_api, api(interface))]
pub struct MapReportFrames {
    /// How many were drawn
    pub count: u32,
    /// Frames a second while drawn one after the other (from their mean interval: frames alternating between one and
    /// two refreshes count both), 0 if the map stood still
    pub fps: u32,
    /// Between two frames drawn one after the other
    pub interval: MapReportSpread,
    /// The engine's work on the main thread a frame
    pub cpu_ms: MapReportSpread,
    /// Frames drawn with the camera still and nothing loading
    pub still: u32,
}

/// The parts' mean a frame timed (ms), the costliest first
#[derive(Debug, PartialEq, Serialize)]
struct Gpu {
    frames: usize,
    ms: f64,
    parts: Vec<GpuPart>,
}

#[derive(Debug, PartialEq, Serialize)]
struct LongTasks {
    count: usize,
    ms: f64,
    worst: f64,
}

#[derive(Debug, PartialEq, Serialize)]
struct Requests {
    count: usize,
    bytes: f64,
    failed: usize,
    hosts: Vec<MapReportHost>,
}

/// A layer's mean GPU time a frame (ms), where measured; in the order of the layers recorded
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct LayerTime {
    #[serde(skip_serializing_if = "Option::is_none")]
    gpu_ms: Option<f64>,
}

/// Milliseconds: the mean, the median, the 95th percentile, the worst
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[cfg_attr(isard_api, api(interface))]
pub struct MapReportSpread {
    /// The mean
    pub mean: f64,
    /// The median
    pub median: f64,
    /// The 95th percentile
    pub p95: f64,
    /// The worst
    pub worst: f64,
}

/// A server the map fetched from while it recorded: its requests, bytes (0 where it hides them: no
/// `Timing-Allow-Origin`), failures, durations (ms); `wms`: some were WMS `GetMap`
#[derive(Debug, PartialEq, Serialize)]
#[cfg_attr(isard_api, api(interface))]
pub struct MapReportHost {
    /// Its name, with its port if it has one
    pub host: String,
    /// How many requests it was sent
    pub requests: u32,
    /// Their bytes over the network
    pub bytes: f64,
    /// Those that failed
    pub failed: u32,
    /// Their durations
    pub ms: MapReportSpread,
    /// Some were WMS `GetMap`
    pub wms: bool,
}

/// What holds a map back (`MapReport.limit`): `'gpu'`, the frames wait on the GPU; `'main-thread'`, on the engine's
/// work or the page's long tasks; `'network'`, the frames are fine but the data waits on its servers; `'other'`, the
/// frames are slow with neither the GPU nor the main thread busy: the page's own work between frames, the browser
/// slowing the tab down, the machine busy with something else; `'none'`, nothing
#[derive(Debug, PartialEq, Serialize)]
#[cfg_attr(isard_api, api(interface))]
pub struct MapReportLimit {
    /// What it waits on
    #[cfg_attr(isard_api, api(ts = "'gpu' | 'main-thread' | 'network' | 'other' | 'none'"))]
    pub by: &'static str,
    /// It in a sentence, with its numbers
    pub message: String,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "lowercase")]
enum Severity {
    High,
    Medium,
    Low,
}

/// A cause of slowness: what it is, how bad, what to do about it, and its layer's place if it has one
#[derive(Debug, PartialEq, Serialize)]
struct Cause {
    code: &'static str,
    severity: Severity,
    message: String,
    remedy: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    layer: Option<usize>,
}

/// Milliseconds as the messages write them: to the tenth, a half rounded up
struct Ms(f64);

impl fmt::Display for Ms {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ms", tenths(self.0))
    }
}

/// A number to the tenth, a half rounded up (Rust's formatting rounds an exact half to the even digit)
fn tenths(value: f64) -> String {
    let half = (value * 4.0).fract() == 0.0 && (value * 2.0).fract() != 0.0;

    format!("{:.1}", if half { value + 0.01 } else { value })
}

/// Milliseconds to the hundredth
fn hundredths(ms: f64) -> f64 {
    (ms * 100.0).round() / 100.0
}

impl MapReportSpread {
    fn of(values: impl Iterator<Item = f64>) -> Self {
        let mut sorted: Vec<f64> = values.collect();

        sorted.sort_by(f64::total_cmp);

        let count = sorted.len();
        let at = |index: usize| sorted.get(index).copied().unwrap_or(0.0);
        // The nearest-rank percentile: the least value that 95 % of them do not pass
        let p95 = at((count * 95).div_ceil(100).saturating_sub(1));
        // The two middle values' mean, the same one twice for an odd count
        let median = f64::midpoint(at(count.saturating_sub(1) / 2), at(count / 2));

        Self {
            mean: hundredths(sorted.iter().fold(0.0, |sum, v| sum + v) / sorted.len().max(1) as f64),
            median: hundredths(median),
            p95: hundredths(p95),
            worst: hundredths(sorted.last().copied().unwrap_or(0.0)),
        }
    }
}

impl Recording {
    /// A recording from the page's JSON
    ///
    /// # Errors
    ///
    /// When `json` is not a recording
    pub fn from_json(json: &str) -> Result<Self, String> {
        serde_json::from_str(json).map_err(|error| error.to_string())
    }

    /// Reads the recording: its numbers, the causes of slowness (the most severe first), what holds the map back
    #[must_use]
    pub fn analyse(&self) -> Analysis {
        let frames = self.frames();
        let gpu = self.gpu();
        let long_tasks = self.long_tasks.as_ref().map(|tasks| LongTasks {
            count: tasks.len(),
            ms: hundredths(tasks.iter().fold(0.0, |sum, ms| sum + ms)),
            worst: tasks.iter().copied().fold(0.0, f64::max),
        });
        let hosts = self.hosts();
        let layers: Vec<LayerTime> = self
            .layers
            .iter()
            .enumerate()
            .map(|(place, _)| LayerTime {
                gpu_ms: gpu.as_ref().and_then(|gpu| gpu.of_layer(place)),
            })
            .collect();

        let mut causes = frame_causes(&frames, gpu.as_ref());

        causes.extend(self.costly_layers(&frames, gpu.as_ref(), &layers));
        causes.extend(long_tasks.as_ref().and_then(held_thread));
        causes.extend(still_frames(&frames));
        causes.extend(hosts.iter().flat_map(host_causes));
        causes.extend(
            self.layers
                .iter()
                .enumerate()
                .filter_map(|(place, layer)| tiles_cause(place, layer)),
        );
        causes.extend(self.memory.full());
        causes.sort_by_key(|cause| cause.severity);

        Analysis {
            limit: limit_of(&frames, gpu.as_ref(), long_tasks.as_ref(), &hosts, &causes),
            requests: Requests {
                count: self.requests.len(),
                // Not `sum()`, which is -0 without a request
                bytes: self.requests.iter().fold(0.0, |sum, r| sum + r.bytes),
                failed: self.requests.iter().filter(|r| r.failed()).count(),
                hosts,
            },
            frames,
            gpu,
            long_tasks,
            layers,
            causes,
        }
    }

    fn frames(&self) -> MapReportFrames {
        // The intervals of frames drawn one after the other
        let intervals = self
            .frames
            .windows(2)
            .map(|pair| pair[1].now - pair[0].now)
            .filter(|&gap| gap > 0.0 && gap < RUN_GAP_MS);
        let interval = MapReportSpread::of(intervals);

        MapReportFrames {
            count: self.frames.len() as u32,
            fps: if interval.mean > 0.0 {
                (1000.0 / interval.mean).round() as u32
            } else {
                0
            },
            interval,
            cpu_ms: MapReportSpread::of(self.frames.iter().map(|frame| frame.ms)),
            still: self.frames.iter().filter(|frame| frame.still).count() as u32,
        }
    }

    /// The GPU's parts: their mean a frame timed (a frame without the part counts 0)
    fn gpu(&self) -> Option<Gpu> {
        if self.gpu.is_empty() {
            return None;
        }

        let mut parts: Vec<GpuPart> = Vec::new();

        for part in self.gpu.iter().flat_map(|frame| &frame.parts) {
            match parts.iter_mut().find(|p| p.part == part.part && p.layer == part.layer) {
                Some(sum) => sum.ms += part.ms,
                None => parts.push(part.clone()),
            }
        }
        for part in &mut parts {
            part.ms = hundredths(part.ms / self.gpu.len() as f64);
        }

        let ms = hundredths(parts.iter().fold(0.0, |sum, part| sum + part.ms));

        parts.sort_by(|a, b| b.ms.total_cmp(&a.ms));

        Some(Gpu {
            frames: self.gpu.len(),
            ms,
            parts,
        })
    }

    /// The requests by server, the most asked first
    fn hosts(&self) -> Vec<MapReportHost> {
        let mut by_host: Vec<(&str, Vec<&Request>)> = Vec::new();

        for request in &self.requests {
            match by_host.iter_mut().find(|(host, _)| *host == request.host) {
                Some((_, requests)) => requests.push(request),
                None => by_host.push((&request.host, vec![request])),
            }
        }

        let mut hosts: Vec<MapReportHost> = by_host
            .into_iter()
            .map(|(host, requests)| MapReportHost {
                host: host.to_owned(),
                requests: requests.len() as u32,
                bytes: requests.iter().map(|r| r.bytes).sum(),
                failed: requests.iter().filter(|r| r.failed()).count() as u32,
                ms: MapReportSpread::of(requests.iter().map(|r| r.ms)),
                wms: requests.iter().any(|r| is_wms(&r.url)),
            })
            .collect();

        hosts.sort_by_key(|host| std::cmp::Reverse(host.requests));

        hosts
    }

    /// The layers taking most of the GPU's time
    fn costly_layers(&self, frames: &MapReportFrames, gpu: Option<&Gpu>, times: &[LayerTime]) -> Vec<Cause> {
        let Some(gpu) = gpu.filter(|gpu| gpu.ms > 0.0) else {
            return Vec::new();
        };
        let severity = if frames.slow() { Severity::High } else { Severity::Low };

        self.layers
            .iter()
            .zip(times)
            .enumerate()
            .filter_map(|(place, (layer, time))| Some((place, layer, time.gpu_ms?)))
            .filter(|&(_, _, ms)| ms > COSTLY_LAYER_MS && ms > COSTLY_LAYER_SHARE * gpu.ms)
            .map(|(place, layer, ms)| Cause {
                code: "gpu-layer",
                severity,
                message: format!(
                    "the {} layer {} takes {} of the GPU's {} a frame",
                    layer.kind,
                    layer.id,
                    Ms(ms),
                    Ms(gpu.ms)
                ),
                remedy: gpu_remedy(&layer.kind),
                layer: Some(place),
            })
            .collect()
    }
}

impl Request {
    const fn failed(&self) -> bool {
        self.status >= 400
    }
}

/// Whether a request is a WMS `GetMap`: a raster drawn by the server for each tile
fn is_wms(url: &str) -> bool {
    url.to_ascii_lowercase().split(['?', '&']).skip(1).any(|parameter| {
        ["service=wms", "request=getmap"]
            .iter()
            .filter_map(|asked| parameter.strip_prefix(asked))
            .any(|rest| !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_'))
    })
}

impl Gpu {
    /// The time of a layer's parts (ms); None for a layer without a part of its own (a raster, drawn in the ground's)
    fn of_layer(&self, place: usize) -> Option<f64> {
        let own: Vec<f64> = self
            .parts
            .iter()
            .filter(|p| p.layer == Some(place))
            .map(|p| p.ms)
            .collect();

        (!own.is_empty()).then(|| hundredths(own.iter().fold(0.0, |sum, ms| sum + ms)))
    }
}

impl MapReportFrames {
    fn slow(&self) -> bool {
        self.fps > 0 && self.interval.mean > SLOW_FRAME_MS
    }

    /// Under the display's rate: the frames wait on what takes most of their time, the GPU's or the engine's
    fn misses_display_rate(&self) -> bool {
        self.fps > 0 && self.interval.mean > DISPLAY_FRAME_MS
    }
}

impl Memory {
    fn full(&self) -> Option<Cause> {
        (self.budget > 0.0 && self.held > FULL_MEMORY_SHARE * self.budget).then(|| Cause {
            code: "memory-full",
            severity: Severity::Low,
            message: format!(
                "the layers hold {} of the {} MB of GPU memory allowed: tiles are evicted and fetched again",
                (self.held / MEGABYTE).round(),
                (self.budget / MEGABYTE).round()
            ),
            remedy: "a larger budget (GeoMapOptions.memory) on a device that has it, or fewer layers",
            layer: None,
        })
    }
}

/// Slow frames, and what they wait on: the GPU, the engine
fn frame_causes(frames: &MapReportFrames, gpu: Option<&Gpu>) -> Vec<Cause> {
    let mean = frames.interval.mean;
    let slow = frames.slow();
    let gpu_bound = gpu.filter(|gpu| frames.misses_display_rate() && gpu.ms > GPU_BOUND_SHARE * mean);
    let cpu_bound = frames.misses_display_rate() && frames.cpu_ms.median > CPU_FRAME_MS;
    let bound = if slow { Severity::High } else { Severity::Medium };
    let mut causes = Vec::new();

    if slow {
        causes.push(Cause {
            code: "slow-frames",
            severity: if mean > 2.0 * SLOW_FRAME_MS {
                Severity::High
            } else {
                Severity::Medium
            },
            message: format!(
                "{} frames a second (a frame every {} on average, {} at the 95th percentile)",
                frames.fps,
                Ms(mean),
                Ms(frames.interval.p95)
            ),
            remedy: if gpu_bound.is_some() || cpu_bound {
                "see the causes below; the quality steps down by itself with quality: \"auto\""
            } else {
                "neither the GPU nor the engine takes the frames: the page's own work between them (listeners, other \
                 scripts), or the browser slowing the tab down (in the background, on battery)"
            },
            layer: None,
        });
    }
    if let Some(gpu) = gpu_bound {
        causes.push(Cause {
            code: "gpu-bound",
            severity: bound,
            message: format!("the GPU takes {} a frame: the frames wait on it", Ms(gpu.ms)),
            remedy: "lower the quality (setQuality), or lighten the costliest layers below",
            layer: None,
        });
    }
    if cpu_bound {
        causes.push(Cause {
            code: "cpu-bound",
            severity: bound,
            message: format!(
                "the engine works {} a frame on the main thread",
                Ms(frames.cpu_ms.median)
            ),
            remedy: "fewer layers or features changed each frame; work done for each frame by the page (listeners of \
                     move or render) moved to a shader or a worker",
            layer: None,
        });
    }

    causes
}

/// What to do about a layer costly on the GPU, by its kind
fn gpu_remedy(kind: &str) -> &'static str {
    match kind {
        "3d tiles" => "raise its maxScreenSpaceError (coarser tiles), or keep it to a smaller area",
        "point cloud" => "lower its pointBudget or its point size, or raise its maxScreenSpaceError",
        "raster" => "stack fewer raster layers, or drape one composed image",
        "vector tiles" => "draw fewer of its layers at this zoom (minzoom), or simpler geometries",
        "extrusions" => "draw fewer or simpler buildings at this zoom, or turn their shadows off",
        "models" => "use lighter models (fewer triangles, smaller textures), or fewer instances",
        _ => "draw it at fewer zooms, or simplify what it draws",
    }
}

/// The main thread held by long tasks
fn held_thread(tasks: &LongTasks) -> Option<Cause> {
    (tasks.ms > LONG_TASKS_MS || tasks.worst > LONG_TASK_MS).then(|| Cause {
        code: "long-tasks",
        severity: if tasks.worst > SEVERE_TASK_MS {
            Severity::High
        } else {
            Severity::Medium
        },
        message: format!(
            "the main thread was held {} times, {} in all ({} at worst): the map stutters",
            tasks.count,
            Ms(tasks.ms),
            Ms(tasks.worst)
        ),
        remedy: "decode or compute large data in a worker, cut long work of the page's into pieces; GeoJSON of many \
                 features as vector tiles",
        layer: None,
    })
}

/// Frames drawn though nothing changed
fn still_frames(frames: &MapReportFrames) -> Option<Cause> {
    (frames.still > STILL_FRAMES && 2 * frames.still > frames.count).then(|| Cause {
        code: "still-frames",
        severity: Severity::Medium,
        message: format!(
            "{} frames drawn while nothing moved nor loaded: something asks for frames all the time",
            frames.still
        ),
        remedy: "call requestRender only when something changed, not in an animation loop; a layer updated every frame \
                 only while it changes",
        layer: None,
    })
}

impl MapReportHost {
    fn slow(&self) -> bool {
        self.requests >= ENOUGH_REQUESTS && self.ms.median > SLOW_SERVER_MS
    }
}

/// What a server slows down: its pace, its images drawn on request, its failures, its weight
fn host_causes(host: &MapReportHost) -> Vec<Cause> {
    let mut causes = Vec::new();
    let mut found = |code, severity, message, remedy| {
        causes.push(Cause {
            code,
            severity,
            message,
            remedy,
            layer: None,
        });
    };
    let bytes = host.bytes / f64::from(host.requests);

    if host.slow() {
        found(
            "slow-server",
            if host.ms.median > 3.0 * SLOW_SERVER_MS {
                Severity::High
            } else {
                Severity::Medium
            },
            format!(
                "{} answers in {} at its median ({} requests)",
                host.host,
                Ms(host.ms.median),
                host.requests
            ),
            "a server closer or cached (a CDN), tiles made in advance rather than on request",
        );
    }
    if host.wms && host.requests >= ENOUGH_REQUESTS {
        found(
            "wms",
            Severity::Medium,
            format!("{} draws WMS images on request", host.host),
            "the same layer as WMTS (or XYZ tiles) from the same server: tiles made in advance, cached",
        );
    }
    if host.failed >= 3 {
        found(
            "failed-requests",
            Severity::Medium,
            format!("{} of {} requests to {} failed", host.failed, host.requests, host.host),
            "check the URLs, the access (keys, CORS) and the zooms the server has (maxzoom)",
        );
    }
    if host.requests >= ENOUGH_REQUESTS && bytes > HEAVY_BYTES {
        found(
            "heavy-requests",
            Severity::Medium,
            format!("{} sends {} MB a request", host.host, tenths(bytes / MEGABYTE)),
            "compressed data (Draco or meshopt geometry, KTX2 textures, gzip), smaller tiles",
        );
    }

    causes
}

/// Too many 3D Tiles drawn at once, or a raster waiting on its server
fn tiles_cause(place: usize, layer: &RecordedLayer) -> Option<Cause> {
    if let Some(drawn) = layer.tiles_drawn.filter(|&drawn| drawn > MANY_TILES) {
        return Some(Cause {
            code: "many-tiles",
            severity: Severity::Medium,
            message: format!("the 3D Tiles layer {} draws {drawn} tiles at once", layer.id),
            remedy: "the dataset lacks coarse levels of detail (tiles merged as they get far): build it with them; \
                     else raise its maxScreenSpaceError",
            layer: Some(place),
        });
    }

    let waiting = layer.tiles_waiting.filter(|&waiting| waiting > WAITING_TILES)?;

    Some(Cause {
        code: "rasters-waiting",
        severity: Severity::Low,
        message: format!("the raster layer {} waits on {waiting} tiles from its server", layer.id),
        remedy: "a faster server, or fewer raster layers loaded at once",
        layer: Some(place),
    })
}

/// What holds the map back, from its causes and its numbers
fn limit_of(
    frames: &MapReportFrames,
    gpu: Option<&Gpu>,
    long_tasks: Option<&LongTasks>,
    hosts: &[MapReportHost],
    causes: &[Cause],
) -> MapReportLimit {
    let found = |code: &str| causes.iter().any(|cause| cause.code == code);
    let budget = format!("a frame every {}", Ms(frames.interval.mean));
    let engine = Ms(frames.cpu_ms.median);

    if found("gpu-bound") {
        let work = Ms(gpu.map_or(0.0, |gpu| gpu.ms));

        return MapReportLimit {
            by: "gpu",
            message: format!("the GPU: {work} of work for {budget}"),
        };
    }
    if found("cpu-bound") || found("long-tasks") {
        let held = long_tasks
            .filter(|tasks| tasks.ms > 0.0)
            .map(|tasks| format!(", the thread held {} by long tasks", Ms(tasks.ms)))
            .unwrap_or_default();

        return MapReportLimit {
            by: "main-thread",
            message: format!("the main thread: the engine {engine} a frame{held}"),
        };
    }
    if found("slow-frames") {
        let measured = gpu.map_or_else(|| "not measured".to_owned(), |gpu| Ms(gpu.ms).to_string());

        return MapReportLimit {
            by: "other",
            message: format!(
                "neither the GPU ({measured}) nor the engine ({engine}) for {budget}: the page's work between frames, \
                 the browser slowing the tab, or the machine busy elsewhere"
            ),
        };
    }

    let slowest = hosts
        .iter()
        .filter(|host| host.slow())
        .max_by(|a, b| a.ms.median.total_cmp(&b.ms.median));

    if let Some(host) = slowest {
        return MapReportLimit {
            by: "network",
            message: format!(
                "the network: the frames are fine, {} answers in {}",
                host.host,
                Ms(host.ms.median)
            ),
        };
    }
    if found("rasters-waiting") || found("failed-requests") {
        return MapReportLimit {
            by: "network",
            message: "the network: the frames are fine, tiles wait on their servers".to_owned(),
        };
    }

    MapReportLimit {
        by: "none",
        message: if frames.fps > 0 {
            format!("nothing: {} frames a second", frames.fps)
        } else {
            "nothing: the map stood still".to_owned()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_half_is_written_rounded_up() {
        assert_eq!(Ms(12.25).to_string(), "12.3 ms");
        assert_eq!(Ms(12.75).to_string(), "12.8 ms");
        assert_eq!(Ms(8.35).to_string(), "8.3 ms");
    }

    #[test]
    fn the_median_and_the_95th_percentile_are_those_of_statistics() {
        let two = MapReportSpread::of([1000.0, 10.0].into_iter());
        let twenty = MapReportSpread::of((1..=20).map(f64::from));

        assert_eq!(two.median, 505.0);
        assert_eq!((twenty.median, twenty.p95, twenty.worst), (10.5, 19.0, 20.0));
    }
}
