//! A map's quality: what it draws less of on a device that cannot keep up. Each level a ceiling on the pixels drawn
//! (the device's pixel ratio capped: a high-density screen draws four times the pixels of its CSS size), the sun's
//! shadows (the solid scene drawn twice more for them: the sun's map, the camera's depth), how far the 3D Tiles are
//! refined (the largest screen-space error allowed multiplied: fewer, coarser tiles far away) and how far toward the
//! horizon the vector tiles go (a city's tiles there carry its whole detail over square kilometres, mostly above the
//! screen's top edge: Paris tilted 65° on a phone, 940 MB of a page against 720 without them, the view the same).
//! 'auto' starts high and steps down when the frames stay slow while the map moves (`QualityWatch`).

/// A level of the map's quality
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    /// All of it
    High,
    /// At most 1.5 device pixels a CSS pixel, the 3D Tiles coarser far away
    Medium,
    /// One device pixel a CSS pixel, no sun's shadows, the 3D Tiles coarser still
    Low,
}

/// What a level draws
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QualitySettings {
    /// The highest pixel ratio drawn
    pub pixel_ratio: f64,
    /// The sun casts its shadows (its light and the night stay without)
    pub shadows: bool,
    /// Multiplies the largest screen-space error allowed to the 3D Tiles: above 1, fewer and coarser
    pub error_scale: f64,
    /// How far toward the horizon the vector tiles go, in distances of the screen center
    pub reach: f64,
    /// The most workers cutting the vector tiles, and decoding the 3D Tiles: each one its own heap, its decoded tiles,
    /// its modules (a phone's page grows with them as the map moves)
    pub workers: u32,
    /// The decoded vector tiles the workers keep, all of them together, in megabytes of their heaps (a tile of a city's
    /// middle some 5, of a village under 1)
    pub cached_megabytes: f64,
}

// The levels' numbers are isard's own (#106), chosen without a recorded measure: each level draws fewer pixels, coarser
// tiles and keeps less in memory

const HIGH: QualitySettings = QualitySettings {
    pixel_ratio: f64::INFINITY,
    shadows: true,
    error_scale: 1.0,
    reach: f64::INFINITY,
    workers: 4,
    cached_megabytes: 192.0,
};
const MEDIUM: QualitySettings = QualitySettings {
    pixel_ratio: 1.5,
    shadows: true,
    error_scale: 1.5,
    reach: 3.0,
    workers: 2,
    cached_megabytes: 64.0,
};
const LOW: QualitySettings = QualitySettings {
    pixel_ratio: 1.0,
    shadows: false,
    error_scale: 2.5,
    reach: 3.0,
    workers: 1,
    cached_megabytes: 32.0,
};

impl Quality {
    /// What the level draws; on a touch screen (`touch`), the workers and their decoded tiles capped at `Medium`'s,
    /// whatever the level (iOS closes a page past about a gigabyte, its workers' heaps and WebAssembly memories
    /// included: Paris tilted 65° over twelve moves, 4 workers held some 830 MB, `bun run perf phone`), its pixels and
    /// shadows kept
    #[must_use]
    pub fn settings(self, touch: bool) -> QualitySettings {
        let settings = match self {
            Self::High => HIGH,
            Self::Medium => MEDIUM,
            Self::Low => LOW,
        };

        if !touch {
            return settings;
        }

        QualitySettings {
            workers: settings.workers.min(MEDIUM.workers),
            cached_megabytes: settings.cached_megabytes.min(MEDIUM.cached_megabytes),
            ..settings
        }
    }

    /// The level under it, for 'auto'; none under `Low`
    #[must_use]
    pub const fn lower(self) -> Option<Self> {
        match self {
            Self::High => Some(Self::Medium),
            Self::Medium => Some(Self::Low),
            Self::Low => None,
        }
    }
}

