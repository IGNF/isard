//! Where the pictures are taken and their size, and how two of them are compared (pixelmatch's, as the visual tests).
//! Apart from the scenes: the application's own tests (`src/app/military.rs`, `tactical.rs`, `metal.rs`) read it alone.

/// Where the camera looks (`blocks_alone`'s)
pub const CENTER: (f64, f64) = (6.865, 45.832);

/// The pictures' width (device pixels)
pub const WIDTH: u32 = 640;

/// The pictures' height (device pixels)
pub const HEIGHT: u32 = 400;

/// pixelmatch's threshold of a pixel apart (its color distance's square root, 0 to 1)
pub const THRESHOLD: f64 = 0.1;

/// The share of pixels apart past which two pictures differ
pub const MAX_DIFF: f64 = 0.005;

/// pixelmatch's color distance between two opaque pixels (YIQ, squared, weighted)
#[must_use]
fn color_delta(a: [u8; 4], b: [u8; 4]) -> f64 {
    let yiq = |p: [u8; 4]| {
        let [r, g, b] = [p[0], p[1], p[2]].map(f64::from);

        [
            r * 0.298_895_31 + g * 0.586_622_47 + b * 0.114_482_23,
            r * 0.595_977_99 - g * 0.274_176_10 - b * 0.321_801_89,
            r * 0.211_470_17 - g * 0.522_617_11 + b * 0.311_146_94,
        ]
    };
    let ([ya, ia, qa], [yb, ib, qb]) = (yiq(a), yiq(b));

    0.5053 * (ya - yb).powi(2) + 0.299 * (ia - ib).powi(2) + 0.1957 * (qa - qb).powi(2)
}

/// Whether two pixels are apart, as pixelmatch says it at `THRESHOLD`: 35 215 is the largest `color_delta`
#[must_use]
pub fn differ(a: [u8; 4], b: [u8; 4]) -> bool {
    color_delta(a, b) > 35_215.0 * THRESHOLD * THRESHOLD
}
