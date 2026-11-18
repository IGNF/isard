use super::super::decode;
use super::super::tests::{f32s, glb};
use super::*;
use glam::DMat4;
use serde_json::json;

#[test]
fn rtc_center_may_be_binary() {
    // A b3dm whose feature table gives RTC_CENTER in its binary body
    let inner = with_nodes_glb();
    let table = br#"{"BATCH_LENGTH":0,"RTC_CENTER":{"byteOffset":0}}    "#;
    let binary = f32s(&[1000.0, 2000.0, 3000.0]);
    let mut b3dm = b"b3dm".to_vec();
    let total = 28 + table.len() + binary.len() + inner.len();

    for v in [1, total, table.len(), binary.len(), 0, 0] {
        b3dm.extend((v as u32).to_le_bytes());
    }
    b3dm.extend(table);
    b3dm.extend(binary);
    b3dm.extend(&inner);

    let mesh = decode(&b3dm, &DMat4::IDENTITY, false, &[], &[]).unwrap();

    assert!(
        (mesh.anchor - DVec3::new(1000.5, 2000.5, 3000.0)).length() < 1e-6,
        "{}",
        mesh.anchor
    );

    // Its offset out of the binary body: an error
    let mut bad = b3dm.clone();

    bad[28 + table.len() - 7] = b'9';
    assert!(decode(&bad, &DMat4::IDENTITY, false, &[], &[]).is_err());

    // Header sizes that overflow
    let mut bad = b3dm;

    bad[12..28].fill(0xff);
    assert!(decode(&bad, &DMat4::IDENTITY, false, &[], &[]).is_err());
}

#[test]
fn only_a_bin_chunk_is_the_binary() {
    let mut bytes = with_nodes_glb();

    assert!(decode(&bytes, &DMat4::IDENTITY, false, &[], &[]).is_ok());

    // Change the type of the second chunk: no binary any more, the accessor is out of range
    let json_length = u32_at(&bytes, 12).unwrap();

    bytes[20 + json_length + 4] = b'X';
    assert!(decode(&bytes, &DMat4::IDENTITY, false, &[], &[]).is_err());
    // A JSON document is told apart
    assert!(
        decode(b"  {\"asset\":{}}", &DMat4::IDENTITY, false, &[], &[])
            .err()
            .unwrap()
            .contains("JSON")
    );
}

/// A glb of one triangle, its mesh used by a node
fn with_nodes_glb() -> Vec<u8> {
    glb(
        &json!({
            "asset": {"version": "2.0"},
            "buffers": [{"byteLength": 36}],
            "bufferViews": [{"buffer": 0, "byteLength": 36}],
            "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
            "nodes": [{"mesh": 0}]
        }),
        &f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
    )
}
