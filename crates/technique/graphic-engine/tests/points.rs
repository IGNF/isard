//! Point primitives of a glTF (mode 0): their colors and normals kept, plain and compressed by gltfpack (meshopt).

use glam::{DMat4, DVec3};
use isard_graphic_engine::formats::gltf::{Mesh, decode};

/// A helix of 2000 colored points with normals (mode 0), as written and compressed by gltfpack (meshopt,
/// quantized positions and normals)
#[test]
fn point_primitives_keep_their_colors_and_normals() {
    let plain = decode(include_bytes!("../data/helix_points.glb"), &DMat4::IDENTITY, &[], &[]).unwrap();

    assert!(plain.primitives.is_empty());

    let p = &plain.points[0];

    assert_eq!((p.positions.len(), p.colors.len(), p.normals.len()), (6000, 2000, 2000));

    let at = |mesh: &Mesh, i: usize| {
        let q = &mesh.points[0].positions[i * 3..i * 3 + 3];

        mesh.anchor + DVec3::new(f64::from(q[0]), f64::from(q[1]), f64::from(q[2]))
    };

    // The node's translation applied: the first point at (110, 0, 0)
    assert!((at(&plain, 0) - DVec3::new(110.0, 0.0, 0.0)).length() < 1e-4);
    // The file's linear 254 and 200 (glTF 2.0, `COLOR_0`), encoded in sRGB
    assert_eq!(p.colors[0], [255, 0, 229, 255]);
    assert!((DVec3::from(p.normals[0].map(f64::from)) - DVec3::X).length() < 1e-6);

    let packed = decode(
        include_bytes!("../data/helix_points_meshopt.glb"),
        &DMat4::IDENTITY,
        &[],
        &[],
    )
    .unwrap();
    let q = &packed.points[0];

    assert_eq!(q.colors.len(), 2000);

    // gltfpack reorders the points: each has its counterpart within 2 mm (14-bit positions over 30 m), with its
    // color and its normal (8 bits)
    for i in (0..2000).step_by(37) {
        let target = at(&packed, i);
        let j = (0..2000)
            .min_by(|&a, &b| {
                (at(&plain, a) - target)
                    .length()
                    .total_cmp(&(at(&plain, b) - target).length())
            })
            .unwrap();

        assert!((at(&plain, j) - target).length() < 2e-3, "{i}");
        assert_eq!(q.colors[i], p.colors[j]);

        let (a, b) = (
            DVec3::from(p.normals[j].map(f64::from)),
            DVec3::from(q.normals[i].map(f64::from)),
        );

        assert!(a.dot(b) > 0.999, "{i}");
    }
}
