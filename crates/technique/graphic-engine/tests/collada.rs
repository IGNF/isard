//! The COLLADA reader against recorded summaries (`data/collada.json`, recorded once from the previous implementation) of
//! the `bim` example's building and a textured test document (`data/collada/`).

use glam::{DMat4, DVec3};
use isard_graphic_engine::formats::collada;
use isard_graphic_engine::formats::gltf::Mesh;
use serde_json::Value;
use std::collections::HashMap;

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/data");

fn close(a: f64, b: &Value, tolerance: f64, what: &str) {
    let b = b.as_f64().expect("a number");

    assert!((a - b).abs() <= tolerance, "{what}: {a} against {b}");
}

#[test]
fn reads_what_was_recorded() {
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

/// A document of one geometry of `positions` (`accessor`: its accessor's attributes) and one polygon of `corners`
fn polygon(positions: &str, accessor: &str, corners: &[u32]) -> Mesh {
    let list = corners.iter().map(u32::to_string).collect::<Vec<_>>().join(" ");
    let document = format!(
        r##"<COLLADA version="1.4.1"><library_geometries><geometry id="g"><mesh>
        <source id="p"><float_array id="a">{positions}</float_array>
        <technique_common><accessor source="#a" {accessor}/></technique_common></source>
        <vertices id="v"><input semantic="POSITION" source="#p"/></vertices>
        <polylist count="1"><input semantic="VERTEX" source="#v" offset="0"/>
        <vcount>{}</vcount><p>{list}</p></polylist></mesh></geometry></library_geometries>
        <library_visual_scenes><visual_scene id="s"><node><instance_geometry url="#g"/></node></visual_scene>
        </library_visual_scenes><scene><instance_visual_scene url="#s"/></scene></COLLADA>"##,
        corners.len()
    );

    collada::decode(
        document.as_bytes(),
        &HashMap::<String, Vec<u8>>::new(),
        &DMat4::IDENTITY,
    )
    .unwrap()
}

/// The area of a mesh's triangles, each counted whole
fn area(mesh: &Mesh) -> f64 {
    let primitive = &mesh.primitives[0];
    let at = |i: u32| {
        let k = i as usize * 3;

        DVec3::from([0, 1, 2].map(|axis| f64::from(primitive.positions[k + axis])))
    };

    primitive
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&[a, b, c]| (at(b) - at(a)).cross(at(c) - at(a)).length() / 2.0)
        .sum()
}

#[test]
fn a_concave_polygon_covers_its_own_ground_only() {
    let bent = "2 0 0 2 1 0 1 1 0 1 2 0 0 2 0 0 0 0";

    assert!((area(&polygon(bent, r#"count="6" stride="3""#, &[0, 1, 2, 3, 4, 5])) - 3.0).abs() < 1e-6);
}

#[test]
fn an_accessor_s_offset_is_where_its_values_start() {
    let positions = "9 9 9 0 0 0 9 9 9 2 0 0 9 9 9 0 2 0";

    assert!((area(&polygon(positions, r#"count="3" stride="6" offset="3""#, &[0, 1, 2])) - 2.0).abs() < 1e-6);
}
