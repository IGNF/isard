//! What planning a reprojected tile costs (`xyz::reprojection`): a Web Mercator tile of Paris at level 15 from the
//! Géoplateforme's Lambert-93 grid (289 points projected, the level and source tiles found, the mesh in the mosaic),
//! and a polar cap from tiles in longitudes and latitudes. `cargo bench -p isard-layers --bench reprojection`.

use criterion::{Criterion, criterion_group, criterion_main};
use isard_geodesy::crs::Crs;
use isard_layers::xyz::reprojection::{Matrix, Reprojection, equirectangular};
use std::hint::black_box;

/// The Géoplateforme's Lambert-93 levels 6 to 20 over France
fn lambert93() -> Vec<Matrix> {
    (6..=20)
        .map(|level| {
            let resolution = 209_715.2 / f64::from(1u32 << level);

            Matrix {
                id: level.to_string(),
                resolution,
                resolution_y: resolution,
                origin: [0.0, 12_000_000.0],
                tile_width: 256.0,
                tile_height: 256.0,
                matrix_width: f64::INFINITY,
                matrix_height: f64::INFINITY,
                limits: None,
            }
        })
        .collect()
}

fn plans(c: &mut Criterion) {
    let mut lambert = Crs::from_epsg(2154).expect("Lambert-93 is built in");
    let grid = Reprojection::new(lambert93(), Some([-5.5, 41.0, 10.0, 51.5]), &mut lambert);
    let template = "https://data.geopf.fr/wmts?TILEMATRIX={z}&TILECOL={x}&TILEROW={y}";

    c.bench_function("reprojection::plan_tile, Lambert-93 z15 Paris", |b| {
        b.iter(|| grid.plan_tile(template, black_box((15, 16_597, 11_273)), 256.0, &mut lambert));
    });

    let mut lon_lat = Crs::from_epsg(4326).expect("longitudes and latitudes are built in");
    let world = Reprojection::new(equirectangular(0, 7), None, &mut lon_lat);

    c.bench_function("reprojection::plan_cap, longitudes and latitudes, 512 px", |b| {
        b.iter(|| world.plan_cap("{z}/{y}/{x}", black_box(true), 512.0, &mut lon_lat));
    });
}

criterion_group!(benches, plans);
criterion_main!(benches);
