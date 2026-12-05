//! A series of steps: dates sorted from the earliest (a raster's times, a wind's fields, a clock's steps), and the one
//! shown at a time. The one version of it: a raster's `{time}`, a flow's fields and the clock's steps all read it here.

/// The index of the last step at or before `time`, or of the first when they are all after it; none in an empty series.
/// `steps` sorted from the earliest
#[must_use]
pub fn at_or_before(steps: &[f64], time: f64) -> Option<usize> {
    if steps.is_empty() {
        return None;
    }

    Some(steps.partition_point(|&t| t <= time).saturating_sub(1))
}

/// The index of the first step after `time`, none past the last. `steps` sorted from the earliest
#[must_use]
pub fn next_after(steps: &[f64], time: f64) -> Option<usize> {
    let next = steps.partition_point(|&t| t <= time);

    (next < steps.len()).then_some(next)
}

/// The steps around `time`, to blend between: the one at or before it and the one after it; the first alone before
/// them all, the last alone after them. `steps` sorted from the earliest
#[must_use]
pub fn around(steps: &[f64], time: f64) -> (Option<usize>, Option<usize>) {
    let before = at_or_before(steps, time);
    let reached = before.is_some_and(|i| steps[i] <= time);

    (before, if reached { next_after(steps, time) } else { None })
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEPS: [f64; 3] = [10.0, 20.0, 30.0];

    #[test]
    fn the_step_at_or_before_a_time_is_the_first_before_them_all() {
        assert_eq!(at_or_before(&STEPS, 5.0), Some(0));
        assert_eq!(at_or_before(&STEPS, 20.0), Some(1));
        assert_eq!(at_or_before(&STEPS, 25.0), Some(1));
        assert_eq!(at_or_before(&STEPS, 99.0), Some(2));
        assert_eq!(at_or_before(&[], 1.0), None);
    }

    #[test]
    fn the_next_step_is_none_past_the_last() {
        assert_eq!(next_after(&STEPS, 5.0), Some(0));
        assert_eq!(next_after(&STEPS, 10.0), Some(1));
        assert_eq!(next_after(&STEPS, 30.0), None);
    }

    #[test]
    fn the_steps_around_a_time_are_alone_at_the_ends() {
        assert_eq!(around(&STEPS, 15.0), (Some(0), Some(1)));
        assert_eq!(around(&STEPS, 20.0), (Some(1), Some(2)));
        assert_eq!(around(&STEPS, 5.0), (Some(0), None));
        assert_eq!(around(&STEPS, 30.0), (Some(2), None));
        assert_eq!(around(&[], 0.0), (None, None));
    }
}
