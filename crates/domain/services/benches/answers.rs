//! What reading an answer costs, natively: a completion, a route, the Géoplateforme's WMTS capabilities (the part
//! recorded for the tests) and an OGC API's collections, from the contract's recorded answers
//! (`tests/fixtures/services/`). In the browser, the SDK's micro-benchmark (`scripts/perf/services.ts`) measures the
//! same through the module, against main's TypeScript.

use criterion::{Criterion, criterion_group, criterion_main};
use isard_services::catalog::{ogc_api, wmts};
use isard_services::geoplateforme::{read_completion, read_route};
use std::hint::black_box;
use std::path::PathBuf;

fn answer(file: &str) -> Vec<u8> {
    std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../tests/fixtures/services")
            .join(file),
    )
    .unwrap()
}

fn answers(c: &mut Criterion) {
    let completion = answer("completion-strasbourg.json");
    let route = answer("route-car.json");
    let capabilities = answer("wmts-capabilities.xml");
    let collections = answer("collections-nrw.json");

    c.bench_function("completion", |b| {
        b.iter(|| read_completion(black_box(&completion)).unwrap());
    });
    c.bench_function("route", |b| {
        b.iter(|| read_route(black_box(&route)).unwrap());
    });
    c.bench_function("wmts capabilities", |b| {
        b.iter(|| wmts::read(black_box(&capabilities)).unwrap());
    });
    c.bench_function("ogc api collections", |b| {
        b.iter(|| ogc_api::parse(black_box(&collections), "https://a.org/collections?f=json").unwrap());
    });
}

criterion_group!(benches, answers);
criterion_main!(benches);
