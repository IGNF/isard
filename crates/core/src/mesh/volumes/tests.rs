use super::*;

/// A square of 0.01 Mercator (some 400 km), its feature 7
fn square() -> VolumeMesh {
    let points = [
        DVec2::new(0.5, 0.3),
        DVec2::new(0.51, 0.3),
        DVec2::new(0.51, 0.31),
        DVec2::new(0.5, 0.31),
    ];

    volume_mesh(
        &Polygons {
            points: &points,
            ring_start: &[0, 4],
            polygon_start: &[0, 1],
        },
        &[7],
    )
}

#[test]
fn a_prism_of_floor_ceiling_and_walls_relative_to_its_center() {
    let mesh = square();

    assert!((mesh.origin - DVec2::new(0.505, 0.305)).length() < 1e-12);
    assert_eq!(mesh.indices.len() % 3, 0);
    assert!(mesh.vertices.iter().all(|v| v.feature == 7));
    assert!(mesh.vertices.iter().any(|v| v.level == 0.0));
    assert!(mesh.vertices.iter().any(|v| v.level > 0.5));
    // The offsets within half the square of the center, their two parts adding up
    assert!(
        mesh.vertices
            .iter()
            .all(|v| (f64::from(v.hi[0]) + f64::from(v.lo[0])).abs() <= 0.005 + 1e-9)
    );
}

#[test]
fn its_walls_cut_into_short_edges_to_follow_the_relief() {
    let mesh = square();
    // The floor's vertices along the south side (y = 0.3, offset -0.005): many, not its two corners alone
    let south = mesh
        .vertices
        .iter()
        .filter(|v| v.level == 0.0 && (f64::from(v.hi[1]) + f64::from(v.lo[1]) + 0.005).abs() < 1e-9)
        .count();

    assert!(south > 16, "{south}");
}

#[test]
fn nothing_from_no_points() {
    let mesh = volume_mesh(
        &Polygons {
            points: &[],
            ring_start: &[0],
            polygon_start: &[0],
        },
        &[],
    );

    assert_eq!(mesh.indices, [0_u32; 0]);
}