/// A move measured before it is judged: `WINDOW` frames, or `WINDOW_MS` of them on a slow device (at least
/// `MIN_FRAMES`); a gap past `GAP_MS` between two frames is no move (the map was still)
const WINDOW: usize = 60;
const WINDOW_MS: f64 = 2000.0;
const MIN_FRAMES: usize = 10;
const GAP_MS: f64 = 500.0;
/// The median interval between the frames of a move past which the map steps down (some 40 frames a second)
const SLOW_MS: f64 = 25.0;
/// Under a cap (`targetFrameRate`), the median interval past which it steps down, in its frames' interval: as `SLOW_MS`
/// is to 60 frames a second
const SLOW_BEATS: f64 = 1.5;
/// After a step down, the time the new level is given before it is judged
const SETTLE_MS: f64 = 3000.0;

/// 'auto': the intervals between the frames drawn while the map moves; once a window of them (`WINDOW`) has a median
/// past `SLOW_MS`, the level under the current one. It never steps up: at the display's rate a fast frame tells
/// nothing of what a finer level would cost
#[derive(Clone, Debug)]
pub struct QualityWatch {
    level: Quality,
    intervals: Vec<f64>,
    /// The intervals' sum, added in their order
    spent: f64,
    last: f64,
    settled: f64,
}

impl QualityWatch {
    /// Watching from `level`
    #[must_use]
    pub fn new(level: Quality) -> Self {
        Self {
            level,
            intervals: Vec::with_capacity(WINDOW),
            spent: 0.0,
            last: 0.0,
            settled: 0.0,
        }
    }

    /// A frame drawn at `now` (ms), the map moving or not; `interval`: the least between two frames
    /// (`targetFrameRate`), 0 for none: a capped map is not stepped down for keeping to it. The level stepped down
    /// to, when it steps down
    pub fn frame(&mut self, now: f64, moving: bool, interval: f64) -> Option<Quality> {
        let gap = now - self.last;

        self.last = now;
        if !moving || gap > GAP_MS || now < self.settled {
            return None;
        }
        self.intervals.push(gap);
        self.spent += gap;

        let count = self.intervals.len();

        if count < WINDOW && (self.spent < WINDOW_MS || count < MIN_FRAMES) {
            return None;
        }
        self.intervals.sort_unstable_by(f64::total_cmp);

        let median = self.intervals[count / 2];

        self.intervals.clear();
        self.spent = 0.0;

        let lower = self.level.lower()?;

        if median <= SLOW_MS.max(interval * SLOW_BEATS) {
            return None;
        }
        self.level = lower;
        self.settled = now + SETTLE_MS;

        Some(lower)
    }
}

/// A map's quality as its application chose it: a level, or 'auto' (from `High`, a level lower each time the frames
/// stay slow while the map moves)
#[derive(Clone, Debug)]
pub struct MapQuality {
    level: Quality,
    /// 'auto': the frames watched
    watch: Option<QualityWatch>,
}

impl MapQuality {
    /// `level`, or 'auto' for none
    #[must_use]
    pub fn new(level: Option<Quality>) -> Self {
        Self {
            level: level.unwrap_or(Quality::High),
            watch: level.is_none().then(|| QualityWatch::new(Quality::High)),
        }
    }

    /// The level drawn
    #[must_use]
    pub const fn level(&self) -> Quality {
        self.level
    }

    /// Chooses `level`, or 'auto' for none (starting again from `High`): whether the level drawn changed
    pub fn set(&mut self, level: Option<Quality>) -> bool {
        let before = self.level;

        *self = Self::new(level);
        self.level != before
    }

