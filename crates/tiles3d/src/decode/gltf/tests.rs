use super::super::tests::{f32s, triangle, vertex};
use super::*;
use serde_json::json;

#[test]
fn cesium_rtc_centers_the_positions() {
    // ContextCapture's tiles: required CESIUM_RTC, the positions around its center
    let bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    let json = json!({
        "asset": {"version": "2.0"},
        "extensionsUsed": ["CESIUM_RTC"],
        "extensionsRequired": ["CESIUM_RTC"],
        "extensions": {"CESIUM_RTC": {"center": [4_190_237.0, 567_154.0, 4_759_047.0]}},
        "buffers": [{"byteLength": 36}],
        "bufferViews": [{"buffer": 0, "byteLength": 36}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
        "nodes": [{"mesh": 0}]
    });
    let mesh = triangle(&json, &bin).unwrap();

    assert!((vertex(&mesh, 1) - DVec3::new(4_190_238.0, 567_154.0, 4_759_047.0)).length() < 1e-6);
}

#[test]
fn interleaved_attributes_follow_the_byte_stride() {
    // x y z u v per vertex, 20 bytes apart
    let bin = f32s(&[
        0.0, 0.0, 0.0, 0.1, 0.2, //
        1.0, 0.0, 0.0, 0.3, 0.4, //
        0.0, 1.0, 0.0, 0.5, 0.6,
    ]);
    let json = json!({
        "asset": {"version": "2.0"},
        "buffers": [{"byteLength": 60}],
        "bufferViews": [{"buffer": 0, "byteLength": 60, "byteStride": 20}],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
            {"bufferView": 0, "byteOffset": 12, "componentType": 5126, "count": 3, "type": "VEC2"}
        ],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "TEXCOORD_0": 1}}]}],
        "nodes": [{"mesh": 0}]
    });
    let mesh = triangle(&json, &bin).unwrap();
    let p = &mesh.primitives[0];

    assert_eq!(*p.uvs, [0.1, 0.2, 0.3, 0.4, 0.5, 0.6]);
    assert_eq!(*p.indices, [0, 1, 2]);
    assert!((vertex(&mesh, 1) - DVec3::X).length() < 1e-6);

    // A stride smaller than an element is refused
    let mut bad = json;

    bad["bufferViews"][0]["byteStride"] = json!(8);
    assert!(triangle(&bad, &bin).is_err());
}

#[test]
fn the_texture_coordinate_set_of_the_material_is_used() {
    let mut bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);

    bin.extend(f32s(&[9.0; 6]));
    bin.extend(f32s(&[0.0, 0.0, 1.0, 0.0, 0.0, 1.0]));

    let json = json!({
        "asset": {"version": "2.0"},
        "buffers": [{"byteLength": 84}],
        "bufferViews": [
            {"buffer": 0, "byteLength": 36},
            {"buffer": 0, "byteOffset": 36, "byteLength": 24},
            {"buffer": 0, "byteOffset": 60, "byteLength": 24}
        ],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
            {"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC2"},
            {"bufferView": 2, "componentType": 5126, "count": 3, "type": "VEC2"}
        ],
        "materials": [{"pbrMetallicRoughness": {"baseColorTexture": {"index": 0, "texCoord": 1}}}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "TEXCOORD_0": 1, "TEXCOORD_1": 2}, "material": 0}]}],
        "nodes": [{"mesh": 0}]
    });

    assert_eq!(
        *triangle(&json, &bin).unwrap().primitives[0].uvs,
        [0.0, 0.0, 1.0, 0.0, 0.0, 1.0]
    );
}

#[test]
fn the_base_color_factor_of_the_material_is_kept() {
    let bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    let mut json = json!({
        "asset": {"version": "2.0"},
        "buffers": [{"byteLength": 36}],
        "bufferViews": [{"buffer": 0, "byteLength": 36}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}],
        "materials": [{"pbrMetallicRoughness": {"baseColorFactor": [0.8, 0.1, 0.2, 0.5]}}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "material": 0}]}],
        "nodes": [{"mesh": 0}]
    });

    assert_eq!(triangle(&json, &bin).unwrap().primitives[0].color, [0.8, 0.1, 0.2, 0.5]);
    // Without material, or a factor of the wrong size: white; out of range: clamped
    json["meshes"][0]["primitives"][0]["material"] = Value::Null;
    assert_eq!(triangle(&json, &bin).unwrap().primitives[0].color, [1.0; 4]);
    json["meshes"][0]["primitives"][0]["material"] = json!(0);
    json["materials"][0]["pbrMetallicRoughness"]["baseColorFactor"] = json!([0.5, 0.5]);
    assert_eq!(triangle(&json, &bin).unwrap().primitives[0].color, [1.0; 4]);
    json["materials"][0]["pbrMetallicRoughness"]["baseColorFactor"] = json!([2.0, -1.0, 0.5, 1.0]);
    assert_eq!(triangle(&json, &bin).unwrap().primitives[0].color, [1.0, 0.0, 0.5, 1.0]);
}

