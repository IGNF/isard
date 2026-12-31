//! A map's quality: what it draws less of on a device that cannot keep up. Each level a ceiling on the pixels drawn
//! (the device's pixel ratio capped: a high-density screen draws four times the pixels of its CSS size), the sun's
//! shadows (the solid scene drawn twice more for them: the sun's map, the camera's depth), how far the 3D Tiles are
//! refined (the largest screen-space error allowed multiplied: fewer, coarser tiles far away) and how far toward the
//! horizon the vector tiles go (a city's tiles there carry its whole detail over square kilometres, mostly above the
//! screen's top edge: Paris tilted 65° on a phone, 940 MB of a page against 720 without them, the view the same).
//! 'auto' adapts what a moving map draws to the time its frames take, down and up again (`QualityWatch`): its pixels
//! first, then the levels.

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

    /// The level over it, for 'auto'; none over `High`
    #[must_use]
    pub const fn higher(self) -> Option<Self> {
        match self {
            Self::High => None,
            Self::Medium => Some(Self::High),
            Self::Low => Some(Self::Medium),
        }
    }
}

/// The pixel ratios a moving map is lowered to, the highest first. Few and far apart: each change makes the canvas and
/// the frame's targets again. Not under 0.75: a label's strokes and a line of a pixel break up
const PIXEL_RATIOS: [f64; 4] = [2.0, 1.5, 1.0, 0.75];

/// The frames of a move judged together: `WINDOW_MS` of them, at least `MIN_FRAMES`; a gap past `GAP_MS` between two
/// frames is no move (the map was still, the page hidden)
const WINDOW_MS: f64 = 500.0;
const MIN_FRAMES: usize = 8;
const GAP_MS: f64 = 500.0;
/// The interval between two frames aimed at: 60 a second, on a faster display too
const BEAT_MS: f64 = 1000.0 / 60.0;
/// The mean interval, in beats, past which the frames are slow (45 a second) and up to which they are fast (49 a
/// second, a 50 Hz display included); between the two, nothing changes
const SLOW: f64 = 1.32;
const FAST: f64 = 1.23;
/// The page's share of the interval past which it is the page that is slow, not the GPU: fewer pixels do not help it
const PAGE_BOUND: f64 = 0.5;
/// What is left of the interval once everything is lowered, past which lowering did not help
const NO_GAIN: f64 = 0.85;
/// After a change, the time before the frames are judged: the targets made again, the tiles of another level loaded
const PIXELS_SETTLE_MS: f64 = 250.0;
const LEVEL_SETTLE_MS: f64 = 2000.0;
/// The wait before trying a step up; doubled up to `MOST_WAIT_MS` each time the frames are slow again before
/// `PROVEN_MS` of moves
const WAIT_MS: f64 = 3000.0;
const MOST_WAIT_MS: f64 = 60_000.0;
const PROVEN_MS: f64 = 10_000.0;
/// How long the map stands still before it is drawn sharp again: a wheel turned notch by notch is one move
const REST_MS: f64 = 200.0;

/// What 'auto' draws of a moving map: a level, and the highest pixel ratio (infinite: the device's)
#[derive(Clone, Copy, Debug, PartialEq)]
struct Step {
    level: Quality,
    pixel_ratio: f64,
}

const FULL: Step = Step {
    level: Quality::High,
    pixel_ratio: f64::INFINITY,
};

impl Step {
    /// The step under it for frames `mean` ms apart where `beat` is wanted, on a device of `device_ratio`: the pixels
    /// first, as few as the frames ask for, then the level; the level alone when the page is what is slow
    /// (`page_bound`)
    fn lower(self, (mean, beat): (f64, f64), page_bound: bool, device_ratio: f64) -> Option<Self> {
        let drawn = self.pixel_ratio.min(device_ratio);
        // The GPU's time follows the pixels: the square of their ratio
        let affordable = drawn * (beat / mean).sqrt();
        let mut under = PIXEL_RATIOS.into_iter().filter(|ratio| !page_bound && *ratio < drawn);
        let pixel_ratio = under
            .clone()
            .find(|ratio| *ratio <= affordable)
            .or_else(|| under.next_back());

        if let Some(pixel_ratio) = pixel_ratio {
            return Some(Self { pixel_ratio, ..self });
        }

        self.level.lower().map(|level| Self { level, ..self })
    }

