//! What a test does without a GPU to draw with. Apart from the scenes: tests that share none of them read it alone.

/// Says that a test is left out for want of an adapter; in CI fails instead, where every picture would pass undrawn
pub fn no_adapter(error: &dyn std::fmt::Display) {
    assert!(
        std::env::var_os("CI").is_none(),
        "no adapter to draw natively ({error})"
    );
    eprintln!("skipped: no adapter to draw natively ({error})");
}
