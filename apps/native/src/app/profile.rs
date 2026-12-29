//! The frames profiled on a scripted camera path, the moves of `bun run profile` (`scripts/perf/profile.ts`) so that the
//! native map and the same map in a browser are measured alike: once loaded, a pan of a sixth of the screen, a zoom
//! out of three levels and back, a turn of 60°, a tilt of 15°, back to the start, each eased by the navigation as the page's `easeTo`. Per
//! phase: the frames a second and their intervals, the main thread's CPU time a frame in the engine's `render` (what
//! the page's 'render' event measures) and in the whole frame (the tasks, the uploads, the frame), its GPU time (the
//! timestamps of its parts, `setGpuTiming`, summed by part within a frame as `map.gpuTimings` sums them). CPU time,
//! not wall time: the frame waits for the display's next image in `render` (vsync), which costs the thread nothing.
//! Printed, then the application quits.

use super::backend::NativeBackend;
use super::native_map::NativeMap;
use isard_geodesy::crs::lon_lat;
use isard_graphic_engine::renderer::graph::timed;
use isard_map::camera::Pose;
use isard_map::navigation::Movement;
use isard_map::navigation::flight::Easing;

/// A phase: its name, what it changes of the camera at its start, its duration (ms)
type Move = (&'static str, fn(Pose, Pose, Option<[f64; 2]>) -> Pose, f64);

/// The moves, relative to the camera when loaded (`start`) and the one before (`camera`); `across`: the ground a
/// sixth of the screen right of the center (`begin`)
const MOVES: [Move; 6] = [
    (
        "pan",
        |_, c, across| across.map_or(c, |[lon, lat]| Pose { lon, lat, ..c }),
        2000.0,
    ),
    (
        "zoom out",
        |s, c, _| Pose {
            zoom: s.zoom - 3.0,
            ..c
        },
        2000.0,
    ),
    ("zoom in", |s, c, _| Pose { zoom: s.zoom, ..c }, 2000.0),
    (
        "turn",
        |s, c, _| Pose {
            bearing: s.bearing + 60.0,
            ..c
        },
        2000.0,
    ),
    (
        "tilt",
        |s, c, _| Pose {
            pitch: tilted(s.pitch),
            ..c
        },
        1500.0,
    ),
    ("back", |s, _, _| s, 2500.0),
];
/// The camera's highest pitch, degrees (the map's `maxPitch`)
const MAX_PITCH: f64 = 70.0;

/// The pitch the tilt goes to from `pitch`: 15° more, up to the camera's limit; 15° less from the limit itself, where
/// the camera would not move
fn tilted(pitch: f64) -> f64 {
    if pitch >= MAX_PITCH {
        pitch - 15.0
    } else {
        (pitch + 15.0).min(MAX_PITCH)
    }
}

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
    start: Option<Pose>,
    camera: Pose,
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
            camera: Pose {
                lon: 0.0,
                lat: 0.0,
                zoom: 0.0,
                pitch: 0.0,
                bearing: 0.0,
            },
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
    pub fn step(&mut self, map: &mut NativeMap<impl NativeBackend>, now: f64, size: (f64, f64)) -> bool {
        // Timed while the map loads already: the first frames of the moves have their times
        if self.gpu.is_none() {
            self.gpu = Some(map.backend.set_measured(true));
        }
        if now < self.start_at {
            return true;
        }

        let Some(start) = self.start else {
            let start = Pose::of(&map.camera_as_moved());

            (self.start, self.camera) = (Some(start), start);
            self.begin(map, now, start, size);

            return true;
        };

        let (_, _, duration) = MOVES[self.phase];

        if now - self.phase_at >= duration + SETTLE_MS {
            self.phases
                .push((MOVES[self.phase].0, std::mem::take(&mut self.frames)));
            self.phase += 1;
            if self.phase == MOVES.len() {
                return false;
            }
            self.begin(map, now, start, size);
        }

        true
    }

    /// A phase starts: its camera's target
    fn begin(&mut self, map: &mut NativeMap<impl NativeBackend>, now: f64, start: Pose, (width, height): (f64, f64)) {
        let across = map
            .ground_mercator(width * 0.66, height * 0.5)
            .map(|m| lon_lat(m).to_array());
        let (_, change, duration) = MOVES[self.phase];
        self.camera = change(start, self.camera, across);
        // Eased by the navigation, as the page's `easeTo`
        map.move_to(
            self.camera,
            Movement::Ease {
                duration,
                easing: Easing::EaseOut,
            },
        );
        self.phase_at = now;
        self.last = Some(now);
    }

    /// After a frame: its CPU times (ms). The frames drawn while the map loads, before the moves, are not measured
    pub fn frame(&mut self, map: &NativeMap<impl NativeBackend>, now: f64, render: f64, whole: f64) {
        let Some(last) = self.last.filter(|_| self.start.is_some()) else {
            return;
        };

        self.last = Some(now);

        let timings = map.backend.measured();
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
            // A phase's first frame is drawn at its start: its interval is 0
            let frames = frames.get(1..).unwrap_or_default();
            let gaps: Vec<f64> = frames.iter().map(|f| f.gap).collect();
            let seconds = gaps.iter().sum::<f64>() / 1000.0;
            let gpu: Vec<f64> = frames
                .iter()
                .filter_map(|f| f.gpu.as_ref())
                .map(|parts| parts.iter().map(|p| p[2]).sum())
                .collect();
            let row = format!(
                "  {name:<10} {:>4.0} {:>18} {:>20} {:>19} {:>16} {:>9.0}\n",
                gaps.len() as f64 / seconds.max(1e-3),
                spread(&gaps),
                spread(&frames.iter().map(|f| f.render).collect::<Vec<_>>()),
                spread(&frames.iter().map(|f| f.whole).collect::<Vec<_>>()),
                spread(&gpu),
                gpu.iter().sum::<f64>() / seconds.max(1e-3),
            );

            out += &row;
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
                    timed::BACKDROP => "backdrop".to_owned(),
                    timed::GROUND => "ground".to_owned(),
                    timed::LAYER => format!("layer {}", part[1]),
                    timed::SHADOWS => "shadows".to_owned(),
                    timed::PANORAMA => "panorama".to_owned(),
                    timed::VIEWSHED => "viewshed".to_owned(),
                    timed::PROJECTORS => "projectors".to_owned(),
                    timed::EFFECTS => "effects".to_owned(),
                    timed::WHOLE_FRAME => "frame".to_owned(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use isard_rhi::wgpu::frame::Wgpu;

    #[test]
    fn the_moves_start_once_the_map_has_loaded() {
        let mut map = match NativeMap::<Wgpu>::headless((80, 60), 1.0) {
            Ok(map) => map,
            Err(error) => return eprintln!("skipped: nothing to draw natively with ({error})"),
        };
        let size = (80.0, 60.0);
        let mut profile = Profile::new(0.0, 1000.0);

        // The frames of the loading are neither moved nor measured
        for now in [0.0, 500.0, 900.0] {
            assert!(profile.step(&mut map, now, size));
            profile.frame(&map, now, 1.0, 1.0);
        }
        assert!(profile.start.is_none() && profile.frames.is_empty());

        // The pan starts when the wait ends, and lasts its 2 s from there
        assert!(profile.step(&mut map, 1000.0, size));
        assert_eq!((profile.phase, profile.phase_at), (0, 1000.0));
        profile.frame(&map, 1000.0, 1.0, 1.0);
        assert!(profile.step(&mut map, 2900.0, size));
        assert_eq!(profile.phase, 0);
        assert!(profile.step(&mut map, 3200.0, size));
        assert_eq!((profile.phase, profile.phase_at), (1, 3200.0));
    }

    #[test]
    fn the_tilt_moves_the_camera_from_any_pitch() {
        assert_eq!((tilted(40.0), tilted(60.0), tilted(70.0)), (55.0, 70.0, 55.0));
    }
}