    /// The step over it, on a device of `device_ratio`: the level first (a still map shows it too), then the pixels
    fn higher(self, device_ratio: f64) -> Option<Self> {
        if let Some(level) = self.level.higher() {
            return Some(Self { level, ..self });
        }
        if self.pixel_ratio.is_infinite() {
            return None;
        }

        let pixel_ratio = PIXEL_RATIOS
            .into_iter()
            .rev()
            .find(|ratio| *ratio > self.pixel_ratio && *ratio < device_ratio)
            .unwrap_or(f64::INFINITY);

        Some(Self { pixel_ratio, ..self })
    }
}

/// A frame about to be drawn, as 'auto' sees it
#[derive(Clone, Copy, Debug)]
pub struct WatchedFrame {
    /// Its time (ms)
    pub now: f64,
    /// The camera is moving
    pub moving: bool,
    /// The least time between two frames (`targetFrameRate`, ms), 0 for none
    pub interval: f64,
    /// The time the frame before took on the page's main thread (ms)
    pub page_ms: f64,
    /// The device's pixel ratio
    pub device_ratio: f64,
}

/// What 'auto' changed
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// The pixels drawn only
    Pixels,
    /// The level, and maybe the pixels
    Level,
}

/// 'auto': the intervals between the frames of a move. WebGPU does not say that the GPU is busy, with this map or with
/// another application: late frames do. Slow ones step down at once. Fast ones step up after a wait, as a try: at the
/// display's rate, a fast frame does not say what more pixels would cost. A try that fails goes back after half a
/// second and doubles the wait, so a weak device settles.
#[derive(Clone, Debug)]
pub struct QualityWatch {
    step: Step,
    /// The map stands still: drawn at the device's pixel ratio
    sharp: bool,
    /// The intervals between the frames of the window, and the page's time in each
    intervals: Vec<f64>,
    pages: Vec<f64>,
    last: f64,
    /// When the step changed, when its frames are judged from, and the time moved with it since
    changed: f64,
    settled: f64,
    held: f64,
    /// The step left by the last step up, to go back to
    tried_from: Option<Step>,
    wait: f64,
    /// The interval before the first step down, compared once everything is lowered
    before: Option<f64>,
    /// The slow interval that lowering everything did not cure (a slow page, a display capped at 30 frames a second),
    /// 0 for none: only slower frames are slow
    accepted: f64,
}

impl Default for QualityWatch {
    fn default() -> Self {
        Self {
            step: FULL,
            sharp: true,
            intervals: Vec::new(),
            pages: Vec::new(),
            last: f64::NEG_INFINITY,
            changed: f64::NEG_INFINITY,
            settled: f64::NEG_INFINITY,
            held: 0.0,
            tried_from: None,
            wait: WAIT_MS,
            before: None,
            accepted: 0.0,
        }
    }
}

impl QualityWatch {
    /// The highest pixel ratio drawn now
    fn pixel_ratio(&self) -> f64 {
        if self.sharp {
            f64::INFINITY
        } else {
            self.step.pixel_ratio
        }
    }

    /// `frame` about to be drawn: what it draws otherwise than the one before
    pub fn frame(&mut self, frame: &WatchedFrame) -> Option<Change> {
        let gap = frame.now - self.last;

        self.last = frame.now;
        if !frame.moving {
            return None;
        }
        // A move starts, at the pixels of the last one: the frame before was a still map's
        if self.sharp {
            self.sharp = false;

            return self.step.pixel_ratio.is_finite().then_some(Change::Pixels);
        }
        if gap <= 0.0 || gap > GAP_MS {
            return None;
        }
        self.held += gap;
        if frame.now < self.settled {
            return None;
        }
        self.intervals.push(gap);
        self.pages.push(frame.page_ms);
        if self.intervals.len() < MIN_FRAMES || self.intervals.iter().sum::<f64>() < WINDOW_MS {
            return None;
        }

        let mean = mean_without_longest(&mut self.intervals);
        let page = mean_without_longest(&mut self.pages);
        let next = self.judge(mean, page, frame)?;

        self.change(next, frame.now)
    }

