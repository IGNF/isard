//! What the map measures by drawing. A probe is a small view of the solid scene, drawn after the frame; the block of
//! pixels round its middle is read back a frame or two later, and its depth gives where the first surface stands.
//!
//! 1. A question is asked and its last answer returned: the top of what stands at a position (`surface_at`), the relief
//!    as drawn under an observer (`relief_drawn`), what stands between two points (`measure_sight`), and the camera's
//!    own questions (`CameraProbes`).
//! 2. After the frame, the backend draws the view `ProbeQueue::next` gives, one question at a time, and hands its read
//!    back (`ProbeQueue::sent`).
//! 3. Once the GPU has read it, `ProbeQueue::poll` keeps the answer. It is measured again every `PROBE_MS` at most.
//!
//! Nothing is drawn here: everything but the drawing is the same for every backend.

use crate::visibility::sight::SightMeasure;
use glam::{DVec2, DVec3, DVec4};
use isard_graphic_engine::renderer::depth_copy::DepthCopy;
use isard_map::camera::{Camera, View};
use isard_map::ground::ReliefAltitude;
use isard_map::navigation::{Arm, ArmEnds, EyeTop};
use isard_rhi::memory::{Gpu, Read};
use std::cell::RefCell;
use std::collections::HashMap;

/// A probe looks down from this high over the relief (metres), over the highest land without one: over any building
const ABOVE: f64 = 2000.0;
/// The near plane of a probe looking down (metres from it): what stands up to 1500 m over the relief is seen, and the
/// depth's 24 bits tell heights within a millimetre over the relief, within some two centimetres without one
const NEAR: f64 = 500.0;
/// Pixels across a probe's face (90°): some 30 m each at a city's height; an odd number, a middle pixel
pub const SIDE: u32 = 125;
/// The pixels read each side of the middle one: the lowest of them is the floor (the street between roofs, not the
/// spire that happens to stand under the center)
const AROUND: u32 = 2;
/// Pixels of a side of the block a probe reads
pub const BLOCK: u32 = 2 * AROUND + 1;
/// The block's first pixel in the probe's face, each way
pub const CORNER: u32 = SIDE / 2 - AROUND;
/// A probe's answer measured again after this long (ms)
const PROBE_MS: f64 = 250.0;
/// Positions of `surface_at`, of `relief_drawn` and lines of sight kept at most, the oldest measured dropped past it
const KEPT: usize = 256;
/// Metres round 0 a top measured may be the plane drawn before the relief arrived there, where the relief's copy is
/// farther than that from it (`is_surface_drawn`)
const UNDER_RELIEF: f64 = 50.0;
/// The camera's arm, and the top round its eye, measured again after this long at most (ms, `arm`, `top_round_eye`)
const ARM_MS: f64 = 100.0;

/// Which surfaces a probe's depth is drawn from
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Solid {
    /// The relief and every layer's solid surfaces
    All,
    /// The layers carrying their own ground alone (a mesh's streets), the relief left out
    Floor,
    /// The relief alone, as drawn: round a viewshed's observers and the projectors, the relief drawn there for them
    /// (their depths of the scene take the same relief from the frame's walk: `SceneImages::observed_relief`)
    Relief,
    /// Every layer's solid surfaces, the relief left out: what stands on the camera's arm
    Layers,
}

/// What a probe measures. The numbers that say where are kept as their bits, for an answer to be found by them
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ask {
    /// The floor of the meshes carrying their own ground, under the camera's center
    Floor,
    /// The top of what stands at a position (its longitude and latitude)
    SurfaceAt([u64; 2]),
    /// The first surface on a line of sight (its ends' longitudes, latitudes and heights above what is drawn there)
    LineOfSight([u64; 6]),
    /// The relief as drawn at a position (its longitude and latitude), the layers left out: where an observer
    /// stands (`relief_drawn`)
    ReliefAt([u64; 2]),
    /// The first layer's surface on the camera's arm, from the point it orbits to its eye (its ends' longitudes,
    /// latitudes and altitudes, metres): what the eye must stay before
    Arm([u64; 6]),
    /// The highest layer's surface within a reach of the camera's eye (its longitude, latitude and reach,
    /// metres): whether the eye stands among the buildings
    TopRoundEye([u64; 3]),
}

/// What the backend draws for a probe (`ProbeQueue::next`): what it measures, the view it looks with (its target `SIDE`
/// pixels square, cleared), what of the solid scene it draws, a line of sight's ends (the camera's local frame)
pub struct Look {
    /// What it measures
    pub ask: Ask,
    /// The view it looks with
    pub view: View,
    /// What of the solid scene is drawn
    pub solid: Solid,
    /// A line of sight's ends
    pub line: Option<(DVec3, DVec3)>,
}

impl Look {
    /// The region of its target read back (`Gpu::read`): the block round its middle
    #[must_use]
    pub const fn block() -> (u32, u32, u32, u32) {
        (CORNER, CORNER, BLOCK, BLOCK)
    }
}

/// A probe on its way back: what it measures, the view it looked with and the camera's, a line of sight's ends, its
/// block read back through the GPU's memory, whether tiles still loaded when it was drawn
struct Pending {
    ask: Ask,
    views: (View, View),
    line: Option<(DVec3, DVec3)>,
    read: Read,
    while_loading: bool,
}

impl Pending {
    /// The fraction of its line before the first surface, from the `depth` of its middle pixel; None without a line, or
    /// with nothing on it
    fn first_surface_fraction(&self, depth: Option<f64>) -> Option<f64> {
        self.line
            .zip(depth)
            .map(|(line, depth)| crate::visibility::sight::fraction(&self.views.0, line, depth))
    }

    /// The altitudes (metres) of the surfaces its block saw, from their `depths` (rows from the top)
    fn block_altitudes(&self, depths: &[Option<f64>]) -> Vec<Option<f64>> {
        let (look, view) = &self.views;
        let ndc = |pixel: u32| 2.0 * (f64::from(pixel) + 0.5) / f64::from(SIDE) - 1.0;

        depths
            .iter()
            .enumerate()
            .map(|(k, depth)| {
                // The block's pixel in the face
                let (x, y) = (CORNER + k as u32 % BLOCK, CORNER + k as u32 / BLOCK);

                depth.map(|depth| {
                    let p = look.inverse * DVec4::new(ndc(x), -ndc(y), 2.0 * depth - 1.0, 1.0);

                    Camera::altitude_of(view, p.truncate() / p.w)
                })
            })
            .collect()
    }
}

/// What a position or a line of sight is measured on
#[derive(Clone, Copy)]
pub struct ProbedGround<'a> {
    /// The relief's copy, its altitude under a point
    pub relief: &'a dyn ReliefAltitude,
    /// Whether the map has relief
    pub terrain: bool,
    /// Whether tiles still load: the relief may not be drawn yet where its copy already is
    pub tiles_loading: bool,
}

/// The surface's altitude measured at a position (degrees), unless it is the plane drawn before the relief's tiles
/// arrived there (`is_surface_drawn`, by the relief's copy `relief`)
fn drawn_surface(surfaces: &SurfaceAltitudes, [lon, lat]: [f64; 2], relief: Option<f64>) -> Option<f64> {
    surfaces
        .get(&[lon.to_bits(), lat.to_bits()])
        .and_then(|measured| measured.value)
        .filter(|altitude| is_surface_drawn(*altitude, relief))
}

