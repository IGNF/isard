//! The map's time: milliseconds since 1970 (UTC, the proleptic Gregorian calendar), an `f64` as JavaScript's `Date`
//! keeps it, nothing to convert at the boundary.
//!
//! - `dates`: civil dates and CF times (`hours since 2026-10-22`) to milliseconds
//! - `feature_time`: when a feature stands, by the dates in its properties
//! - `steps`: a series of dates (the times of a raster, of a wind's fields, a clock's steps): the one shown at a time
//! - `clock`: the map's clock, set by hand or running at a speed over a range, or from step to step; moved forward by the
//!   page's frames (`Clock::advance`), it never asks for one itself
//! - `sun`: where the sun stands in the sky at a place and time, and how dark the night is under it

pub mod clock;
pub mod dates;
pub mod feature_time;
pub mod steps;
pub mod sun;
