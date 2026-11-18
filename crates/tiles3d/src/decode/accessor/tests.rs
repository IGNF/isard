use super::super::tests::{f32s, triangle, vertex};
use glam::DVec3;
use serde_json::json;

#[test]
fn sparse_accessors_substitute_their_values() {
    // Base positions all at the origin but the substituted vertices 1 and 2; uv without buffer view (zeros) and
    // one sparse value
    let mut bin = f32s(&[0.0; 9]);

    bin.extend(f32s(&[1.0, 0.0, 0.0, 0.0, 1.0, 0.0])); // 36: values
    bin.extend([1u8, 0, 2, 0]); // 60: u16 indices
    bin.extend(f32s(&[0.5, 0.25])); // 64: uv value
    bin.extend([2u8, 0, 0, 0]); // 72: u8 index

    let json = json!({
        "asset": {"version": "2.0"},
        "buffers": [{"byteLength": 76}],
        "bufferViews": [
            {"buffer": 0, "byteLength": 36},
            {"buffer": 0, "byteOffset": 36, "byteLength": 24},
            {"buffer": 0, "byteOffset": 60, "byteLength": 4},
            {"buffer": 0, "byteOffset": 64, "byteLength": 8},
            {"buffer": 0, "byteOffset": 72, "byteLength": 1}
        ],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "sparse": {
                "count": 2,
                "indices": {"bufferView": 2, "componentType": 5123},
                "values": {"bufferView": 1}
            }},
            {"componentType": 5126, "count": 3, "type": "VEC2", "sparse": {
                "count": 1,
                "indices": {"bufferView": 4, "componentType": 5121},
                "values": {"bufferView": 3}
            }}
        ],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "TEXCOORD_0": 1}}]}],
        "nodes": [{"mesh": 0}]
    });
    let mesh = triangle(&json, &bin).unwrap();
    let p = &mesh.primitives[0];
    let at = |i: usize| vertex(&mesh, i);

    assert!(at(0).length() < 1e-6 && (at(1) - DVec3::X).length() < 1e-6 && (at(2) - DVec3::Y).length() < 1e-6);
    assert_eq!(*p.uvs, [0.0, 0.0, 0.0, 0.0, 0.5, 0.25]);

    // A sparse index past the accessor, too many sparse values: errors
    let mut bad = json.clone();

    bad["accessors"][1]["sparse"]["indices"]["componentType"] = json!(5125);
    assert!(triangle(&bad, &bin).is_err());

    let mut bad = json;

    bad["accessors"][0]["sparse"]["count"] = json!(4);
    assert!(triangle(&bad, &bin).is_err());
}