/// Whether an altitude measured is the surface drawn, not the plane drawn before the relief arrived: that plane is at 0,
/// far from the relief's copy (`UNDER_RELIEF`), under it or, by the Dead Sea, over it. A coarse tile of the relief drawn
/// under a sharp summit stands far under its copy too (the Aiguille du Midi's, 90 m in a view of the massif), but well
/// above 0
fn is_surface_drawn(measured: f64, relief: Option<f64>) -> bool {
    relief.is_none_or(|relief| {
        measured.abs() > UNDER_RELIEF || relief.abs() <= UNDER_RELIEF || (measured - relief).abs() <= UNDER_RELIEF
    })
}

/// What a probe measured at a position (`surface_at`) or along a line (`measure_sight`)
#[derive(Clone, Copy, Debug, PartialEq)]
struct Measured {
    /// When (ms)
    when: f64,
    /// At a position, the altitude of its top (metres); along a line, the fraction of it before its first surface.
    /// None: nothing there
    value: Option<f64>,
    /// Whether tiles still loaded: it may be the plane drawn before the relief, or miss a roof that came later
    while_loading: bool,
}

impl Measured {
    /// Whether it is to be measured again at `now` (ms): after a while, or at once when the tiles it was measured
    /// without are there (`tiles_loading`: some still load)
    fn is_due(&self, tiles_loading: bool, now: f64) -> bool {
        (self.while_loading && !tiles_loading) || now - self.when >= PROBE_MS
    }

    /// Whether it says something else than what was `known`: the same again asks for no frame, and the map rests. The
    /// same measured once the tiles are there is a change: who asked waits for it
    fn changes(&self, known: Option<Self>) -> bool {
        known.is_none_or(|known| known.value != self.value || (known.while_loading && !self.while_loading))
    }
}

/// The altitudes measured by `surface_at`, per position's bits
type SurfaceAltitudes = HashMap<[u64; 2], Measured>;

/// The relief as drawn at a position (`relief_drawn`): when it was asked for or measured, the altitude measured, the
/// relief's copy there when asked (measured again once the copy changes, finer tiles arrived)
#[derive(Clone, Copy)]
struct ReliefDrawn {
    when: f64,
    drawn: Option<f64>,
    relief: Option<f64>,
}

/// The probes asked for, the one on its way back, the answers kept
#[derive(Default)]
pub struct ProbeQueue {
    asked: Vec<Ask>,
    pending: Option<Pending>,
    /// The floor under the center: where and when it was asked, whether tiles were loading then, the last altitude
    /// measured
    floor: Option<(DVec2, f64, bool)>,
    floor_altitude: Option<f64>,
    /// Per position of `surface_at`: what was measured there
    surface_altitudes: SurfaceAltitudes,
    /// Per position of `relief_drawn`: when it was measured, the altitude of the relief as drawn there
    relief_altitudes: HashMap<[u64; 2], ReliefDrawn>,
    /// Per line of `measure_sight`: what was measured along it; a few lines, searched in turn
    sights: Vec<([u64; 6], Measured)>,
    /// The camera's arm last asked for, and when (ms); the last one measured
    arm_asked: Option<([u64; 6], f64)>,
    arm: Option<Arm>,
    /// The top round the eye last asked for, and when (ms); the last one measured
    eye_asked: Option<([u64; 3], f64)>,
    eye_top: Option<EyeTop>,
}

impl ProbeQueue {
    /// Whether the floor under the center is settled: its answer back, and measured with every tile there. Until
    /// then the map is not idle and a frame is wanted: one asked or on its way back is drawn or read by the next
    /// frame, one measured while tiles loaded is measured again once all are there (as MapLibre's `idle` waits for
    /// every tile, Cesium's `tilesLoaded`, the camera's ground is part of what is drawn)
    #[must_use]
    pub fn floor_settled(&self) -> bool {
        let asked = self.asked.contains(&Ask::Floor) || self.pending.as_ref().is_some_and(|p| p.ask == Ask::Floor);

        !asked && self.floor.is_none_or(|(_, _, loading)| !loading)
    }

    /// The floor under the camera's `center` (`CameraProbes::under_center`, at `now`, ms; `loading`: tiles still
    /// load): asked again once the center moved, while nothing was found, or after an answer measured while tiles
    /// loaded, at once when they are all there (the frame the backend asked for); the last one measured
    fn floor_under(&mut self, center: DVec2, now: f64, loading: bool) -> Option<f64> {
        let due = self.floor.is_none_or(|(at, when, was_loading)| {
            (was_loading && !loading)
                || now - when >= PROBE_MS
                    && (self.floor_altitude.is_none() || was_loading || (at - center).length() >= 1e-10)
        });

        // Not while the same is on its way back, drawn on older tiles: asked again by the frame that reads it back
        if due && self.ask(Ask::Floor) {
            self.floor = Some((center, now, loading));
        }

        self.floor_altitude
    }