    /// The step the frames ask for, `mean` ms apart, `page` ms of them on the page's main thread
    fn judge(&mut self, mean: f64, page: f64, frame: &WatchedFrame) -> Option<Step> {
        let beat = frame.interval.max(BEAT_MS);

        // Fluid here: whatever slows the map later is another load
        if mean <= beat * FAST {
            (self.accepted, self.before) = (0.0, None);
        }
        if mean > (beat * SLOW).max(self.accepted * 1.2) {
            return self.slower((mean, beat), page > mean * PAGE_BOUND, frame.device_ratio);
        }

        let wait = if self.tried_from.is_some() { WAIT_MS } else { self.wait };

        if mean > (beat * FAST).max(self.accepted * 1.1) || frame.now - self.changed < wait {
            return None;
        }

        let higher = self.step.higher(frame.device_ratio)?;

        self.tried_from = Some(self.step);
        Some(higher)
    }

    /// The step for slow frames: back from a step up that just failed, else a step down; from the last one, `FULL`
    /// again when none of them helped
    fn slower(&mut self, (mean, beat): (f64, f64), page_bound: bool, device_ratio: f64) -> Option<Step> {
        if let Some(from) = self.tried_from.take() {
            if self.held < PROVEN_MS {
                self.wait = (self.wait * 2.0).min(MOST_WAIT_MS);

                return Some(from);
            }
            self.wait = WAIT_MS;
        }
        if let Some(lower) = self.step.lower((mean, beat), page_bound, device_ratio) {
            if self.step == FULL {
                self.before = Some(mean);
            }

            return Some(lower);
        }
        // Compared once: later, the load itself may have grown
        if mean <= self.before.take()? * NO_GAIN {
            return None;
        }
        self.accepted = mean;

        Some(FULL)
    }

    /// Draws `next` from `now` on
    fn change(&mut self, next: Step, now: f64) -> Option<Change> {
        let (change, settle) = if next.level == self.step.level {
            (Change::Pixels, PIXELS_SETTLE_MS)
        } else {
            (Change::Level, LEVEL_SETTLE_MS)
        };

        (self.step, self.changed, self.settled, self.held) = (next, now, now + settle, 0.0);

        Some(change)
    }
}

/// The mean of `values` without the longest tenth of them, one at least (a tile uploaded, a pause of the page), and
/// `values` emptied
fn mean_without_longest(values: &mut Vec<f64>) -> f64 {
    values.sort_unstable_by(f64::total_cmp);
    values.truncate(values.len() - values.len().div_ceil(10));

    let mean = values.iter().sum::<f64>() / values.len() as f64;

    values.clear();
    mean
}