/// The one-triangle tile of the tests below, with `nodes` and `scenes` given
fn with_nodes(nodes: &Value, scenes: Option<&Value>) -> Result<Mesh, String> {
    let bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    let mut json = json!({
        "asset": {"version": "2.0"},
        "buffers": [{"byteLength": 36}],
        "bufferViews": [{"buffer": 0, "byteLength": 36}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
        "nodes": nodes
    });

    if let Some(scenes) = scenes {
        json["scenes"] = scenes.clone();
    }

    triangle(&json, &bin)
}

#[test]
fn node_transforms_of_the_wrong_size_are_errors() {
    assert!(with_nodes(&json!([{"mesh": 0, "translation": [1.0, 2.0]}]), None).is_err());
    assert!(with_nodes(&json!([{"mesh": 0, "rotation": [0.0, 0.0, 1.0]}]), None).is_err());
    assert!(with_nodes(&json!([{"mesh": 0, "scale": "big"}]), None).is_err());
    assert!(with_nodes(&json!([{"mesh": 0, "matrix": vec![1.0; 15]}]), None).is_err());

    let moved = with_nodes(&json!([{"mesh": 0, "translation": [10.0, 0.0, 0.0]}]), None).unwrap();

    assert!((moved.anchor.x - 10.5).abs() < 1e-9);
}

#[test]
fn node_graphs_neither_hang_nor_overflow() {
    // A cycle
    assert!(
        with_nodes(
            &json!([{"mesh": 0, "children": [1]}, {"children": [0]}]),
            Some(&json!([{"nodes": [0]}]))
        )
        .is_err()
    );

    // 40 levels, each node holding the next twice: 2^40 paths
    let nodes: Vec<Value> = (0..40)
        .map(|i| json!({"mesh": 0, "children": [i + 1, i + 1]}))
        .collect();

    assert!(with_nodes(&json!(nodes), Some(&json!([{"nodes": [0]}]))).is_err());

    // Without scenes, the roots are the nodes no other holds: a child is not drawn twice
    let mesh = with_nodes(&json!([{"children": [1]}, {"mesh": 0}]), None).unwrap();

    assert_eq!(mesh.primitives.len(), 1);
}

#[test]
fn huge_counts_are_errors_not_allocations() {
    let bin = f32s(&[0.0; 9]);

    for count in [u64::from(u32::MAX), u64::MAX, 1 << 40, 4] {
        let json = json!({
            "asset": {"version": "2.0"},
            "buffers": [{"byteLength": 36}],
            "bufferViews": [{"buffer": 0, "byteLength": 36, "byteStride": 12}],
            "accessors": [{"bufferView": 0, "componentType": 5126, "count": count, "type": "VEC3"}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
            "nodes": [{"mesh": 0}]
        });

        assert!(triangle(&json, &bin).is_err(), "{count}");

        let mut no_view = json;

        no_view["accessors"][0].as_object_mut().unwrap().remove("bufferView");
        assert!(triangle(&no_view, &bin).is_err() || count == 4, "{count}");
    }
}

#[test]
fn instances_share_their_accessors_and_images() {
    // One textured mesh used by three nodes, moved apart; the image bytes after the positions and uv
    let mut bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);

    bin.extend(f32s(&[0.0, 0.0, 1.0, 0.0, 0.0, 1.0]));
    bin.extend([0xFF, 0xD8, 0xFF, 0xE0]);

    let json = json!({
        "asset": {"version": "2.0"},
        "buffers": [{"byteLength": 64}],
        "bufferViews": [
            {"buffer": 0, "byteLength": 36},
            {"buffer": 0, "byteOffset": 36, "byteLength": 24},
            {"buffer": 0, "byteOffset": 60, "byteLength": 4}
        ],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
            {"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC2"}
        ],
        "images": [{"bufferView": 2, "mimeType": "image/jpeg"}],
        "textures": [{"source": 0}],
        "materials": [{"pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "TEXCOORD_0": 1}, "material": 0}]}],
        "nodes": [
            {"mesh": 0},
            {"mesh": 0, "translation": [5.0, 0.0, 0.0]},
            {"mesh": 0, "translation": [10.0, 0.0, 0.0]}
        ]
    });
    let mesh = triangle(&json, &bin).unwrap();
    let [a, b, c] = &mesh.primitives[..] else {
        panic!("three primitives expected");
    };

    assert!(Rc::ptr_eq(&a.uvs, &b.uvs) && Rc::ptr_eq(&a.uvs, &c.uvs));
    assert!(Rc::ptr_eq(&a.indices, &c.indices));
    assert_ne!(a.positions, c.positions);
    // The image once, its bytes those of its buffer view
    assert_eq!(mesh.images.len(), 1);
    assert_eq!((a.image, b.image, c.image), (Some(0), Some(0), Some(0)));
    assert_eq!(mesh.image(b).unwrap(), (&[0xFF, 0xD8, 0xFF, 0xE0][..], "image/jpeg"));
}

/// A helix of 2000 colored points with normals (mode 0), as written and compressed by gltfpack (meshopt,
/// quantized positions and normals)
#[test]
fn point_primitives_keep_their_colors_and_normals() {
    let plain = super::super::decode(
        include_bytes!("../../../tests/data/helix_points.glb"),
        &DMat4::IDENTITY,
        false,
        &[],
        &[],
    )
    .unwrap();

    assert!(plain.primitives.is_empty());

    let p = &plain.points[0];

    assert_eq!((p.positions.len(), p.colors.len(), p.normals.len()), (6000, 2000, 2000));

    let at = |mesh: &Mesh, i: usize| {
        let q = &mesh.points[0].positions[i * 3..i * 3 + 3];

        mesh.anchor + DVec3::new(f64::from(q[0]), f64::from(q[1]), f64::from(q[2]))
    };

    // The node's translation applied: the first point at (110, 0, 0)
    assert!((at(&plain, 0) - DVec3::new(110.0, 0.0, 0.0)).length() < 1e-4);
    assert_eq!(p.colors[0], [254, 0, 200, 255]);
    assert!((DVec3::from(p.normals[0].map(f64::from)) - DVec3::X).length() < 1e-6);

    let packed = super::super::decode(
        include_bytes!("../../../tests/data/helix_points_meshopt.glb"),
        &DMat4::IDENTITY,
        false,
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

#[test]
fn point_colors_take_the_base_color() {
    let bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    let mut json = json!({
        "asset": {"version": "2.0"},
        "buffers": [{"byteLength": 24}],
        "bufferViews": [{"buffer": 0, "byteLength": 24}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "count": 2, "type": "VEC3"}],
        "materials": [{"pbrMetallicRoughness": {"baseColorFactor": [1.0, 0.5, 0.0, 1.0]}}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "mode": 0, "material": 0}]}],
        "nodes": [{"mesh": 0}]
    });
    let mesh = triangle(&json, &bin).unwrap();

    assert_eq!(mesh.points[0].colors, [[255, 128, 0, 255]; 2]);
    assert_eq!(mesh.points[0].normals.len(), 0);
    // Colors of the wrong count: an error
    json["accessors"]
        .as_array_mut()
        .unwrap()
        .push(json!({"bufferView": 0, "componentType": 5126, "count": 1, "type": "VEC3"}));
    json["meshes"][0]["primitives"][0]["attributes"]["COLOR_0"] = json!(1);
    assert!(triangle(&json, &bin).is_err());
    // Lines and strips are left out
    json["meshes"][0]["primitives"][0]["mode"] = json!(1);

    let mesh = triangle(&json, &bin).unwrap();

    assert!(mesh.points.is_empty() && mesh.primitives.is_empty());
}