    /// Whether a probe is on its way back (a frame reads it)
    #[must_use]
    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }

    /// A line of sight's answer kept; whether it changed (`Measured::changes`)
    fn answer_sight(&mut self, key: [u64; 6], measured: Measured) -> bool {
        let was = self.sight(key);

        self.sights.retain(|(line, ..)| *line != key);
        if self.sights.len() >= KEPT {
            self.sights.remove(0);
        }
        self.sights.push((key, measured));

        measured.changes(was)
    }

    /// What was measured along a line of sight
    fn sight(&self, key: [u64; 6]) -> Option<Measured> {
        self.sights
            .iter()
            .find(|(line, _)| *line == key)
            .map(|(_, measured)| *measured)
    }

    /// Whether both ends of a line of sight were measured with every tile there
    fn are_ends_settled(&self, [lon_a, lat_a, _, lon_b, lat_b, _]: [u64; 6]) -> bool {
        [[lon_a, lat_a], [lon_b, lat_b]]
            .iter()
            .all(|end| self.surface_altitudes.get(end).is_some_and(|end| !end.while_loading))
    }

    /// The top round the eye's answer kept, from its block's altitudes; whether it changed
    fn answer_eye(&mut self, altitudes: &[Option<f64>]) -> bool {
        let answer = EyeTop {
            top: altitudes.iter().flatten().copied().reduce(f64::max),
        };
        let changed = self.eye_top.is_none_or(|was| was.top != answer.top);

        self.eye_top = Some(answer);

        changed
    }

    /// Asks for a probe, unless it is asked for already; false while the same is on its way back (drawn before now)
    fn ask(&mut self, ask: Ask) -> bool {
        if self.pending.as_ref().is_some_and(|p| p.ask == ask) {
            return false;
        }
        // The camera's latest arm and eye only: those asked for before it moved are of no use any more
        if matches!(ask, Ask::Arm(_)) {
            self.asked.retain(|asked| !matches!(asked, Ask::Arm(_)));
        }
        if matches!(ask, Ask::TopRoundEye(_)) {
            self.asked.retain(|asked| !matches!(asked, Ask::TopRoundEye(_)));
        }
        if !self.asked.contains(&ask) {
            self.asked.push(ask);
        }

        true
    }

    /// Reads the probe back once the GPU's memory has it (`gpu`, at `now`, ms): its answer kept; whether it changed
    pub fn poll(&mut self, gpu: &dyn Gpu, now: f64) -> bool {
        let Some(read) = self.pending.as_ref().and_then(|pending| gpu.take(&pending.read)) else {
            return false;
        };
        let Some(pending) = self.pending.take() else {
            return false;
        };

        self.arrived(&pending, read, now)
    }

    /// What the GPU read of a probe on its way back, or why it could not: whether an answer changed
    fn arrived(&mut self, pending: &Pending, read: Result<Vec<u8>, String>, now: f64) -> bool {
        // The block's depths (0 to 1), rows from the top; None where nothing was drawn
        let depths: Vec<Option<f64>> = match read {
            Ok(bytes) if bytes.len() >= (BLOCK * BLOCK * 4) as usize => bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|&texel| isard_graphic_engine::renderer::depth_copy::unpack_depth(texel))
                .collect(),
            // Nothing read (the GPU lost, a buffer it could not map) is not "nothing there": a sight would be answered
            // as clear. Asked again, for the next frame drawn
            _ => {
                self.ask(pending.ask);

                return false;
            }
        };

        self.answer(pending, &depths, now)
    }

    /// The answer of `pending` from its block's `depths`, kept; whether it changed
    fn answer(&mut self, pending: &Pending, depths: &[Option<f64>], now: f64) -> bool {
        let middle = (BLOCK * BLOCK / 2) as usize;
        let altitudes = pending.block_altitudes(depths);
        let middle_altitude = altitudes.get(middle).copied().flatten();
        let first_surface = pending.first_surface_fraction(depths.get(middle).copied().flatten());
        let measured = |value| Measured {
            when: now,
            value,
            while_loading: pending.while_loading,
        };

        match pending.ask {
            Ask::Floor => self.answer_floor(&altitudes),
            Ask::SurfaceAt(key) => self.answer_surface(key, measured(middle_altitude)),
            Ask::ReliefAt(key) => self.answer_relief(key, middle_altitude, now),
            Ask::TopRoundEye(_) => self.answer_eye(&altitudes),
            Ask::Arm(key) => self.answer_arm(key, pending, first_surface),
            Ask::LineOfSight(key) => self.answer_sight(key, measured(first_surface)),
        }
    }

    /// The floor's answer kept, the lowest of its block's altitudes; whether it changed
    fn answer_floor(&mut self, altitudes: &[Option<f64>]) -> bool {
        let floor = altitudes.iter().flatten().copied().reduce(f64::min);
        // Over nothing, the last floor is kept
        let changed = floor.is_some() && floor != self.floor_altitude;

        self.floor_altitude = floor.or(self.floor_altitude);

        changed
    }

    /// What was measured of the surface at a position kept; whether it changed (`Measured::changes`)
    fn answer_surface(&mut self, key: [u64; 2], measured: Measured) -> bool {
        let known = self.surface_altitudes.get(&key).copied();

        if known.is_none() {
            make_room(&mut self.surface_altitudes, |measured| measured.when);
        }
        self.surface_altitudes.insert(key, measured);

        measured.changes(known)
    }

    /// The altitude of the relief drawn at a position kept, unless it was dropped meanwhile; whether it changed
    fn answer_relief(&mut self, key: [u64; 2], drawn: Option<f64>, now: f64) -> bool {
        let Some(relief) = self.relief_altitudes.get_mut(&key) else {
            return false;
        };
        let changed = relief.drawn != drawn;

        relief.when = now;
        relief.drawn = drawn;

        changed
    }

    /// The first surface on the camera's arm kept, one past the eye left out; whether it changed
    fn answer_arm(&mut self, key: [u64; 6], pending: &Pending, first_surface: Option<f64>) -> bool {
        let first_surface_fraction = first_surface.filter(|&fraction| fraction < 1.0);
        let [lon, lat, altitude, eye_lon, eye_lat, eye_altitude] = key.map(f64::from_bits);
        let metres = pending.line.map_or(0.0, |(from, to)| {
            (to - from).length() / pending.views.1.pixels_per_metre(lat)
        });
        let changed = self
            .arm
            .is_none_or(|was| was.first_surface_fraction != first_surface_fraction);

        self.arm = Some(Arm {
            ends: ArmEnds {
                orbited: DVec3::new(lon, lat, altitude),
                eye: DVec3::new(eye_lon, eye_lat, eye_altitude),
            },
            metres,
            first_surface_fraction,
        });

        changed
    }

    /// The next probe to draw after the frame drawn with `view` (none while one is on its way back): the solid scene
    /// seen straight down at its position (the relief under it from `ground`; the camera's `center`, Mercator), or
    /// along a line of sight. A line too short to look along is answered at once (at `now`, ms), nothing drawn
    pub fn next(&mut self, (view, center): (&View, DVec2), ground: &dyn ReliefAltitude, now: f64) -> Option<Look> {
        if self.pending.is_some() || self.asked.is_empty() {
            return None;
        }

        let ask = self.asked.remove(0);
        let (look, line) = match ask {
            Ask::Floor => (looking_down(isard_geodesy::crs::lon_lat(center), view, ground), None),
            Ask::SurfaceAt([lon, lat]) | Ask::ReliefAt([lon, lat]) => (
                looking_down(DVec2::new(f64::from_bits(lon), f64::from_bits(lat)), view, ground),
                None,
            ),
            Ask::TopRoundEye([lon, lat, reach]) => (
                looking_down_within(
                    DVec2::new(f64::from_bits(lon), f64::from_bits(lat)),
                    f64::from_bits(reach),
                    view,
                    ground,
                ),
                None,
            ),
            Ask::Arm(bits) => {
                let [lon, lat, altitude, to_lon, to_lat, to_altitude] = bits.map(f64::from_bits);
                let line = (
                    view.geodetic(DVec3::new(lon, lat, altitude)),
                    view.geodetic(DVec3::new(to_lon, to_lat, to_altitude)),
                );
                let Some(sight) = crate::visibility::sight::view(view, line, view.pixels_per_metre(lat)) else {
                    // Too short to look along: nothing on it
                    self.arm = None;

                    return None;
                };

                (sight, Some(line))
            }
            Ask::LineOfSight(bits) => {
                let (line, _) = sight_line(bits.map(f64::from_bits), view, (&self.surface_altitudes, ground));
                let Some(sight) =
                    crate::visibility::sight::view(view, line, view.pixels_per_metre(f64::from_bits(bits[1])))
                else {
                    // A line too short to look along (under a centimetre): nothing in the way, answered at once
                    let nothing = Measured {
                        when: now,
                        value: None,
                        while_loading: !self.are_ends_settled(bits),
                    };

                    self.answer_sight(bits, nothing);

                    return None;
                };

                (sight, Some(line))
            }
        };
        let solid = match ask {
            Ask::Floor => Solid::Floor,
            Ask::ReliefAt(_) => Solid::Relief,
            Ask::SurfaceAt(_) | Ask::LineOfSight(_) => Solid::All,
            Ask::Arm(_) | Ask::TopRoundEye(_) => Solid::Layers,
        };

        Some(Look {
            ask,
            view: look,
            solid,
            line,
        })
    }

    /// The probe `look` drawn from the camera's `view`, its block read back by `read` (`Look::block` of its target):
    /// on its way back, answered once the GPU's memory has it (`poll`). `tiles_loading`: tiles still loaded when it was
    /// drawn
    pub fn sent(&mut self, look: Look, view: View, read: Read, tiles_loading: bool) {
        // A line drawn from ends measured while tiles loaded is no surer than them
        let from_unsettled_ends = matches!(look.ask, Ask::LineOfSight(key) if !self.are_ends_settled(key));

        self.pending = Some(Pending {
            ask: look.ask,
            views: (look.view, view),
            line: look.line,
            read,
            while_loading: tiles_loading || from_unsettled_ends,
        });
    }

    /// The height above the relief (metres) of the top of what stands at a position (degrees): a roof, a mesh, 0 on the
    /// bare ground; None where nothing of the last frame is there, or until measured (asked for, at `now`, ms, when
    /// due). And whether a frame is wanted (the probe drawn after it)
    pub fn surface_at(&mut self, (lon, lat): (f64, f64), ground: ProbedGround, now: f64) -> (Option<f64>, bool) {
        if !lon.is_finite() || !lat.is_finite() {
            return (None, false);
        }

        let key = [lon.to_bits(), lat.to_bits()];
        let relief = ground.relief.relief_at(isard_geodesy::crs::mercator(lon, lat));
        let known = self.surface_altitudes.get(&key).copied();
        let due = known.is_none_or(|known| known.is_due(ground.tiles_loading, now));

        if due {
            self.ask(Ask::SurfaceAt(key));
        }

        // Measured with every tile there, a top taken for the plane drawn before the relief is a coarse relief that
        // stays: the bare ground
        let stays = !ground.tiles_loading && known.is_some_and(|known| !known.while_loading && known.value.is_some());
        // Once nothing loads, one measured before is not given any more: a roof may have come since
        let outdated = !ground.tiles_loading && known.is_some_and(|known| known.while_loading);
        let top = drawn_surface(&self.surface_altitudes, [lon, lat], relief)
            .filter(|_| !outdated)
            .or(relief.filter(|_| stays));

        (top.map(|top| top - relief.unwrap_or(0.0)), due)
    }

    /// A line of sight measured, from the camera's `view` (the last frame's), the probes asked for what is due (at
    /// `now`, ms), its ends on `ground`. And whether a frame is wanted (a probe asked for)
    pub fn measure_sight(
        &mut self,
        ends: [f64; 6],
        (view, ground): (Option<&View>, ProbedGround),
        now: f64,
    ) -> (Option<SightMeasure>, bool) {
        if !ends.iter().all(|v| v.is_finite()) {
            return (None, false);
        }

        let Some(view) = view else {
            return (None, false);
        };

        if !self.sight_ends_measured(ends, ground, now) {
            return (None, true);
        }

        let key = ends.map(f64::to_bits);
        let (line, altitudes) = sight_line(ends, view, (&self.surface_altitudes, ground.relief));
        // By the scale at the middle of the line: Web Mercator's changes with the latitude
        let middle_latitude = f64::midpoint(ends[1], ends[4]);
        let metres = (line.1 - line.0).length() / view.pixels_per_metre(middle_latitude);
        let known = self.sight(key);
        let due = known.is_none_or(|known| known.is_due(ground.tiles_loading, now));
        // Once nothing loads, the ends are measured again first: the line starts from what stands there now
        let ends_settled = ground.tiles_loading || self.are_ends_settled(key);

        if due && ends_settled {
            self.ask(Ask::LineOfSight(key));
        }

        let measure = known.map(|known| {
            let fraction = known.value.unwrap_or(f64::INFINITY);

            SightMeasure {
                fraction,
                metres,
                seen: crate::visibility::sight::sees(fraction, metres),
                altitudes,
                line,
                settled: ends_settled && (ground.tiles_loading || !known.while_loading),
            }
        });

        (measure, due || !ends_settled)
    }

    /// Whether the surfaces under a line's ends are measured (as `surface_at`: nothing there, or a top not under the
    /// relief), the probes asked for those due. Measured with every tile there, a top taken for the plane drawn before
    /// the relief is a coarse relief that stays: the end then stands on the relief's copy (`sight_line`). While tiles
    /// load, a map with relief (`ProbedGround::terrain`) waits for it under both ends; once none does, an end without
    /// relief stands over the altitude 0, or on what a layer draws there
    fn sight_ends_measured(&mut self, ends: [f64; 6], ground: ProbedGround, now: f64) -> bool {
        let points = [[ends[0], ends[1]], [ends[3], ends[4]]];
        let reliefs = points.map(|[lon, lat]| ground.relief.relief_at(isard_geodesy::crs::mercator(lon, lat)));
        let measured = points.iter().zip(reliefs).all(|(&[lon, lat], relief)| {
            let end = [lon.to_bits(), lat.to_bits()];
            let known = self.surface_altitudes.get(&end).copied();

            if known.is_none_or(|known| known.is_due(ground.tiles_loading, now)) {
                self.ask(Ask::SurfaceAt(end));
            }

            let surface_drawn = drawn_surface(&self.surface_altitudes, [lon, lat], relief).is_some();

            known.is_some_and(|known| {
                if ground.tiles_loading {
                    surface_drawn || known.value.is_none()
                } else {
                    surface_drawn || !known.while_loading
                }
            })
        });
        let relief_may_come = ground.terrain && ground.tiles_loading && reliefs.iter().any(Option::is_none);

        measured && !relief_may_come
    }

    /// The relief's altitude at a position (degrees) as drawn there, the finer tiles the GPU draws (the relief's copy
    /// averages its cells: a summit's top under it by tens of metres, an observer set on it inside the rock); its copy
    /// until measured (`Ask::ReliefAt`, asked for when due, at `now`, ms), and without relief (`terrain`) 0. And
    /// whether a frame is wanted
    pub fn relief_drawn(
        &mut self,
        (lon, lat): (f64, f64),
        (ground, terrain): (&dyn ReliefAltitude, bool),
        now: f64,
    ) -> (f64, bool) {
        let relief = ground.relief_at(isard_geodesy::crs::mercator(lon, lat));

        if !terrain || !lon.is_finite() || !lat.is_finite() {
            return (relief.unwrap_or(0.0), false);
        }

        let key = [lon.to_bits(), lat.to_bits()];

        if !self.relief_altitudes.contains_key(&key) {
            make_room(&mut self.relief_altitudes, |ground| ground.when);
        }

        let known = *self.relief_altitudes.entry(key).or_insert(ReliefDrawn {
            when: f64::NEG_INFINITY,
            drawn: None,
            relief,
        });
        let due = now - known.when >= PROBE_MS || known.relief != relief;

        // Asked in a frame, the next reads it back (none asked for otherwise, the map at rest); the same on its way
        // back, drawn on older tiles, asked again once it is back
        if due && self.ask(Ask::ReliefAt(key)) {
            self.relief_altitudes.insert(
                key,
                ReliefDrawn {
                    when: now,
                    relief,
                    ..known
                },
            );
        }

        (
            known
                .drawn
                .filter(|d| is_surface_drawn(*d, relief))
                .or(relief)
                .unwrap_or(0.0),
            due,
        )
    }
}