    /// A frame drawn (`QualityWatch::frame`): the level stepped down to under 'auto', when it steps down
    pub fn frame(&mut self, now: f64, moving: bool, interval: f64) -> Option<Quality> {
        let lower = self.watch.as_mut()?.frame(now, moving, interval)?;

        self.level = lower;
        Some(lower)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `count` frames `every` ms apart from `start`, the map moving or not: the levels stepped down to, the time after
    fn frames(
        watch: &mut QualityWatch,
        start: f64,
        count: u32,
        every: f64,
        moving: bool,
        interval: f64,
    ) -> (Vec<Quality>, f64) {
        let steps = (0..count)
            .filter_map(|i| watch.frame(start + f64::from(i) * every, moving, interval))
            .collect();

        (steps, start + f64::from(count) * every)
    }

    #[test]
    fn slow_frames_while_moving_step_down_a_level_then_the_next_once_settled_never_under_low() {
        let mut watch = QualityWatch::new(Quality::High);
        // Smooth: 60 frames a second
        let (steps, t) = frames(&mut watch, 0.0, 200, 16.7, true, 0.0);

        assert_eq!(steps, Vec::<Quality>::new());
        // 30 a second: medium
        let (steps, t) = frames(&mut watch, t, 100, 33.0, true, 0.0);

        assert_eq!(steps, [Quality::Medium]);
        // Judged again only once settled (3 s), then low
        let (steps, t) = frames(&mut watch, t, 300, 33.0, true, 0.0);

        assert_eq!(steps, [Quality::Low]);
        assert_eq!(frames(&mut watch, t, 600, 33.0, true, 0.0).0, Vec::<Quality>::new());
    }

    #[test]
    fn a_very_slow_device_steps_down_within_seconds_all_the_same() {
        let mut watch = QualityWatch::new(Quality::High);

        // Five frames a second: two seconds of a move are ten frames
        assert_eq!(frames(&mut watch, 0.0, 12, 200.0, true, 0.0).0, [Quality::Medium]);
    }

    #[test]
    fn a_capped_map_is_not_stepped_down_for_keeping_to_its_rate_but_under_it() {
        let mut watch = QualityWatch::new(Quality::High);
        let (steps, t) = frames(&mut watch, 0.0, 200, 1000.0 / 30.0, true, 1000.0 / 30.0);

        assert_eq!(steps, Vec::<Quality>::new());
        // 15 a second
        assert_eq!(
            frames(&mut watch, t, 100, 1000.0 / 15.0, true, 1000.0 / 30.0).0,
            [Quality::Medium]
        );
    }

    #[test]
    fn slow_frames_of_a_still_map_or_far_apart_do_not_count() {
        let mut watch = QualityWatch::new(Quality::High);

        assert_eq!(frames(&mut watch, 0.0, 300, 40.0, false, 0.0).0, Vec::<Quality>::new());
        assert_eq!(
            frames(&mut watch, 20_000.0, 300, 800.0, true, 0.0).0,
            Vec::<Quality>::new()
        );
    }

    #[test]
    fn a_level_chosen_is_not_stepped_down_auto_starts_again_from_high() {
        let mut quality = MapQuality::new(Some(Quality::Medium));

        assert!(quality.frame(0.0, true, 0.0).is_none());
        assert!(quality.set(None));
        assert_eq!(quality.level(), Quality::High);
        let steps: Vec<_> = (0..12)
            .filter_map(|i| quality.frame(f64::from(i) * 200.0, true, 0.0))
            .collect();

        assert_eq!(
            (steps.as_slice(), quality.level()),
            ([Quality::Medium].as_slice(), Quality::Medium)
        );
        assert!(!quality.set(Some(Quality::Medium)));
    }

    #[test]
    fn each_level_draws_less_fewer_pixels_no_shadows_at_low_coarser_3d_tiles() {
        let [high, medium, low] = [Quality::High, Quality::Medium, Quality::Low].map(|q| q.settings(false));

        assert!(high.pixel_ratio > medium.pixel_ratio && medium.pixel_ratio > low.pixel_ratio);
        assert_eq!([high.shadows, low.shadows], [true, false]);
        assert!(low.error_scale > medium.error_scale);
    }

    #[test]
    fn on_a_touch_screen_the_workers_and_their_tiles_are_capped_at_medium_s_the_pixels_and_shadows_kept() {
        let high = Quality::High.settings(true);

        assert_eq!((high.workers, high.cached_megabytes), (2, 64.0));
        assert_eq!((high.pixel_ratio, high.shadows), (f64::INFINITY, true));
        assert_eq!(Quality::Low.settings(true), Quality::Low.settings(false));
    }
}