#[test]
fn draco_points_come_from_the_decoder() {
    let bin = [0u8; 8];
    let json = json!({
        "asset": {"version": "2.0"},
        "extensionsUsed": ["KHR_draco_mesh_compression"],
        "buffers": [{"byteLength": 8}],
        "bufferViews": [{"buffer": 0, "byteLength": 8}],
        "accessors": [
            {"componentType": 5126, "count": 2, "type": "VEC3"},
            {"componentType": 5121, "normalized": true, "count": 2, "type": "VEC3"}
        ],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "COLOR_0": 1}, "mode": 0, "extensions": {
            "KHR_draco_mesh_compression": {"bufferView": 0, "attributes": {"POSITION": 3, "COLOR_0": 5}}
        }}]}],
        "nodes": [{"mesh": 0}]
    });
    let bytes = super::super::tests::glb(&json, &bin);
    let requests = super::super::draco_requests(&bytes).unwrap();
    let r = &requests[0];

    assert!(r.points);
    assert_eq!((r.position, r.color, r.normal, r.uv), (3, Some(5), None, None));

    let geometry = DracoGeometry {
        positions: vec![0.0, 0.0, 0.0, 2.0, 0.0, 0.0],
        colors: vec![1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
        ..DracoGeometry::default()
    };
    let mesh = super::super::decode(&bytes, &DMat4::IDENTITY, false, &[geometry], &[]).unwrap();

    assert_eq!(mesh.points[0].colors, [[255, 0, 0, 255], [0, 255, 0, 255]]);
    assert!((mesh.anchor - DVec3::X).length() < 1e-9);
}