/// Drops the answer measured the longest ago (`when`, ms) from a map of `KEPT`, for a new one
fn make_room<A>(answers: &mut HashMap<[u64; 2], A>, when: impl Fn(&A) -> f64) {
    if answers.len() < KEPT {
        return;
    }

    let oldest = answers
        .iter()
        .min_by(|(_, a), (_, b)| when(a).total_cmp(&when(b)))
        .map(|(key, _)| *key);

    if let Some(key) = oldest {
        answers.remove(&key);
    }
}

/// The view looking straight down at `at` (degrees), in the camera's `view`: 90° across from `ABOVE`
fn looking_down(at: DVec2, view: &View, ground: &dyn ReliefAltitude) -> View {
    looking_down_across(at, ABOVE, view, ground)
}

/// The view looking straight down at `at` (degrees), narrowed so that the block read covers `reach`
/// metres each side of it at the ground
fn looking_down_within(at: DVec2, reach: f64, view: &View, ground: &dyn ReliefAltitude) -> View {
    // The face's half width at the ground: the block's `AROUND` pixels and a half cover `reach`
    let half = reach * f64::from(SIDE) / f64::from(BLOCK);

    looking_down_across(at, half, view, ground)
}

/// The view looking straight down at `at` (degrees) from `ABOVE` over the relief there, `half` metres each side of it
/// at the ground, north up: down the vertical there, which on the globe is not the one of the camera's center. Without
/// relief nothing tells how high the ground of a mesh stands: from `ABOVE` over the body's highest land then
fn looking_down_across(at: DVec2, half: f64, view: &View, ground: &dyn ReliefAltitude) -> View {
    let (relief, above) = ground
        .relief_at(isard_geodesy::crs::mercator(at.x, at.y))
        .map_or_else(|| (0.0, view.body.relief.1 + ABOVE), |relief| (relief, ABOVE));
    let per_metre = view.pixels_per_metre(at.y);
    let axes = view.enu_matrix(at.extend(relief + above));
    let (north, up, eye) = (axes.y_axis, axes.z_axis, axes.w_axis);

    view.looking(
        (eye.truncate(), -up.truncate().normalize(), north.truncate()),
        (2.0 * (half / above).atan(), 1.0),
        (NEAR * per_metre, (above + 1000.0) * per_metre),
    )
}

