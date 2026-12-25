//! What a military symbol costs (`defense::symbols::image`): the first one, which reads the symbols' tables, the
//! first one with letters, which reads their outlines, then the following ones (an infantry platoon, a brigade's
//! headquarters with letters in its icon, a platoon with four fields) at the size the SDK's default gives on a
//! screen of ratio 2.
//! `cargo bench -p isard-layers --features military-symbols --bench military_symbols`.

use criterion::{Criterion, criterion_group};
use isard_layers::defense::symbols::image;
use std::hint::black_box;
use std::time::Instant;

/// A friendly infantry platoon: a frame, a cross, an echelon
const PLATOON: &str = "SFGPUCI----D---";

/// A hostile military police brigade's headquarters: letters in the icon
const WITH_LETTERS: &str = "SHGPUUP---AH---";

/// A platoon's fields: its designation, its higher formation, a comment and a date and time
const FIELDS: &str =
    r#"{"uniqueDesignation":"1-2","higherFormation":"3/7 INF","staffComments":"RELIEF","dtg":"241200ZDEC26"}"#;

/// The symbols' size: 30 CSS pixels on a screen of ratio 2
const SIZE: f64 = 60.0;

fn following(c: &mut Criterion) {
    let mut group = c.benchmark_group("defense::symbols::image");

    for (name, sidc, fields) in [
        ("a platoon", PLATOON, "{}"),
        ("letters in the icon", WITH_LETTERS, "{}"),
        ("a platoon with fields", PLATOON, FIELDS),
    ] {
        group.bench_function(name, |b| b.iter(|| image(black_box(sidc), SIZE, black_box(fields))));
    }
    group.finish();
}

criterion_group!(benches, following);

fn main() {
    // The first calls are timed once, by hand: what they read is read once per process
    for (what, sidc) in [
        ("the first symbol (the tables read)", PLATOON),
        ("the first with letters (their outlines read)", WITH_LETTERS),
    ] {
        let start = Instant::now();

        assert!(image(sidc, SIZE, "{}").is_some());
        println!("{what}: {:.2} ms", start.elapsed().as_secs_f64() * 1000.0);
    }
    benches();
    Criterion::default().configure_from_args().final_summary();
}