#[test]
fn values_read_again_count_against_one_budget() {
    // One accessor without buffer view, under the per-accessor cap, used by many primitives of many nodes: a
    // few hundred bytes asking for gigabytes, an error before
    let primitives: Vec<Value> = (0..64).map(|_| json!({"attributes": {"POSITION": 0}})).collect();
    let nodes: Vec<Value> = (0..64).map(|_| json!({"mesh": 0})).collect();
    let json = json!({
        "asset": {"version": "2.0"},
        "accessors": [{"componentType": 5126, "count": 1_000_000, "type": "VEC3"}],
        "meshes": [{"primitives": primitives}],
        "nodes": nodes
    });
    let bytes = super::super::tests::glb(&json, &[]);

    assert!(bytes.len() < 4096);
    assert_eq!(
        super::super::decode(&bytes, &DMat4::IDENTITY, false, &[], &[])
            .err()
            .as_deref(),
        Some("glTF tile too large")
    );

    // The same accessor once fits
    let mut once = json;

    once["meshes"][0]["primitives"] = json!([{"attributes": {"POSITION": 0}}]);
    once["nodes"] = json!([{"mesh": 0}]);
    assert!(triangle(&once, &[]).is_ok());
}

#[test]
fn morph_targets_follow_their_weights_or_rest_at_theirs() {
    // A triangle whose third vertex a target raises a metre along z; its mesh's weight at rest a quarter; a clip
    // taking the weight from 0 to 1 over a second
    let mut bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);

    bin.extend(f32s(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0]));
    bin.extend(f32s(&[0.0, 1.0]));
    bin.extend(f32s(&[0.0, 1.0]));

    let mut json = json!({
        "asset": {"version": "2.0"},
        "buffers": [{"byteLength": bin.len()}],
        "bufferViews": [
            {"buffer": 0, "byteLength": 36},
            {"buffer": 0, "byteOffset": 36, "byteLength": 36},
            {"buffer": 0, "byteOffset": 72, "byteLength": 8},
            {"buffer": 0, "byteOffset": 80, "byteLength": 8}
        ],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
            {"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC3"},
            {"bufferView": 2, "componentType": 5126, "count": 2, "type": "SCALAR"},
            {"bufferView": 3, "componentType": 5126, "count": 2, "type": "SCALAR"}
        ],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "targets": [{"POSITION": 1}]}], "weights": [0.25]}],
        "nodes": [{"mesh": 0}],
        "scenes": [{"nodes": [0]}],
        "animations": [{
            "samplers": [{"input": 2, "output": 3}],
            "channels": [{"sampler": 0, "target": {"node": 0, "path": "weights"}}]
        }]
    });
    let mesh = triangle(&json, &bin).unwrap();
    let rig = mesh.rig.as_ref().unwrap();
    let morph = mesh.primitives[0].morph.as_ref().unwrap();
    let mut weights = Vec::new();

    // The positions at rest, the target's offset kept for the engine; its weight at the clip's time
    assert!((vertex(&mesh, 2) - vertex(&mesh, 0) - DVec3::Y).length() < 1e-6);
    assert_eq!(morph.offsets, vec![vec![0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0]]);
    rig.weights(None, 0.0, &mut weights);
    assert_eq!(weights[morph.set as usize], vec![0.25]);
    rig.weights(Some(0), 0.5, &mut weights);
    assert_eq!(weights[morph.set as usize], vec![0.5]);

    // Without animations: the weight at rest applied to the positions, no targets kept
    json.as_object_mut().unwrap().remove("animations");

    let mesh = triangle(&json, &bin).unwrap();

    assert!(mesh.primitives[0].morph.is_none());
    assert!((vertex(&mesh, 2) - vertex(&mesh, 0) - DVec3::new(0.0, 1.0, 0.25)).length() < 1e-6);
}