/// A line of sight's ends in the camera's `view`, and their altitudes (metres): each its height above the surface
/// drawn under it (`surfaces`, measured by the probes: the relief as drawn, a roof, a mesh), the relief's copy until
/// measured. On the relief's copy alone, an end on a sharp summit would stand inside the finer relief drawn
fn sight_line(
    [lon, lat, height, to_lon, to_lat, to_height]: [f64; 6],
    view: &View,
    (surfaces, ground): (&SurfaceAltitudes, &dyn ReliefAltitude),
) -> ((DVec3, DVec3), [f64; 2]) {
    let altitude = |lon: f64, lat: f64, height: f64| {
        let relief = ground.relief_at(isard_geodesy::crs::mercator(lon, lat));

        drawn_surface(surfaces, [lon, lat], relief).or(relief).unwrap_or(0.0) + height
    };
    let (a, b) = (altitude(lon, lat, height), altitude(to_lon, to_lat, to_height));

    (
        (
            view.geodetic(DVec3::new(lon, lat, a)),
            view.geodetic(DVec3::new(to_lon, to_lat, b)),
        ),
        [a, b],
    )
}

/// What the camera asks the map about what it drew (`isard_map::navigation::Probes`): the last copy of the scene's
/// depth, the probes, the time (ms), what asks for a frame (a new probe drawn after it), whether a layer carries its
/// own ground (3D Tiles: the floor under the center measured), whether tiles still load (a floor measured meanwhile is
/// measured again once all are there)
pub struct CameraProbes<'a> {
    /// The last copy of the scene's depth, the GPU memory it is read back from, the device pixels per CSS pixel
    pub depth: (&'a RefCell<Option<DepthCopy<View>>>, &'a dyn Gpu, f64),
    /// The probes, made on first use; None for a question asked outside a frame (what is under a point), which reads
    /// the depth copy alone
    pub probe: Option<&'a mut Option<ProbeQueue>>,
    /// The time (ms)
    pub now: f64,
    /// Asks for a frame
    pub redraw: &'a dyn Fn(),
    /// A layer carries its own ground
    pub carries_ground: bool,
    /// Tiles still load
    pub tiles_loading: bool,
}

impl isard_map::navigation::Probes for CameraProbes<'_> {
    /// The depth the last copy holds under a screen point (CSS pixels), the copies read back since the last frame
    /// read first (the frame that stopped the camera)
    fn depth_at(&self, x: f64, y: f64) -> Option<(f64, View)> {
        let (copy, gpu, ratio) = self.depth;

        if let Some(copy) = copy.borrow_mut().as_mut() {
            copy.poll(gpu);
        }

        let copy = copy.borrow();
        let (depth, view) = copy.as_ref()?.depth_at((x * ratio, y * ratio))?;

        Some((depth, view.clone()))
    }

    /// Without relief, the altitude of the meshes' floor under the camera's center (the street between their
    /// roofs), the ground the camera settles on: asked again when the center moved, while none was found, and while
    /// tiles load (once more after: the finest tiles under it, not whichever came first), every `PROBE_MS` at most
    /// (the probe drawn after this frame), the last one kept over nothing; None without a layer carrying its own
    /// ground (3D Tiles) or before a first answer
    fn under_center(&mut self, center: DVec2) -> Option<f64> {
        if !self.carries_ground {
            return None;
        }

        let (now, loading) = (self.now, self.tiles_loading);

        self.probe_mut()?.floor_under(center, now, loading)
    }

    /// The first layer's surface on the camera's arm between its `ends`, as last measured, maybe for the arm of a frame
    /// or two before; None before a first answer. A new arm is measured at once, a frame asked for; the same again
    /// after `ARM_MS` with the frames drawn anyway (tiles arriving): a still map rests
    fn arm(&mut self, ArmEnds { orbited, eye }: ArmEnds) -> Option<Arm> {
        let key = [orbited.x, orbited.y, orbited.z, eye.x, eye.y, eye.z].map(f64::to_bits);
        let asked = self.probe_mut()?.arm_asked;

        if self.measure(
            Ask::Arm(key),
            asked.map(|(was, when)| LastAsked { same: was == key, when }),
        ) {
            let now = self.now;

            self.probe_mut()?.arm_asked = Some((key, now));
        }

        self.probe_mut()?.arm
    }

    /// The highest layer's surface within `reach` metres of the camera's eye at `at` (degrees), as last measured,
    /// maybe a frame or two before, asked for as `arm`; None before a first answer
    fn top_round_eye(&mut self, at: DVec2, reach: f64) -> Option<EyeTop> {
        let key = [at.x.to_bits(), at.y.to_bits(), reach.to_bits()];
        let asked = self.probe_mut()?.eye_asked;

        if self.measure(
            Ask::TopRoundEye(key),
            asked.map(|(was, when)| LastAsked { same: was == key, when }),
        ) {
            let now = self.now;

            self.probe_mut()?.eye_asked = Some((key, now));
        }

        self.probe_mut()?.eye_top
    }
}

/// The camera's last probe of a kind
#[derive(Clone, Copy)]
struct LastAsked {
    /// It was of the same arm, or the same eye
    same: bool,
    /// When (ms)
    when: f64,
}

