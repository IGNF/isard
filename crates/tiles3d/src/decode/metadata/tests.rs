use super::super::decode;
use super::super::tests::{f32s, glb};
use super::Property::{Bool, Null, Number, Text};
use glam::DMat4;
use serde_json::json;

#[test]
fn a_property_table_gives_each_feature_its_properties() {
    // A triangle of 3 vertices, features 0, 1, 1; two buildings: heights (the second has none), names, a flag
    let mut bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]); // positions, 36 bytes

    bin.extend(f32s(&[0.0, 1.0, 1.0])); // feature IDs at 36, 12 bytes
    bin.extend(f32s(&[12.5, f32::MAX])); // heights at 48, 8 bytes
    bin.extend(b"abcdefg\0"); // names at 56: "abc", "defg"
    bin.extend([0u32, 3, 7].iter().flat_map(|v| v.to_le_bytes())); // their offsets at 64, 12 bytes
    bin.extend([0b10u8, 0, 0, 0]); // flags at 76: false, true

    let json = json!({
        "asset": {"version": "2.0"},
        "extensionsUsed": ["EXT_mesh_features", "EXT_structural_metadata"],
        "buffers": [{"byteLength": bin.len()}],
        "bufferViews": [
            {"buffer": 0, "byteOffset": 0, "byteLength": 36},
            {"buffer": 0, "byteOffset": 36, "byteLength": 12},
            {"buffer": 0, "byteOffset": 48, "byteLength": 8},
            {"buffer": 0, "byteOffset": 56, "byteLength": 8},
            {"buffer": 0, "byteOffset": 64, "byteLength": 12},
            {"buffer": 0, "byteOffset": 76, "byteLength": 1}
        ],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
            {"bufferView": 1, "componentType": 5126, "count": 3, "type": "SCALAR"}
        ],
        "meshes": [{"primitives": [{
            "attributes": {"POSITION": 0, "_FEATURE_ID_0": 1},
            "extensions": {"EXT_mesh_features": {"featureIds": [{"attribute": 0, "featureCount": 2, "propertyTable": 0}]}}
        }]}],
        "nodes": [{"mesh": 0}],
        "extensions": {"EXT_structural_metadata": {
            "schema": {"classes": {"building": {"properties": {
                "hauteur": {"type": "SCALAR", "componentType": "FLOAT32", "noData": 3.402_823_466_385_288_6e38},
                "nom": {"type": "STRING"},
                "leger": {"type": "BOOLEAN"}
            }}}},
            "propertyTables": [{"class": "building", "count": 2, "properties": {
                "hauteur": {"values": 2},
                "nom": {"values": 3, "stringOffsets": 4},
                "leger": {"values": 5}
            }}]
        }}
    });
    let mesh = decode(&glb(&json, &bin), &DMat4::IDENTITY, false, &[], &[]).unwrap();

    assert_eq!(mesh.primitives[0].features.as_deref(), Some(&[0.0, 1.0, 1.0][..]));

    let properties = mesh.properties.unwrap();

    assert_eq!(properties.names, ["hauteur", "leger", "nom"]);
    assert_eq!(
        properties.features,
        [
            vec![Number(12.5), Bool(false), Text("abc".into())],
            vec![Null, Bool(true), Text("defg".into())]
        ]
    );
}

#[test]
fn a_batch_table_gives_its_arrays() {
    let table = json!({"id": ["a", "b"], "h": [3, 4], "binary": {"byteOffset": 0, "componentType": "FLOAT"}});
    let properties = super::batch_table(&table, 2).unwrap();

    assert_eq!(properties.names, ["h", "id"]);
    assert_eq!(
        properties.features,
        [vec![Number(3.0), Text("a".into())], vec![Number(4.0), Text("b".into())]]
    );
    assert_eq!(super::batch_table(&json!({}), 2), None);
    assert!((super::round_f32(394.8) - 394.8).abs() < 1e-12);

    // Empty arrays of a million features: none; past `MAX_BATCH_VALUES`, the properties left out
    let empty: serde_json::Map<String, serde_json::Value> = (0..200).map(|i| (format!("p{i}"), json!([]))).collect();

    assert_eq!(super::batch_table(&empty.into(), 1 << 20), None);

    let full: serde_json::Map<String, serde_json::Value> = (0..20).map(|i| (format!("p{i:02}"), json!([1]))).collect();
    let properties = super::batch_table(&full.into(), 1 << 20).unwrap();

    assert_eq!(properties.names.len(), super::MAX_BATCH_VALUES >> 20);
}
