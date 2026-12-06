//! The frames profiled on a scripted camera path, the moves of `bun run profile` (`scripts/perf/profile.ts`) so that the
//! native map and the same map in a browser are measured alike: once loaded, a pan of a third of the screen, a zoom
//! out of three levels and back, a turn of 60°, a tilt of 15°, back to the start, each eased by the navigation as the page's `easeTo`. Per
//! phase: the frames a second and their intervals, the main thread's CPU time a frame in the engine's `render` (what
//! the page's 'render' event measures) and in the whole frame (the tasks, the uploads, the frame), its GPU time (the
//! timestamps of its parts, `setGpuTiming`, summed by part within a frame as `map.gpuTimings` sums them). CPU time,
//! not wall time: the frame waits for the display's next image in `render` (vsync), which costs the thread nothing.
//! Printed, then the application quits.

use super::target::MapTarget;
use isard_geodesy::crs::lon_lat;
use isard_map::navigation::Movement;
use isard_map::navigation::flight::{Easing, Pose};
use std::fmt::Write as _;

/// What a camera is set with: longitude, latitude, zoom, pitch, bearing
type Camera = [f64; 5];

/// A phase: its name, what it changes of the camera at its start, its duration (ms)
type Move = (&'static str, fn(Camera, Camera, Option<[f64; 2]>) -> Camera, f64);

/// The moves, relative to the camera when loaded (`start`) and the one before (`camera`); `across`: the ground a
/// third of the screen right of the center
const MOVES: [Move; 6] = [
    (
        "pan",
        |_, c, across| across.map_or(c, |[lon, lat]| [lon, lat, c[2], c[3], c[4]]),
        2000.0,
    ),
    ("zoom out", |s, c, _| [c[0], c[1], s[2] - 3.0, c[3], c[4]], 2000.0),
    ("zoom in", |s, c, _| [c[0], c[1], s[2], c[3], c[4]], 2000.0),
    ("turn", |s, c, _| [c[0], c[1], c[2], c[3], s[4] + 60.0], 2000.0),
    (
        "tilt",
        |s, c, _| [c[0], c[1], c[2], (s[3] + 15.0).min(70.0), c[4]],
        1500.0,
    ),
    ("back", |s, _, _| s, 2500.0),
];
/// Milliseconds after a move before the next (the page's script waits as long)
const SETTLE_MS: f64 = 150.0;

/// A frame measured
struct Frame {
    /// Since the frame before (ms)
    gap: f64,
    /// The main thread's CPU time in the engine's `render` (ms)
    render: f64,
    /// Its CPU time in the whole frame (ms)
    whole: f64,
    /// The GPU's parts of the last frame measured, if new: code, layer id, ms
    gpu: Option<Vec<[f64; 3]>>,
}

/// The profile under way
pub struct Profile {
    /// When the moves start (ms)
    start_at: f64,
    start: Option<Camera>,
    camera: Camera,
    phase: usize,
    phase_at: f64,
    last: Option<f64>,
    /// The number of the last frame the GPU timed
    last_gpu: Option<u64>,
    frames: Vec<Frame>,
    phases: Vec<(&'static str, Vec<Frame>)>,
    /// Whether the GPU's timestamps are read, once asked for
    gpu: Option<bool>,
}

impl Profile {
    /// The moves starting `wait` ms after `now` (the map loading meanwhile)
    pub fn new(now: f64, wait: f64) -> Self {
        Self {
            start_at: now + wait,
            start: None,
            camera: [0.0; 5],
            phase: 0,
            phase_at: 0.0,
            last: None,
            last_gpu: None,
            frames: Vec::new(),
            phases: Vec::new(),
            gpu: None,
        }
    }

    /// Before a frame: the camera where the moves put it at `now`. Whether the profile goes on (a frame asked for)
    pub fn step(&mut self, engine: &mut impl MapTarget, now: f64, size: (f64, f64)) -> bool {
        // Timed while the map loads already: the first frames of the moves have their times
        if self.gpu.is_none() {
            self.gpu = Some(engine.set_gpu_timing(true));
        }
        if now < self.start_at {
            return true;
        }

        let start = *self.start.get_or_insert_with(|| {
            let camera = current(engine);

            self.camera = camera;
            camera
        });

        if self.last.is_none() {
            self.begin(engine, now, start, size);
        }

        let (_, _, duration) = MOVES[self.phase];

        if now - self.phase_at >= duration + SETTLE_MS {
            self.phases
                .push((MOVES[self.phase].0, std::mem::take(&mut self.frames)));
            self.phase += 1;
            if self.phase == MOVES.len() {
                return false;
            }
            self.begin(engine, now, start, size);
        }

        true
    }

    /// A phase starts: its camera's target
    fn begin(&mut self, engine: &mut impl MapTarget, now: f64, start: Camera, (width, height): (f64, f64)) {
        let across = engine
            .ground_mercator(width * 0.66, height * 0.5)
            .map(|m| lon_lat(m).to_array());
        let (_, change, duration) = MOVES[self.phase];
        let [lon, lat, zoom, pitch, bearing] = change(start, self.camera, across);

        self.camera = [lon, lat, zoom, pitch, bearing];
        // Eased by the navigation, as the page's `easeTo`
        engine.move_to(
            Pose {
                lon,
                lat,
                zoom,
                pitch,
                bearing,
            },
            Movement::Ease {
                duration,
                easing: Easing::EaseOut,
            },
        );
        self.phase_at = now;
        self.last = Some(now);
    }

    /// After a frame: its CPU times (ms)
    pub fn frame(&mut self, engine: &impl MapTarget, now: f64, render: f64, whole: f64) {
        let Some(last) = self.last.replace(now) else {
            return;
        };
        let timings = engine.gpu_timings();
        let gpu = timings
            .first()
            .map(|&f| f as u64)
            .filter(|&f| self.last_gpu != Some(f))
            .map(|f| {
                self.last_gpu = Some(f);
                timings[1..].as_chunks::<3>().0.to_vec()
            });

        self.frames.push(Frame {
            gap: now - last,
            render,
            whole,
            gpu,
        });
    }

    /// The table, as `bun run profile` prints it
    pub fn report(&self, label: &str) -> String {
        let mut out = format!(
            "{label}{}\n  phase       fps   frame p50/p95 ms   CPU render p50/p95   CPU frame p50/p95   GPU p50/p95 ms  GPU ms/s\n",
            if self.gpu == Some(true) {
                ""
            } else {
                " (no GPU timing: no timestamps)"
            }
        );

        for (name, frames) in &self.phases {
            // The first frame of a phase ends the one before
            let frames = frames.get(1..).unwrap_or_default();
            let gaps: Vec<f64> = frames.iter().map(|f| f.gap).collect();
            let seconds = gaps.iter().sum::<f64>() / 1000.0;
            let gpu: Vec<f64> = frames
                .iter()
                .filter_map(|f| f.gpu.as_ref())
                .map(|parts| parts.iter().map(|p| p[2]).sum())
                .collect();
            let _ = writeln!(
                out,
                "  {name:<10} {:>4.0} {:>18} {:>20} {:>19} {:>16} {:>9.0}",
                gaps.len() as f64 / seconds.max(1e-3),
                spread(&gaps),
                spread(&frames.iter().map(|f| f.render).collect::<Vec<_>>()),
                spread(&frames.iter().map(|f| f.whole).collect::<Vec<_>>()),
                spread(&gpu),
                gpu.iter().sum::<f64>() / seconds.max(1e-3),
            );
        }

        out + &self.parts()
    }

    /// The GPU's parts, their mean over the frames measured, the costliest first
    fn parts(&self) -> String {
        let mut parts: Vec<(String, Vec<f64>)> = Vec::new();

        for frame in self.phases.iter().flat_map(|(_, f)| f).filter_map(|f| f.gpu.as_ref()) {
            // A part's passes in a frame summed, as `map.gpuTimings` sums them
            let mut summed: Vec<(String, f64)> = Vec::new();

            for part in frame {
                let name = match part[0] as u32 {
                    0 => "backdrop".to_owned(),
                    1 => "ground".to_owned(),
                    2 => format!("layer {}", part[1]),
                    3 => "shadows".to_owned(),
                    // The frame's whole, a backend timing its command buffers alone (Metal)
                    8 => "frame".to_owned(),
                    code => format!("part {code}"),
                };

                match summed.iter_mut().find(|(n, _)| *n == name) {
                    Some((_, ms)) => *ms += part[2],
                    None => summed.push((name, part[2])),
                }
            }
            for (name, ms) in summed {
                match parts.iter_mut().find(|(n, _)| *n == name) {
                    Some((_, all)) => all.push(ms),
                    None => parts.push((name, vec![ms])),
                }
            }
        }

        let mean = |ms: &[f64]| ms.iter().sum::<f64>() / ms.len() as f64;

        parts.sort_by(|a, b| mean(&b.1).total_cmp(&mean(&a.1)));
        if parts.is_empty() {
            return String::new();
        }

        let list: Vec<String> = parts.iter().map(|(n, ms)| format!("{n} {:.1}", mean(ms))).collect();

        format!("  GPU by part, mean ms: {}\n", list.join(", "))
    }
}

/// The camera as the engine has it
fn current(engine: &impl MapTarget) -> Camera {
    let camera = engine.camera_as_moved();
    let center = lon_lat(camera.center);

    [center.x, center.y, camera.zoom, camera.pitch, camera.bearing]
}

/// The median and the 95th percentile of some values, formatted
fn spread(values: &[f64]) -> String {
    let mut sorted: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();

    sorted.sort_by(f64::total_cmp);

    let at = |p: f64| sorted[((sorted.len() as f64 * p) as usize).min(sorted.len() - 1)];

    if sorted.is_empty() {
        "–".to_owned()
    } else {
        format!("{:.1}/{:.1}", at(0.5), at(0.95))
    }
}