impl CameraProbes<'_> {
    /// Asks for the probe `ask` of the camera (its arm, its eye) given the `last` one asked of that kind. A new one at
    /// once, a frame asked for; the same after `ARM_MS`, once the last answer is back. Whether it was asked for
    fn measure(&mut self, ask: Ask, last: Option<LastAsked>) -> bool {
        let now = self.now;
        let Some(probe) = self.probe_mut() else {
            return false;
        };
        let new = last.is_none_or(|last| !last.same);
        let again = last.is_some_and(|last| now - last.when >= ARM_MS) && probe.pending.is_none();

        if !(new || again) || !probe.ask(ask) {
            return false;
        }
        if new {
            (self.redraw)();
        }

        true
    }

    /// The probes, made on first use; None outside a frame
    fn probe_mut(&mut self) -> Option<&mut ProbeQueue> {
        Some(self.probe.as_deref_mut()?.get_or_insert_with(ProbeQueue::default))
    }
}

#[cfg(test)]
mod tests {
    use super::{Ask, BLOCK, Look, Pending, ProbeQueue, ProbedGround, SIDE};
    use glam::DVec2;
    use isard_map::camera::{Camera, View};

    /// A probe's block answered with `depths` (rows from the top) for `ask`, looking down over Paris
    fn answered(probe: &mut ProbeQueue, ask: Ask, depths: &[Option<f64>]) -> bool {
        let camera = Camera::new(2.35, 48.85, 15.0);
        let view = camera.view();
        let look = super::looking_down(glam::DVec2::new(2.35, 48.85), &view, &Flat);
        let pending = Pending {
            ask,
            views: (look, view),
            line: None,
            read: isard_rhi::memory::Read::new(0, std::rc::Rc::default()),
            while_loading: false,
        };

        probe.answer(&pending, depths, 0.0)
    }

    /// Flat ground, no copy of the depth
    struct Flat;

    impl isard_map::ground::ReliefAltitude for Flat {
        fn relief_at(&self, _: glam::DVec2) -> Option<f64> {
            Some(0.0)
        }
    }

    #[test]
    fn the_block_is_round_the_face_s_middle() {
        let (x, y, w, h) = Look::block();

        assert_eq!((w, h), (BLOCK, BLOCK));
        assert_eq!(x + w / 2, SIDE / 2);
        assert_eq!(y, x);
    }

    /// The depth (0 to 1) the look down of `answered` gives a surface at `altitude` metres, by the perspective
    /// projection's formula: far × (distance − near) / (distance × (far − near)). It looks from `ABOVE` metres, its near
    /// plane `NEAR` away, its far one 1000 m under the ground
    fn depth_of(altitude: f64) -> f64 {
        let (near, far) = (super::NEAR, super::ABOVE + 1000.0);
        let distance = super::ABOVE - altitude;

        far * (distance - near) / (distance * (far - near))
    }

    /// Altitudes within a millimetre: they go through a matrix's inverse
    fn is_at(altitude: Option<f64>, expected: f64) -> bool {
        altitude.is_some_and(|altitude| (altitude - expected).abs() < 1e-3)
    }

    #[test]
    fn the_floor_is_the_lowest_surface_of_the_block() {
        let mut probe = ProbeQueue::default();
        // The middle of the block on a roof at 12 m, the street at 3 m on one side, a tower at 40 m on the other
        let mut depths = vec![None; (BLOCK * BLOCK) as usize];

        depths[(BLOCK * BLOCK / 2) as usize] = Some(depth_of(12.0));
        depths[0] = Some(depth_of(3.0));
        depths[1] = Some(depth_of(40.0));

        assert!(answered(&mut probe, Ask::Floor, &depths));
        assert!(is_at(probe.floor_altitude, 3.0), "{:?}", probe.floor_altitude);

        // The same again changes nothing; over nothing, the last floor is kept
        assert!(!answered(&mut probe, Ask::Floor, &depths));
        assert!(!answered(&mut probe, Ask::Floor, &vec![None; depths.len()]));
        assert!(is_at(probe.floor_altitude, 3.0), "{:?}", probe.floor_altitude);
    }

    #[test]
    fn a_top_is_kept_and_a_frame_asked_only_when_it_changes() {
        let mut probe = ProbeQueue::default();
        let key = [2.35f64.to_bits(), 48.85f64.to_bits()];
        let nothing = vec![None; (BLOCK * BLOCK) as usize];
        // A roof under the middle, the street round it
        let roof = |altitude: f64| {
            let mut depths = vec![Some(depth_of(0.0)); (BLOCK * BLOCK) as usize];

            depths[(BLOCK * BLOCK / 2) as usize] = Some(depth_of(altitude));
            depths
        };
        let top = |probe: &ProbeQueue| probe.surface_altitudes.get(&key).and_then(|known| known.value);

        // Nothing there: an answer of nothing, changed from unknown; the same again: unchanged
        assert!(answered(&mut probe, Ask::SurfaceAt(key), &nothing));
        assert!(!answered(&mut probe, Ask::SurfaceAt(key), &nothing));
        assert_eq!(probe.surface_altitudes.get(&key).map(|known| known.value), Some(None));

        // A roof arrives, stays, then is raised
        assert!(answered(&mut probe, Ask::SurfaceAt(key), &roof(25.0)));
        assert!(is_at(top(&probe), 25.0), "{:?}", top(&probe));
        assert!(!answered(&mut probe, Ask::SurfaceAt(key), &roof(25.0)));
        assert!(answered(&mut probe, Ask::SurfaceAt(key), &roof(31.0)));
        assert!(is_at(top(&probe), 31.0), "{:?}", top(&probe));
    }

    #[test]
    fn the_floor_settles_once_measured_again_with_every_tile_there() {
        let mut probe = ProbeQueue::default();
        let center = glam::DVec2::new(0.5, 0.5);
        let camera = Camera::new(2.35, 48.85, 15.0);
        let floor = |metres: f64| {
            let middle = (BLOCK * BLOCK / 2) as usize;

            (0..(BLOCK * BLOCK) as usize)
                .map(|k| (k == middle).then_some(metres))
                .collect::<Vec<_>>()
        };
        // The probe asked for drawn after the frame: on its way back
        let send = |probe: &mut ProbeQueue| {
            let look = probe
                .next((&camera.view(), center), &Flat, 0.0)
                .expect("the floor asked for");

            probe.sent(
                look,
                camera.view(),
                isard_rhi::memory::Read::new(0, std::rc::Rc::default()),
                false,
            );
        };

        assert!(probe.floor_settled());

        // Asked while tiles load, then on its way back: not settled
        assert_eq!(probe.floor_under(center, 0.0, true), None);
        assert!(!probe.floor_settled());
        send(&mut probe);
        assert!(!probe.floor_settled());

        // The tiles all there while it is on its way back: asked again only once it is back, not lost
        probe.floor_under(center, 10.0, false);
        assert!(probe.pending());
        assert_eq!(probe.asked, Vec::new());
        let pending = probe.pending.take().expect("on its way back");

        probe.answer(&pending, &floor(0.5), 20.0);
        assert!(!probe.floor_settled(), "measured while tiles loaded");

        // Asked again, with every tile there, and answered: settled
        probe.floor_under(center, 30.0, false);
        assert!(!probe.floor_settled());
        send(&mut probe);
        let pending = probe.pending.take().expect("on its way back");

        probe.answer(&pending, &floor(0.5), 40.0);
        assert!(probe.floor_settled());

        // Nothing to measure again while the camera stays
        probe.floor_under(center, 1000.0, false);
        assert!(probe.floor_settled());
    }

