//! The COLLADA reader against the page's former reader: the summaries of `data/collada.json`, recorded by
//! `scripts/test/collada-fixture.ts` from `parseCollada` (TypeScript) before its port (both deleted with it, commit
//! 26a5f05c holds them), on the `bim` example's
//! building and a textured test document (`data/collada/`).

use glam::{DMat4, DVec3};
use isard_graphic_engine::formats::collada;
use serde_json::Value;
use std::collections::HashMap;

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/data");

fn close(a: f64, b: &Value, tolerance: f64, what: &str) {
    let b = b.as_f64().expect("a number");

    assert!((a - b).abs() <= tolerance, "{what}: {a} against {b}");
}

#[test]
fn reads_what_the_former_reader_read() {
    let fixture: Value = serde_json::from_slice(&std::fs::read(format!("{DATA}/collada.json")).unwrap()).unwrap();
    let position = fixture["tolerance"]["position"].as_f64().unwrap();
    let sum = fixture["tolerance"]["sum"].as_f64().unwrap();

    for (name, expected) in fixture["documents"].as_object().unwrap() {
        let document = std::fs::read(format!("{DATA}/collada/{name}")).unwrap();
        let paths = collada::image_paths(&document).unwrap();
        let images: HashMap<String, Vec<u8>> = paths
            .iter()
            .filter_map(|path| Some((path.clone(), std::fs::read(format!("{DATA}/collada/{path}")).ok()?)))
            .collect();

        assert_eq!(
            serde_json::to_value(&paths).unwrap(),
            expected["imagePaths"],
            "{name}: its images"
        );

        // glTF's axes, as the former reader wrote them
        let mesh = collada::decode(&document, &images, &DMat4::IDENTITY).unwrap();
        let primitives = expected["primitives"].as_array().unwrap();

        assert_eq!(mesh.primitives.len(), primitives.len(), "{name}: its primitives");

        for (k, (primitive, expected)) in mesh.primitives.iter().zip(primitives).enumerate() {
            let what = format!("{name} primitive {k}");
            let world: Vec<DVec3> = primitive
                .positions
                .as_chunks::<3>()
                .0
                .iter()
                .map(|p| mesh.anchor + DVec3::from(p.map(f64::from)))
                .collect();

            assert_eq!(
                world.len() as u64,
                expected["vertices"].as_u64().unwrap(),
                "{what}: vertices"
            );
            assert_eq!(
                primitive.indices.len() as u64 / 3,
                expected["triangles"].as_u64().unwrap(),
                "{what}: triangles"
            );
            assert_eq!(
                primitive.indices.iter().map(|&i| u64::from(i)).sum::<u64>(),
                expected["indexSum"].as_u64().unwrap(),
                "{what}: the vertices' order"
            );

            let (min, max) = world.iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(a, b), p| {
                (a.min(*p), b.max(*p))
            });

            for axis in 0..3 {
                close(
                    min[axis],
                    &expected["bounds"][0][axis],
                    position,
                    &format!("{what}: min"),
                );
                close(
                    max[axis],
                    &expected["bounds"][1][axis],
                    position,
                    &format!("{what}: max"),
                );
            }
            close(
                world.iter().map(|p| p.x + p.y + p.z).sum(),
                &expected["positionSum"],
                sum,
                &format!("{what}: positions"),
            );

            for (c, e) in primitive.color.iter().zip(expected["color"].as_array().unwrap()) {
                close(f64::from(*c), e, 1e-6, &format!("{what}: color"));
            }

            let image = mesh.image(primitive).map(|(bytes, _)| bytes.len());
            let expected_image = expected["image"].as_str().map(|path| images[path].len());

            assert_eq!(image, expected_image, "{what}: image");

            if let Some(uv_bounds) = expected["uvBounds"].as_array() {
                for (k, uv) in primitive.uvs.iter().enumerate() {
                    let (low, high) = (&uv_bounds[0][k % 2], &uv_bounds[1][k % 2]);

                    assert!(
                        f64::from(*uv) >= low.as_f64().unwrap() - 1e-6
                            && f64::from(*uv) <= high.as_f64().unwrap() + 1e-6,
                        "{what}: uv"
                    );
                }
            }
        }
    }
}

#[test]
fn not_a_collada_document_and_no_mesh_are_errors() {
    let none = HashMap::new();

    let error = |document: &[u8]| {
        collada::decode(document, &none, &DMat4::IDENTITY)
            .err()
            .unwrap_or_default()
    };

    assert!(error(b"<kml/>").contains("not a COLLADA document"));
    assert!(error(b"<COLLADA/>").contains("no mesh"));
    assert!(collada::decode(b"", &none, &DMat4::IDENTITY).is_err());
    assert_eq!(
        collada::image_paths(b"<COLLADA><library_images><image><init_from><ref>a.png</ref></init_from></image></library_images></COLLADA>").unwrap(),
        ["a.png"]
    );
}