#[test]
#[cfg(feature = "animation")]
fn a_skinned_model_with_animations_has_a_rig_posing_its_vertices() {
    // A triangle (its third vertex a metre up y) on two joints: the root, and its child a metre up, which holds the
    // third vertex; a clip turning the root a quarter about z a second
    let turn = |k: f32| {
        let (s, c) = (k * std::f32::consts::FRAC_PI_4).sin_cos();

        [0.0, 0.0, s, c]
    };
    let mut bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);

    bin.extend([0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0]);
    bin.extend(f32s(&[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]));
    bin.extend(f32s(&DMat4::IDENTITY.as_mat4().to_cols_array()));
    bin.extend(f32s(&glam::Mat4::from_translation(glam::Vec3::NEG_Y).to_cols_array()));
    bin.extend(f32s(&[0.0, 1.0, 2.0]));
    bin.extend(f32s(&[turn(0.0), turn(1.0), turn(2.0)].concat()));

    let json = json!({
        "asset": {"version": "2.0"},
        "buffers": [{"byteLength": bin.len()}],
        "bufferViews": [
            {"buffer": 0, "byteLength": 36},
            {"buffer": 0, "byteOffset": 36, "byteLength": 12},
            {"buffer": 0, "byteOffset": 48, "byteLength": 48},
            {"buffer": 0, "byteOffset": 96, "byteLength": 128},
            {"buffer": 0, "byteOffset": 224, "byteLength": 12},
            {"buffer": 0, "byteOffset": 236, "byteLength": 48}
        ],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
            {"bufferView": 1, "componentType": 5121, "count": 3, "type": "VEC4"},
            {"bufferView": 2, "componentType": 5126, "count": 3, "type": "VEC4"},
            {"bufferView": 3, "componentType": 5126, "count": 2, "type": "MAT4"},
            {"bufferView": 4, "componentType": 5126, "count": 3, "type": "SCALAR"},
            {"bufferView": 5, "componentType": 5126, "count": 3, "type": "VEC4"}
        ],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "JOINTS_0": 1, "WEIGHTS_0": 2}}]}],
        "skins": [{"joints": [1, 2], "inverseBindMatrices": 3}],
        "nodes": [{"mesh": 0, "skin": 0}, {"children": [2]}, {"translation": [0.0, 1.0, 0.0]}],
        "scenes": [{"nodes": [0, 1]}],
        "animations": [{
            "name": "Turn",
            "samplers": [{"input": 4, "output": 5}],
            "channels": [{"sampler": 0, "target": {"node": 1, "path": "rotation"}}]
        }]
    });
    let mesh = triangle(&json, &bin).unwrap();
    let rig = mesh.rig.as_ref().unwrap();
    let p = &mesh.primitives[0];
    let skin = p.skin.as_ref().unwrap();
    let posed = |palette: &[[f32; 12]], i: usize| {
        let r = glam::Vec3::from_slice(&p.positions[i * 3..i * 3 + 3]);
        let ([j, ..], _) = skin[i];
        let m = palette[usize::from(j)];

        glam::Vec3::new(
            m[0] * r.x + m[1] * r.y + m[2] * r.z + m[3],
            m[4] * r.x + m[5] * r.y + m[6] * r.z + m[7],
            m[8] * r.x + m[9] * r.y + m[10] * r.z + m[11],
        ) - r
    };
    let mut palette = Vec::new();

    assert_eq!(rig.clips().collect::<Vec<_>>(), ["Turn"]);
    assert_eq!(rig.joints(), 2);
    assert_eq!(skin[2].0[0], 1);
    // At rest, nothing moves; a quarter turn about the root: its vertex stays, the third goes √2 away
    rig.pose(None, 0.0, &mut palette);
    assert!((0..3).all(|i| posed(&palette, i).length() < 1e-5));
    rig.pose(rig.clip("Turn"), 1.0, &mut palette);
    assert!(posed(&palette, 0).length() < 1e-5);
    assert!((posed(&palette, 2).length() - std::f32::consts::SQRT_2).abs() < 1e-4);

    // Without animations: no rig, no skins
    let mut still = json;

    still["animations"] = json!([]);

    let mesh = triangle(&still, &bin).unwrap();

    assert!(mesh.rig.is_none() && mesh.primitives[0].skin.is_none());
}

#[test]
fn strips_and_fans_are_triangles() {
    // A strip of four: two triangles, the second turned round; a fan of four: two around the first
    assert_eq!(super::triangles(&[0, 1, 2, 3], false), [0, 1, 2, 2, 1, 3]);
    assert_eq!(super::triangles(&[0, 1, 2, 3], true), [0, 1, 2, 0, 2, 3]);
    assert_eq!(super::triangles(&[0, 1], true), Vec::<u32>::new());
}