    #[test]
    fn surface_at_asks_once_then_waits_for_its_answer() {
        let mut probe = ProbeQueue::default();
        let (top, wants) = probe.surface_at((2.35, 48.85), ground(&Flat, true), 0.0);

        assert_eq!(top, None);
        assert!(wants);
        assert_eq!(
            probe.asked,
            vec![Ask::SurfaceAt([2.35f64.to_bits(), 48.85f64.to_bits()])]
        );

        // The probe to draw next looks down at it, the solid scene whole
        let camera = Camera::new(2.35, 48.85, 15.0);
        let look = probe
            .next((&camera.view(), glam::DVec2::new(0.5, 0.5)), &Flat, 0.0)
            .expect("a probe asked for");

        assert_eq!(look.solid, super::Solid::All);
        assert_eq!(probe.asked, Vec::new());
    }

    #[test]
    fn a_failed_read_is_asked_again_not_taken_for_nothing_there() {
        let mut probe = ProbeQueue::default();
        let view = Camera::new(2.35, 48.85, 15.0).view();
        let ask = Ask::SurfaceAt([2.35f64.to_bits(), 48.85f64.to_bits()]);
        let pending = Pending {
            ask,
            views: (super::looking_down(glam::DVec2::new(2.35, 48.85), &view, &Flat), view),
            line: None,
            read: isard_rhi::memory::Read::new(0, std::rc::Rc::default()),
            while_loading: false,
        };

        assert!(!probe.arrived(&pending, Err("the device is lost".to_owned()), 0.0));
        assert!(probe.surface_altitudes.is_empty());
        assert_eq!(probe.asked, [ask]);
    }

    #[test]
    fn past_the_most_kept_only_the_oldest_answer_goes() {
        let mut answers: super::HashMap<[u64; 2], f64> =
            (0..super::KEPT as u64).map(|k| ([k, 0], 1000.0 - k as f64)).collect();

        super::make_room(&mut answers, |when| *when);

        assert_eq!(answers.len(), super::KEPT - 1);
        assert!(!answers.contains_key(&[super::KEPT as u64 - 1, 0]));
    }

    /// A camera on the globe over Paris, at the zoom of a country
    fn on_the_globe() -> View {
        let mut camera = Camera::new(2.35, 48.85, 5.0);

        camera.globe = true;
        camera.view()
    }

    /// Relief at one altitude (metres) everywhere
    struct Level(f64);

    impl isard_map::ground::ReliefAltitude for Level {
        fn relief_at(&self, _: glam::DVec2) -> Option<f64> {
            Some(self.0)
        }
    }

