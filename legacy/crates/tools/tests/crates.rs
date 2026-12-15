//! Each crate played on its own through the command line, on the repository's fixtures: `isard inspect` on a COPC
//! file's head and chunk, a whole LAZ file, a GRIB2 and a NetCDF file and 3D tiles; `isard tiles` and `isard draws` on
//! a camera. The binary built by Cargo, run as a user runs it.

use std::path::PathBuf;
use std::process::Command;

/// A path from the repository's root
fn path(relative: &str) -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .join(relative)
        .display()
        .to_string()
}

/// What `isard <words>` prints, the command having succeeded
fn isard(words: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_isard"))
        .args(words)
        .output()
        .expect("the binary runs");

    assert!(
        output.status.success(),
        "isard {words:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    String::from_utf8(output.stdout).expect("UTF-8")
}

#[test]
fn a_copc_head_its_page_and_a_chunk() {
    let head = path("crates/domain/layers/data/lidar/paris_header.bin");
    let alone = isard(&["inspect", &head]);

    assert!(
        alone.contains("point format 6, 30 bytes a record, 15511179 points"),
        "{alone}"
    );
    assert!(alone.contains("EPSG:2154, \"RGF93 v1 / Lambert-93\""), "{alone}");
    assert!(alone.contains("give it with --page"), "{alone}");

    let page = path("crates/domain/layers/data/lidar/paris_page.bin");
    let chunk = path("crates/domain/layers/data/lidar/paris_4-4-10-1.laz");
    let decoded = isard(&["inspect", &head, "--page", &page, "--chunk", &chunk]);

    assert!(
        decoded.contains("401 nodes down to depth 5, 15511179 points"),
        "{decoded}"
    );
    assert!(
        decoded.contains("node 4-4-10-1 (isard_layers::lidar::points::copc_vertices)"),
        "{decoded}"
    );
    // A roof of Notre-Dame: buildings only
    assert!(decoded.contains("1543 vertices"), "{decoded}");
    assert!(decoded.contains("classes: 6 building (1543)"), "{decoded}");
}

#[test]
fn a_whole_laz_file_decoded() {
    let report = isard(&["inspect", &path("crates/domain/layers/data/lidar/ept_usgs_2-0-2-2.laz")]);

    assert!(report.contains("LAZ of LAS 1.2"), "{report}");
    assert!(report.contains("13 vertices"), "{report}");
}

#[test]
fn weather_grids() {
    let gfs = isard(&["inspect", &path("examples/wind/gfs-wind-10m.grib2")]);

    assert!(
        gfs.contains("GRIB2 (isard_layers::fields::grib::read): 10 grids"),
        "{gfs}"
    );
    assert!(
        gfs.contains("UGRD (eastward_wind), height above ground 10, 2026-10-22 00:00"),
        "{gfs}"
    );
    assert!(
        gfs.contains("360 × 181, lon 0 to 359, lat -90 to 90; min -35.715 mean 0.196"),
        "{gfs}"
    );

    let netcdf = isard(&["inspect", &path("crates/domain/layers/data/fields/wind_cf.nc")]);

    assert!(
        netcdf.contains("classic NetCDF (isard_layers::fields::netcdf::read): 4 grids"),
        "{netcdf}"
    );
}

#[test]
fn tiles_of_3d_tiles() {
    let b3dm = isard(&["inspect", &path("crates/domain/layers/data/tiles3d/lille_L11_00.b3dm")]);

    assert!(b3dm.contains("Batched 3D Model (b3dm) 1"), "{b3dm}");
    assert!(b3dm.contains("59 vertices, 57 triangles, 1 textured"), "{b3dm}");
    assert!(b3dm.contains("image/jpeg"), "{b3dm}");

    // Its Draco geometry decoded here, as the native engine does
    let draco = isard(&["inspect", &path("crates/technique/graphic-engine/data/lille_draco.glb")]);

    assert!(draco.contains("57 triangles"), "{draco}");

    let pnts = isard(&["inspect", &path("crates/domain/layers/data/tiles3d/pointCloudRGB.pnts")]);

    assert!(pnts.contains("1000 points, colored"), "{pnts}");

    let i3dm = isard(&[
        "inspect",
        &path("crates/domain/layers/data/tiles3d/instancedWithBatchTable.i3dm"),
    ]);

    assert!(i3dm.contains("features: 25, their properties Height"), "{i3dm}");
}

#[test]
fn the_camera_chooses_the_tiles() {
    let flat = isard(&["tiles", "--center", "2.35,48.85", "--zoom", "15", "--pitch", "60"]);

    assert!(flat.contains("Web Mercator"), "{flat}");
    assert!(flat.contains("  z16 "), "{flat}");

    let globe = isard(&["tiles", "--zoom", "6", "--globe"]);

    assert!(globe.contains("globe: blend 0.50"), "{globe}");
}

#[test]
fn a_scene_s_draws() {
    let report = isard(&["draws", "--blocks", "2"]);

    assert!(report.contains("2 × 2 blocks and 4 circles"), "{report}");
    assert!(
        report.contains("draw 0: Blocks { translucent: false, source: Batches }"),
        "{report}"
    );
    assert!(report.contains("2 passes"), "{report}");
}