/// A map's quality as its application chose it: a level, or 'auto' (from `High`, less while the frames of its moves are
/// slow)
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
            watch: level.is_none().then(QualityWatch::default),
        }
    }

    /// The level drawn
    #[must_use]
    pub const fn level(&self) -> Quality {
        self.level
    }

    /// The highest pixel ratio drawn now: the level's, or under 'auto' that of the move, the device's at rest
    #[must_use]
    pub fn pixel_ratio(&self) -> f64 {
        self.watch
            .as_ref()
            .map_or_else(|| self.level.settings(false).pixel_ratio, QualityWatch::pixel_ratio)
    }

    /// Chooses `level`, or 'auto' for none (starting again from `High`): whether what is drawn changed
    pub fn set(&mut self, level: Option<Quality>) -> bool {
        let before = (self.level, self.pixel_ratio());

        *self = Self::new(level);
        (self.level, self.pixel_ratio()) != before
    }

    /// `frame` about to be drawn (`QualityWatch::frame`): what 'auto' changes from it on
    pub fn frame(&mut self, frame: &WatchedFrame) -> Option<Change> {
        let watch = self.watch.as_mut()?;
        let change = watch.frame(frame);

        self.level = watch.step.level;
        change
    }

    /// The time (ms) the map stands still before it is drawn sharp again (`sharpen`); none when it is sharp
    #[must_use]
    pub fn sharpen_delay(&self) -> Option<f64> {
        (self.watch.is_some() && self.pixel_ratio().is_finite()).then_some(REST_MS)
    }

    /// The map stands still: drawn at the device's pixel ratio until it moves
    pub fn sharpen(&mut self) {
        if let Some(watch) = &mut self.watch {
            watch.sharp = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A device drawing a map that keeps moving, frame after frame
    struct Device {
        quality: MapQuality,
        now: f64,
        /// The display's refresh (ms)
        refresh: f64,
        device_ratio: f64,
        /// The least time between two frames (`targetFrameRate`, ms)
        interval: f64,
        /// A frame's time on the page's main thread (ms)
        page_ms: f64,
        /// A frame's time on the GPU (ms): whatever its pixels, and at one pixel a CSS pixel
        fixed_ms: f64,
        pixels_ms: f64,
        /// The steps drawn, each with the time it was taken at
        steps: Vec<(f64, Quality, f64)>,
    }

    impl Device {
        /// A display at 60 Hz of two pixels a CSS pixel; the GPU's time at one of them
        fn new(pixels_ms: f64) -> Self {
            Self {
                quality: MapQuality::new(None),
                now: 1000.0,
                refresh: 1000.0 / 60.0,
                device_ratio: 2.0,
                interval: 0.0,
                page_ms: 3.0,
                fixed_ms: 1.0,
                pixels_ms,
                steps: Vec::new(),
            }
        }

        /// The time between two frames: what the page or the GPU takes, up to the next refresh
        fn frame_ms(&self) -> f64 {
            let ratio = self.quality.pixel_ratio().min(self.device_ratio);
            let gpu = self.fixed_ms + self.pixels_ms * ratio * ratio;
            let work = gpu.max(self.page_ms).max(self.interval);

            (work / self.refresh - 1e-6).ceil() * self.refresh
        }

        fn frame(&mut self, after: f64) {
            self.now += after;

            let change = self.quality.frame(&WatchedFrame {
                now: self.now,
                moving: true,
                interval: self.interval,
                page_ms: self.page_ms,
                device_ratio: self.device_ratio,
            });

            if change.is_some() {
                self.steps
                    .push((self.now, self.quality.level(), self.quality.pixel_ratio()));
            }
        }

        /// The map moves for `seconds`
        fn moves(&mut self, seconds: f64) -> &mut Self {
            let end = self.now + seconds * 1000.0;

            while self.now < end {
                self.frame(self.frame_ms());
            }

            self
        }

        fn drawn(&self) -> (Quality, f64) {
            (self.quality.level(), self.quality.pixel_ratio())
        }
    }

    const FULL_DRAWN: (Quality, f64) = (Quality::High, f64::INFINITY);

    #[test]
    fn a_device_that_keeps_up_draws_everything_at_60_90_and_120_hz() {
        for hertz in [50.0, 60.0, 90.0, 120.0] {
            let mut device = Device::new(1.0);

            device.refresh = 1000.0 / hertz;
            assert!(device.moves(60.0).steps.is_empty(), "{hertz} Hz: {:?}", device.steps);
        }
    }

    #[test]
    fn a_120_hz_display_drawn_at_60_is_fluid_and_under_it_is_not() {
        // 13 ms: every other refresh
        let mut device = Device::new(3.0);

        device.refresh = 1000.0 / 120.0;
        assert!(device.moves(60.0).steps.is_empty());
        // 29 ms: every fourth
        device.pixels_ms = 7.0;
        device.moves(2.0);
        assert!(device.quality.pixel_ratio() < 2.0);
        assert!(device.frame_ms() < 17.0);
    }

    #[test]
    fn a_weak_gpu_draws_fewer_pixels_within_a_second_and_keeps_its_level() {
        // 49 ms at two pixels a CSS pixel, 13 at one
        let mut device = Device::new(12.0);

        device.moves(1.0);
        assert_eq!(device.drawn(), (Quality::High, 1.0));
        assert!(device.frame_ms() < 17.0);
    }

    #[test]
    fn a_weak_gpu_settles_its_tries_of_more_pixels_further_and_further_apart() {
        let mut device = Device::new(12.0);

        device.moves(300.0);

        let tries: Vec<f64> = device
            .steps
            .iter()
            .filter(|(.., ratio)| *ratio > 1.0)
            .map(|(at, ..)| *at)
            .collect();
        let waits: Vec<f64> = tries.windows(2).map(|pair| pair[1] - pair[0]).collect();

        assert!((4..=9).contains(&tries.len()), "{tries:?}");
        assert!(waits.windows(2).all(|pair| pair[1] > pair[0] * 0.95), "{waits:?}");
        assert!(device.steps.iter().all(|(_, level, _)| *level == Quality::High));
    }

    #[test]
    fn a_gpu_busy_for_ten_seconds_gets_fewer_pixels_then_all_of_them_again() {
        let mut device = Device::new(2.0);

        assert!(device.moves(10.0).steps.is_empty());
        // A game beside the map: its frames take six times as long
        (device.fixed_ms, device.pixels_ms) = (4.0, 12.0);
        device.moves(2.0);
        assert!(device.frame_ms() < 17.0);
        device.moves(8.0);
        // Closed
        (device.fixed_ms, device.pixels_ms) = (1.0, 2.0);
        device.moves(35.0);
        assert_eq!(device.drawn(), FULL_DRAWN);

        let steps = device.steps.len();

        assert_eq!(device.moves(60.0).steps.len(), steps);
    }

    #[test]
    fn long_frames_alone_change_nothing() {
        let mut device = Device::new(1.0);

        for _ in 0..20 {
            device.moves(1.0).frame(300.0);
        }
        assert!(device.steps.is_empty(), "{:?}", device.steps);
    }

    #[test]
    fn a_capped_map_is_judged_against_its_rate() {
        let mut device = Device::new(1.0);

        device.interval = 1000.0 / 30.0;
        assert!(device.moves(30.0).steps.is_empty());
        // 61 ms a frame: 15 a second
        device.pixels_ms = 15.0;
        device.moves(2.0);
        assert!(device.quality.pixel_ratio() < 2.0);
    }

    #[test]
    fn a_slow_page_lowers_its_levels_not_its_pixels_and_is_let_be_when_that_does_not_help() {
        let mut device = Device::new(1.0);

        device.page_ms = 45.0;
        device.moves(60.0);

        let levels: Vec<Quality> = device.steps.iter().map(|(_, level, _)| *level).collect();

        assert_eq!(levels, [Quality::Medium, Quality::Low, Quality::High]);
        assert!(device.steps.iter().all(|(.., ratio)| ratio.is_infinite()));
    }

    #[test]
    fn a_display_capped_at_30_is_drawn_whole_and_still_adapts_to_a_busy_gpu() {
        let mut device = Device::new(1.0);

        device.refresh = 1000.0 / 30.0;
        device.moves(30.0);
        assert_eq!(device.drawn(), FULL_DRAWN);

        let steps = device.steps.len();

        assert_eq!(device.moves(60.0).steps.len(), steps);
        device.pixels_ms = 20.0;
        device.moves(3.0);
        assert!(device.quality.pixel_ratio() < 2.0);
        device.pixels_ms = 1.0;
        device.moves(60.0);
        assert_eq!(device.drawn(), FULL_DRAWN);
    }

    #[test]
    fn a_gpu_slow_whatever_the_pixels_steps_down_the_levels_then_and_stays_when_they_help() {
        let mut device = Device::new(10.0);

        device.fixed_ms = 30.0;
        device.moves(20.0);
        assert_eq!(device.drawn(), (Quality::Low, 0.75));
    }

    #[test]
    fn a_still_map_is_sharp_and_its_next_move_starts_at_the_pixels_of_the_last() {
        let mut device = Device::new(12.0);

        assert_eq!(device.quality.sharpen_delay(), None);
        device.moves(1.0);
        assert!(device.quality.sharpen_delay().is_some());
        device.quality.sharpen();
        assert_eq!((device.quality.sharpen_delay(), device.drawn()), (None, FULL_DRAWN));
        device.frame(5000.0);
        assert_eq!(device.drawn(), (Quality::High, 1.0));
    }

    #[test]
    fn slow_frames_of_a_still_map_or_far_apart_do_not_count() {
        let mut device = Device::new(1.0);

        for i in 0..300 {
            let change = device.quality.frame(&WatchedFrame {
                now: f64::from(i) * 40.0,
                moving: false,
                interval: 0.0,
                page_ms: 3.0,
                device_ratio: 2.0,
            });

            assert_eq!(change, None);
        }
        device.now = 20_000.0;
        for _ in 0..300 {
            device.frame(800.0);
        }
        assert!(device.steps.is_empty(), "{:?}", device.steps);
    }

    #[test]
    fn a_level_chosen_stays_whatever_the_frames_and_auto_starts_again_from_high() {
        let mut device = Device::new(60.0);

        device.quality = MapQuality::new(Some(Quality::Medium));
        assert!(device.moves(10.0).steps.is_empty());
        assert_eq!(device.drawn(), (Quality::Medium, 1.5));
        assert!(device.quality.set(None));
        assert_eq!(device.drawn(), FULL_DRAWN);
        // At high already
        assert!(!device.quality.set(Some(Quality::High)));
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
