use super::*;

#[test]
fn a_region_box_holds_the_region_and_is_flat() {
    // 0.12° by 0.1° at 50.6° N, 0 to 200 m: some 8.5 by 11 km, its box as high as the region plus the ellipsoid's
    // bulge across it (a few metres), its sphere 7 km round
    let [w, s, e, n] = [3.0f64, 50.58, 3.12, 50.68].map(f64::to_radians);
    let region = [w, s, e, n, 0.0, 200.0];
    let b = Volume::Region(region).oriented(&DMat4::IDENTITY).unwrap();
    let center = geodesy::to_ecef(b.geodetic.x, b.geodetic.y, b.geodetic.z);
    let [east, north, up] = geodesy::enu(b.geodetic.x, b.geodetic.y);
    let local = |p: DVec3| {
        let d = p - center;

        DVec3::new(d.dot(east), d.dot(north), d.dot(up))
    };

    assert!(
        region_samples(region)
            .into_iter()
            .map(local)
            .all(|p| b.axes.iter().all(|a| p.dot(*a).abs() <= a.length_squared() + 1e-3))
    );
    assert!(
        b.axes[2].length() < 110.0 && b.axes[0].length() > 4000.0 && b.axes[1].length() > 5000.0,
        "{b:?}"
    );
    // A box a country wide is measured by its sphere alone
    assert!(
        Volume::Region([0.0, 0.8, 0.2, 0.9, 0.0, 10.0])
            .oriented(&DMat4::IDENTITY)
            .is_none()
    );
}

#[test]
fn region_and_box_volumes_bound_their_tiles() {
    let (w, s, e, n) = (
        3.0f64.to_radians(),
        50.58f64.to_radians(),
        3.12f64.to_radians(),
        50.68f64.to_radians(),
    );
    let region = Volume::Region([w, s, e, n, 0.0, 200.0]);
    let (center, radius) = region.sphere(&DMat4::IDENTITY).unwrap();

    for lon in [w, e] {
        for lat in [s, n] {
            for h in [0.0, 200.0] {
                let p = geodesy::to_ecef(lon.to_degrees(), lat.to_degrees(), h);

                assert!(p.distance(center) <= radius + 1e-6);
            }
        }
    }
    assert!(radius < 7000.0, "{radius}");

    // A box 2 km × 2 km × 100 m, moved by its transform
    let c = geodesy::to_ecef(3.06, 50.63, 0.0);
    let [east, north, up] = geodesy::enu(3.06, 50.63);
    let (x, y, z) = (east * 1000.0, north * 1000.0, up * 50.0);
    let b = Volume::Box([0.0, 0.0, 0.0, x.x, x.y, x.z, y.x, y.y, y.z, z.x, z.y, z.z]);
    let (center, radius) = b.sphere(&DMat4::from_translation(c)).unwrap();

    assert!(center.distance(c) < 1e-6 && (radius - (2e6f64 + 2500.0).sqrt()).abs() < 1e-6);

    // Implicit subdivision: the quadtree tile (1, 1, 0) is the east-south quarter
    let Volume::Box(q) = b.subdivide(
        Coord {
            level: 1,
            x: 1,
            y: 0,
            z: 0,
        },
        false,
    ) else {
        panic!()
    };
    let qc = DVec3::new(q[0], q[1], q[2]);

    assert!((qc - (x * 0.5 - y * 0.5)).length() < 1e-9);
    assert!((DVec3::new(q[3], q[4], q[5]) - x * 0.5).length() < 1e-9);
    assert!(
        (DVec3::new(q[9], q[10], q[11]) - z).length() < 1e-9,
        "z kept by a quadtree"
    );

    let Volume::Region(r) = region.subdivide(
        Coord {
            level: 2,
            x: 3,
            y: 0,
            z: 1,
        },
        true,
    ) else {
        panic!()
    };

    assert!((r[0] - (w + (e - w) * 0.75)).abs() < 1e-12 && (r[4] - 50.0).abs() < 1e-9 && (r[5] - 100.0).abs() < 1e-9);
    // Bad volumes are errors, not NaN spheres
    assert!(
        Volume::Sphere([f64::NAN, 0.0, 0.0, 1.0])
            .sphere(&DMat4::IDENTITY)
            .is_err()
    );
}