    /// `relief` under a map whose tiles still load, or not
    fn ground(relief: &dyn isard_map::ground::ReliefAltitude, tiles_loading: bool) -> ProbedGround<'_> {
        ProbedGround {
            relief,
            terrain: true,
            tiles_loading,
        }
    }

    /// The bits a position's probe is kept by
    fn key(lon: f64, lat: f64) -> [u64; 2] {
        [lon.to_bits(), lat.to_bits()]
    }

    #[test]
    fn on_the_globe_a_probe_far_from_the_center_looks_down_its_own_vertical() {
        let view = on_the_globe();
        // Some 1000 km from Paris
        let at = DVec2::new(12.5, 41.9);
        let under = view.geodetic(at.extend(0.0));

        for look in [
            super::looking_down(at, &view, &Flat),
            super::looking_down_within(at, 5.0, &view, &Flat),
        ] {
            let seen = look.view_proj.project_point3(under);

            assert!(seen.truncate().length() < 1e-6, "{seen}");
        }
    }

    /// No relief anywhere
    struct NoRelief;

    impl isard_map::ground::ReliefAltitude for NoRelief {
        fn relief_at(&self, _: DVec2) -> Option<f64> {
            None
        }
    }

    #[test]
    fn without_relief_a_probe_sees_a_city_as_high_as_it_stands() {
        let view = Camera::new(-68.13, -16.5, 15.0).view();
        let at = DVec2::new(-68.13, -16.5);

        for look in [
            super::looking_down(at, &view, &NoRelief),
            super::looking_down_within(at, 5.0, &view, &NoRelief),
        ] {
            // The sea, La Paz, the top of Everest
            for altitude in [0.0, 3600.0, 8849.0] {
                let seen = look.view_proj.project_point3(view.geodetic(at.extend(altitude)));

                assert!(seen.abs().max_element() < 1.0, "{altitude} m: {seen}");
            }
        }
    }

    #[test]
    fn the_depth_s_24_bits_tell_a_roof_s_height_within_centimetres() {
        let view = Camera::new(2.35, 48.85, 15.0).view();
        let at = DVec2::new(2.35, 48.85);
        let error = |ground: &dyn isard_map::ground::ReliefAltitude, altitude: f64| {
            let look = super::looking_down(at, &view, ground);
            let depth = f64::midpoint(look.view_proj.project_point3(view.geodetic(at.extend(altitude))).z, 1.0);
            let steps = f64::from((1u32 << 24) - 1);
            let read = (depth * steps).round() / steps;
            let place = look
                .inverse
                .project_point3(glam::DVec3::new(0.0, 0.0, 2.0 * read - 1.0));

            (Camera::altitude_of(&view, place) - altitude).abs()
        };

        for altitude in (0..400).map(|i| f64::from(i) * 0.1) {
            assert!(error(&Flat, altitude) < 1e-3, "over the relief, {altitude} m");
            assert!(error(&NoRelief, altitude) < 2e-2, "without relief, {altitude} m");
        }
    }

    /// Keeps `altitude` as measured at a position at 0 ms, while tiles loaded or once they were all there
    fn measured(probe: &mut ProbeQueue, (lon, lat): (f64, f64), altitude: Option<f64>, while_loading: bool) {
        probe.answer_surface(
            key(lon, lat),
            super::Measured {
                when: 0.0,
                value: altitude,
                while_loading,
            },
        );
    }

    /// What a line of sight nothing stops is answered at `when` (ms), while tiles loaded or once they were all there
    fn nothing_in_the_way(when: f64, while_loading: bool) -> super::Measured {
        super::Measured {
            when,
            value: None,
            while_loading,
        }
    }

    #[test]
    fn a_line_measured_before_a_building_came_is_measured_again_once_nothing_loads() {
        let mut probe = ProbeQueue::default();
        let view = Camera::new(6.0, 45.0, 12.0).view();
        let ends = [6.0, 45.0, 2.0, 6.1, 45.0, 2.0];
        let line = ends.map(f64::to_bits);
        let measure = |probe: &mut ProbeQueue, tiles_loading: bool| {
            probe.measure_sight(ends, (Some(&view), ground(&Flat, tiles_loading)), 10.0)
        };

        for lon in [6.0, 6.1] {
            measured(&mut probe, (lon, 45.0), Some(0.0), true);
        }
        probe.answer_sight(line, nothing_in_the_way(0.0, true));

        // While tiles load, what the map shows so far
        assert!(measure(&mut probe, true).0.is_some_and(|measure| measure.settled));

        // All there: still given to the line drawn, no longer settled, its ends measured again before it
        let (known, frame_wanted) = measure(&mut probe, false);

        assert!(known.is_some_and(|measure| !measure.settled) && frame_wanted);
        assert!(!probe.asked.contains(&Ask::LineOfSight(line)));

        for lon in [6.0, 6.1] {
            measured(&mut probe, (lon, 45.0), Some(0.0), false);
        }
        assert!(measure(&mut probe, false).0.is_some_and(|measure| !measure.settled));
        assert!(probe.asked.contains(&Ask::LineOfSight(line)));

        // A building stops it at a quarter
        probe.answer_sight(
            line,
            super::Measured {
                value: Some(0.25),
                ..nothing_in_the_way(10.0, false)
            },
        );

        let (known, frame_wanted) = measure(&mut probe, false);

        assert!(known.is_some_and(|measure| measure.settled && !measure.seen) && !frame_wanted);
    }

    #[test]
    fn a_roof_come_since_a_surface_was_measured_is_waited_for() {
        let mut probe = ProbeQueue::default();
        let at = (2.35, 48.85);

        measured(&mut probe, at, Some(0.0), true);
        assert_eq!(probe.surface_at(at, ground(&Flat, true), 10.0).0, Some(0.0));
        assert_eq!(probe.surface_at(at, ground(&Flat, false), 10.0), (None, true));

        measured(&mut probe, at, Some(12.0), false);
        assert_eq!(probe.surface_at(at, ground(&Flat, false), 10.0).0, Some(12.0));
    }

    #[test]
    fn the_plane_drawn_before_the_relief_is_no_surface() {
        let mut probe = ProbeQueue::default();
        let at = (2.35, 48.85);

        // The plane at 0 where the relief's copy is at 300 m: nothing measured yet, not a surface 300 m under it
        measured(&mut probe, at, Some(0.0), true);
        assert_eq!(probe.surface_at(at, ground(&Level(300.0), true), 10.0), (None, false));

        // The tiles just there, it says nothing still of what stands there: asked again at once
        assert_eq!(probe.surface_at(at, ground(&Level(300.0), false), 10.0), (None, true));
        assert_eq!(probe.asked, [Ask::SurfaceAt(key(at.0, at.1))]);

        // A roof 10 m over the relief, measured while other tiles load
        measured(&mut probe, at, Some(310.0), true);
        assert_eq!(probe.surface_at(at, ground(&Level(300.0), true), 10.0).0, Some(10.0));

        // Measured with every tile there, a top far under the relief's copy is a coarse tile that stays: bare ground
        measured(&mut probe, at, Some(30.0), false);
        assert_eq!(
            probe.surface_at(at, ground(&Level(300.0), false), 10.0),
            (Some(0.0), false)
        );

        // By the Dead Sea too, 430 m under the sea, and there a tower
        assert!(!super::is_surface_drawn(0.0, Some(-430.0)));
        assert!(super::is_surface_drawn(-380.0, Some(-430.0)));
        // A tower in Baku, 28 m under the sea, its top above it
        assert!(super::is_surface_drawn(30.0, Some(-28.0)));
    }

    #[test]
    fn a_line_s_length_is_measured_at_its_middle_latitude() {
        let mut probe = ProbeQueue::default();
        let view = Camera::new(6.0, 45.5, 9.0).view();
        let ends = [6.0, 45.0, 0.0, 6.0, 46.0, 0.0];

        measured(&mut probe, (6.0, 45.0), Some(0.0), false);
        measured(&mut probe, (6.0, 46.0), Some(0.0), false);
        probe.answer_sight(ends.map(f64::to_bits), nothing_in_the_way(0.0, false));

        let (measure, _) = probe.measure_sight(ends, (Some(&view), ground(&Flat, false)), 10.0);
        let metres = measure.expect("measured").metres;

        // A degree of the sphere of 6 378 137 m (`geod +a=6378137 +b=6378137`)
        assert!((metres - 111_319.491).abs() < 10.0, "{metres}");
    }

    #[test]
    fn a_line_on_a_coarse_relief_is_measured_once_the_tiles_are_there() {
        let mut probe = ProbeQueue::default();
        let view = Camera::new(6.0, 45.0, 12.0).view();
        let ends = [6.0, 45.0, 0.0, 6.1, 45.0, 0.0];

        // The relief's copy at 90 m, the coarse tile drawn there at 30 m for good
        for lon in [6.0, 6.1] {
            measured(&mut probe, (lon, 45.0), Some(30.0), true);
        }

        // While tiles load it may be the plane drawn before them
        assert_eq!(
            probe.measure_sight(ends, (Some(&view), ground(&Level(90.0), true)), 10.0),
            (None, true)
        );
        assert!(!probe.asked.contains(&Ask::LineOfSight(ends.map(f64::to_bits))));

        // The tiles just there, its ends are measured again before it
        assert_eq!(
            probe.measure_sight(ends, (Some(&view), ground(&Level(90.0), false)), 20.0),
            (None, true)
        );
        assert!(probe.asked.contains(&Ask::SurfaceAt(key(6.0, 45.0))));
        assert!(!probe.asked.contains(&Ask::LineOfSight(ends.map(f64::to_bits))));
        for lon in [6.0, 6.1] {
            measured(&mut probe, (lon, 45.0), Some(30.0), false);
        }

        // Then the line is asked for, and answered: no frame wanted any more
        assert_eq!(
            probe.measure_sight(ends, (Some(&view), ground(&Level(90.0), false)), 20.0),
            (None, true)
        );
        assert!(probe.asked.contains(&Ask::LineOfSight(ends.map(f64::to_bits))));
        probe.answer_sight(ends.map(f64::to_bits), nothing_in_the_way(30.0, false));

        let (measure, frame_wanted) = probe.measure_sight(ends, (Some(&view), ground(&Level(90.0), false)), 40.0);

        assert!(measure.is_some_and(|measure| measure.seen) && !frame_wanted);
    }

    /// No relief loaded anywhere
    struct NotLoaded;

    impl isard_map::ground::ReliefAltitude for NotLoaded {
        fn relief_at(&self, _: glam::DVec2) -> Option<f64> {
            None
        }
    }

    #[test]
    fn a_line_whose_ends_have_no_relief_is_measured_once_nothing_loads() {
        let mut probe = ProbeQueue::default();
        let view = Camera::new(6.0, 45.0, 12.0).view();
        let ends = [6.0, 45.0, 2.0, 6.1, 45.0, 0.0];

        for lon in [6.0, 6.1] {
            measured(&mut probe, (lon, 45.0), None, false);
        }
        probe.answer_sight(ends.map(f64::to_bits), nothing_in_the_way(0.0, false));

        // While tiles load, the relief may still come
        assert_eq!(
            probe.measure_sight(ends, (Some(&view), ground(&NotLoaded, true)), 10.0),
            (None, true)
        );

        // Then its ends stand at their heights over the altitude 0
        let (measure, _) = probe.measure_sight(ends, (Some(&view), ground(&NotLoaded, false)), 20.0);

        assert_eq!(measure.map(|measure| measure.altitudes), Some([2.0, 0.0]));
    }
}
