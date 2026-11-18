use super::container::{BIN_CHUNK, JSON_CHUNK};
use super::*;
use isard_geodesy::body as geodesy;
use serde_json::{Value, json};

/// A tile of the Lille photomesh (Métropole Européenne de Lille, 2020, 5 cm)
const LILLE: &[u8] = include_bytes!("../../tests/data/lille_L11_00.b3dm");

/// The instanced and composite test tiles of `CesiumJS` (Apache-2.0): 25 instances of a box each
const INSTANCED: &[u8] = include_bytes!("../../tests/data/instancedWithBatchTable.i3dm");
const ORIENTED: &[u8] = include_bytes!("../../tests/data/instancedOrientation.i3dm");
const QUANTIZED: &[u8] = include_bytes!("../../tests/data/instancedQuantized.i3dm");
const SCALED: &[u8] = include_bytes!("../../tests/data/instancedScaleNonUniform.i3dm");
const COMPOSITE: &[u8] = include_bytes!("../../tests/data/composite.cmpt");
const NESTED: &[u8] = include_bytes!("../../tests/data/compositeOfComposite.cmpt");
const BY_URL: &[u8] = include_bytes!("../../tests/data/compositeOfInstanced.cmpt");

#[test]
fn decodes_instanced_models() {
    let mesh = decode(INSTANCED, &DMat4::IDENTITY, true, &[], &[]).unwrap();
    let primitive = &mesh.primitives[0];
    let features = primitive.features.as_deref().unwrap();
    let vertices = primitive.positions.len() / 3;

    // The box repeated for each of the 25 instances, each its own feature
    assert_eq!(vertices % 25, 0);
    assert_eq!(primitive.indices.len() % 25, 0);
    assert_eq!(features.len(), vertices);
    assert_eq!(features[0], 0.0);
    assert_eq!(features[vertices - 1], 24.0);
    assert!(primitive.indices.iter().all(|&i| (i as usize) < vertices));
    // Near the instances on the ellipsoid (the tiles stand on the globe), and their batch table read
    assert!((mesh.anchor.length() - 6_378_000.0).abs() < 30_000.0, "{}", mesh.anchor);
    assert!(mesh.properties.is_some());

    // Turned by their normals, quantized, scaled: the same box count, apart from the plain one
    for tile in [ORIENTED, QUANTIZED, SCALED] {
        let other = decode(tile, &DMat4::IDENTITY, true, &[], &[]).unwrap();

        assert_eq!(other.primitives[0].positions.len(), primitive.positions.len());
        assert_ne!(other.primitives[0].positions, primitive.positions);
    }
}

#[test]
fn decodes_composite_tiles() {
    let mesh = decode(COMPOSITE, &DMat4::IDENTITY, true, &[], &[]).unwrap();
    // A b3dm and an i3dm: their primitives together, around one anchor
    let triangles: usize = mesh.primitives.iter().map(|p| p.indices.len() / 3).sum();

    assert!(mesh.primitives.len() >= 2, "{}", mesh.primitives.len());
    assert!(triangles > 0);
    // A composite of composites: the same
    let nested = decode(NESTED, &DMat4::IDENTITY, true, &[], &[]).unwrap();

    assert_eq!(nested.primitives.len(), mesh.primitives.len());
    assert!((nested.anchor - mesh.anchor).length() < 1e-6);
    // An i3dm whose glTF is a URL: said, not read
    let error = decode(BY_URL, &DMat4::IDENTITY, true, &[], &[]).err().unwrap();

    assert!(error.contains("by URL"), "{error}");
    assert!(draco_requests(COMPOSITE).unwrap().is_empty());
}

#[test]
fn decodes_a_lille_tile() {
    let mesh = decode(LILLE, &DMat4::IDENTITY, true, &[], &[]).unwrap();

    assert_eq!(mesh.primitives.len(), 1);

    let p = &mesh.primitives[0];

    assert_eq!(p.positions.len(), 59 * 3);
    assert_eq!(p.uvs.len(), 59 * 2);
    assert_eq!(p.indices.len(), 171);

    let (bytes, mime) = mesh.image(p).unwrap();

    assert_eq!(mime, "image/jpeg");
    assert_eq!(&bytes[..2], &[0xFF, 0xD8]);

    // Near Lille, close to the ellipsoid
    let g = geodesy::from_ecef(mesh.anchor);

    assert!(
        (g.x - 2.9).abs() < 0.5 && (g.y - 50.6).abs() < 0.3 && g.z.abs() < 1000.0,
        "{g}"
    );
}

#[test]
fn y_up_puts_the_mesh_on_the_ground() {
    // With the y-up rotation the vertices hug the ellipsoid; without it they would be kilometres off
    let mesh = decode(LILLE, &DMat4::IDENTITY, true, &[], &[]).unwrap();
    let p = &mesh.primitives[0].positions;

    for &[x, y, z] in p.as_chunks::<3>().0 {
        let ecef = mesh.anchor + DVec3::new(f64::from(x), f64::from(y), f64::from(z));

        assert!(geodesy::from_ecef(ecef).z.abs() < 500.0);
    }
}

/// The same tile compressed by gltfpack: meshopt alone, meshopt with 14-bit quantization, with the exponential
/// filter (`EXT_meshopt_compression`, `KHR_mesh_quantization`, `KHR_texture_transform`)
#[test]
fn meshopt_variants_decode_like_the_original() {
    let original = decode(LILLE, &DMat4::IDENTITY, true, &[], &[]).unwrap();
    let o = &original.primitives[0];

    for (name, bytes, tolerance) in [
        ("noq", &include_bytes!("../../tests/data/lille_noq.glb")[..], 0.01),
        ("q", &include_bytes!("../../tests/data/lille_q.glb")[..], 0.6),
        ("vpf", &include_bytes!("../../tests/data/lille_vpf.glb")[..], 0.6),
    ] {
        // The glb were extracted from the b3dm without its RTC_CENTER: given back as the tile transform
        let rtc = DMat4::from_translation(DVec3::new(
            4_056_896.270_481_2,
            202_047.449_822_138,
            4_900_910.163_547_64,
        ));
        let mesh = decode(bytes, &rtc, true, &[], &[]).unwrap();
        let p = &mesh.primitives[0];

        assert_eq!(p.indices.len(), o.indices.len());
        assert!(p.image.is_some());

        let shift = mesh.anchor - original.anchor;
        let at = |positions: &[f32], i: u32| {
            let i = i as usize * 3;

            DVec3::new(
                f64::from(positions[i]),
                f64::from(positions[i + 1]),
                f64::from(positions[i + 2]),
            )
        };

        // Every decoded triangle has a counterpart in the original within the quantization step
        for t in p.indices.as_chunks::<3>().0 {
            let corners = t.map(|i| at(&p.positions, i) + shift);
            let matched = o.indices.as_chunks::<3>().0.iter().any(|u| {
                corners
                    .iter()
                    .all(|c| u.iter().any(|&j| (at(&o.positions, j) - *c).length() < tolerance))
            });

            if !matched {
                let nearest = corners.map(|c| {
                    (0..o.positions.len() as u32 / 3)
                        .map(|j| (at(&o.positions, j) - c).length())
                        .fold(f64::MAX, f64::min)
                });

                panic!("{name}: triangle {t:?} without counterpart, nearest original vertices {nearest:?}");
            }
        }

        // Same texture coordinates range once the texture transform is applied
        let range = |uvs: &[f32]| uvs.iter().fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
        let (a, b) = (range(&p.uvs), range(&o.uvs));

        assert!((a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3, "{a:?} vs {b:?}");
    }
}

/// The tile compressed with Draco (gltf-pipeline): its geometry is decoded outside (workers), then given back
#[test]
fn draco_primitives_are_requested_then_used() {
    let bytes = include_bytes!("../../tests/data/lille_draco.glb");
    let requests = draco_requests(bytes).unwrap();

    assert_eq!(requests.len(), 1);

    let r = &requests[0];

    assert_eq!((r.mesh, r.primitive, r.position, r.uv), (0, 0, 0, Some(1)));
    assert!(r.data.len() > 100);
    // Without the decoded geometry, the tile cannot be built
    assert!(decode(bytes, &DMat4::IDENTITY, true, &[], &[]).is_err());

    // With it (here a single triangle standing in for the Draco output), the usual path applies
    let geometry = DracoGeometry {
        mesh: 0,
        primitive: 0,
        positions: vec![0.0, 0.0, 0.0, 10.0, 0.0, 0.0, 0.0, 10.0, 0.0],
        uvs: vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0],
        indices: vec![0, 1, 2],
        ..DracoGeometry::default()
    };
    let mesh = decode(bytes, &DMat4::IDENTITY, true, &[geometry], &[]).unwrap();

    assert_eq!(*mesh.primitives[0].indices, [0, 1, 2]);
    assert!(mesh.primitives[0].image.is_some());
}

/// The tile with a KTX2 texture (`KHR_texture_basisu`): the KTX2 image is the one handed over
#[test]
fn basisu_textures_prefer_the_ktx2_image() {
    let mesh = decode(
        include_bytes!("../../tests/data/lille_ktx2.glb"),
        &DMat4::IDENTITY,
        true,
        &[],
        &[],
    )
    .unwrap();
    let (bytes, mime) = mesh.image(&mesh.primitives[0]).unwrap();

    assert_eq!(mime, "image/ktx2");
    assert_eq!(&bytes[..12], b"\xabKTX 20\xbb\r\n\x1a\n");
}

#[test]
fn rejects_garbage() {
    assert!(decode(b"nope", &DMat4::IDENTITY, true, &[], &[]).is_err());
    assert!(decode(&LILLE[..40], &DMat4::IDENTITY, true, &[], &[]).is_err());
}

/// A glTF binary from its JSON and binary chunk
pub(super) fn glb(json: &Value, bin: &[u8]) -> Vec<u8> {
    let mut text = serde_json::to_vec(json).unwrap();

    while !text.len().is_multiple_of(4) {
        text.push(b' ');
    }

    let mut bin = bin.to_vec();

    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }

    let total = 20 + text.len() + if bin.is_empty() { 0 } else { 8 + bin.len() };
    let mut out = Vec::new();

    for v in [0x4654_6C67, 2, total, text.len(), JSON_CHUNK] {
        out.extend((v as u32).to_le_bytes());
    }
    out.extend(text);
    if !bin.is_empty() {
        out.extend((bin.len() as u32).to_le_bytes());
        out.extend((BIN_CHUNK as u32).to_le_bytes());
        out.extend(bin);
    }

    out
}

/// Little-endian bytes of f32 values, for test buffers
pub(super) fn f32s(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// One triangle: positions (x, y, z) then uv in a buffer, its accessors and node given by `json`
pub(super) fn triangle(json: &Value, bin: &[u8]) -> Result<Mesh, String> {
    decode(&glb(json, bin), &DMat4::IDENTITY, false, &[], &[])
}

/// Vertex `i` of the first primitive, ECEF
pub(super) fn vertex(mesh: &Mesh, i: usize) -> DVec3 {
    let p = &mesh.primitives[0].positions[i * 3..i * 3 + 3];

    mesh.anchor + DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]))
}

/// Deterministic pseudo-random numbers (xorshift)
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;

        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// JSON pointers of every value of a document
fn pointers(v: &Value, at: String, out: &mut Vec<String>) {
    match v {
        Value::Object(o) => {
            for (k, v) in o {
                pointers(v, format!("{at}/{k}"), out);
            }
        }
        Value::Array(a) => {
            for (i, v) in a.iter().enumerate() {
                pointers(v, format!("{at}/{i}"), out);
            }
        }
        _ => {}
    }
    out.push(at);
}

/// Values a malicious or broken file may hold
fn odd_value(r: &mut Random) -> Value {
    let values = [
        json!(0),
        json!(1),
        json!(2),
        json!(3),
        json!(4),
        json!(7),
        json!(255),
        json!(65_535),
        json!(u32::MAX),
        json!(u64::from(u32::MAX) + 2),
        json!(u64::MAX),
        json!(-1),
        json!(1e300),
        json!(0.5),
        json!("VEC3"),
        json!("SCALAR"),
        json!("MAT4"),
        json!("ATTRIBUTES"),
        json!("TRIANGLES"),
        json!("INDICES"),
        json!("OCTAHEDRAL"),
        json!("QUATERNION"),
        json!(null),
        json!([]),
        json!([0, 0]),
        json!([0, 1, 0, 1]),
        json!(vec![1.0; 16]),
        json!({"count": 2, "indices": {"bufferView": 0, "componentType": 5123}, "values": {"bufferView": 1}}),
        json!(5120),
        json!(5121),
        json!(5122),
        json!(5123),
        json!(5125),
        json!(5126),
    ];

    values[r.below(values.len())].clone()
}

/// Keys an attacker may add to any object
const KEYS: [&str; 12] = [
    "sparse",
    "byteStride",
    "byteOffset",
    "count",
    "matrix",
    "children",
    "mesh",
    "bufferView",
    "filter",
    "texCoord",
    "translation",
    "rotation",
];

fn try_all(bytes: &[u8]) {
    let _ = decode(bytes, &DMat4::IDENTITY, true, &[], &[]);

    if let Ok(requests) = draco_requests(bytes) {
        // Stand-in geometry for the Draco primitives, possibly inconsistent
        let draco: Vec<DracoGeometry> = requests
            .iter()
            .map(|r| DracoGeometry {
                mesh: r.mesh,
                primitive: r.primitive,
                positions: vec![0.0; 9],
                uvs: vec![0.0; 4],
                indices: vec![0, 1, 5],
                ..DracoGeometry::default()
            })
            .collect();
        let _ = decode(bytes, &DMat4::IDENTITY, true, &draco, &[]);
    }
}

/// Mutated fixtures (bytes flipped, truncated, JSON fields given odd values) never panic, hang or allocate
/// wildly: every outcome is a mesh or an error
#[test]
fn malformed_tiles_never_panic() {
    let fixtures: [&[u8]; 7] = [
        LILLE,
        include_bytes!("../../tests/data/helix_points_meshopt.glb"),
        include_bytes!("../../tests/data/lille_noq.glb"),
        include_bytes!("../../tests/data/lille_q.glb"),
        include_bytes!("../../tests/data/lille_vpf.glb"),
        include_bytes!("../../tests/data/lille_draco.glb"),
        include_bytes!("../../tests/data/lille_ktx2.glb"),
    ];
    let mut r = Random(0x9E37_79B9_7F4A_7C15);

    for fixture in fixtures {
        // Bytes
        for _ in 0..300 {
            let mut bytes = fixture.to_vec();

            match r.below(3) {
                0 => bytes.truncate(r.below(fixture.len())),
                1 => {
                    for _ in 0..=r.below(8) {
                        let i = r.below(bytes.len());

                        bytes[i] ^= 1 << r.below(8);
                    }
                }
                _ => {
                    // A header or chunk length overwritten
                    let i = r.below(40);
                    let v = [0u32, 1, 0xffff_fff0, u32::MAX, fixture.len() as u32][r.below(5)];

                    bytes[i..i + 4].copy_from_slice(&v.to_le_bytes());
                }
            }
            try_all(&bytes);
        }

        // JSON fields
        let (glb_bytes, _, _) = split(fixture).unwrap();
        let (json, bin) = parse_glb(glb_bytes).unwrap();
        let mut paths = Vec::new();

        pointers(&json, String::new(), &mut paths);

        for _ in 0..1000 {
            let mut json = json.clone();

            for _ in 0..=r.below(3) {
                let path = &paths[r.below(paths.len())];

                if r.below(4) == 0 {
                    if let Some(Value::Object(o)) = json.pointer_mut(path) {
                        o.insert(KEYS[r.below(KEYS.len())].to_owned(), odd_value(&mut r));
                    }
                } else if let Some(v) = json.pointer_mut(path) {
                    *v = odd_value(&mut r);
                }
            }
            try_all(&glb(&json, bin));
        }
    }
}

/// An SPZ stream of version 3: two splats, at (1, 0, 0) and (0, 2, 0) metres, the second faint
fn spz_stream() -> Vec<u8> {
    let mut out = Vec::new();

    for v in [0x5053_474e_u32, 3, 2] {
        out.extend(v.to_le_bytes());
    }
    // Degree 0, 12 fractional bits, no flags
    out.extend([0, 12, 0, 0]);
    for p in [[4096, 0, 0], [0, 8192, 0]] {
        for c in p {
            out.extend(&i32::to_le_bytes(c)[..3]);
        }
    }
    out.extend([255, 64]);
    out.extend([255, 0, 0, 0, 255, 0]);
    // Scales e^(s/16 - 10): 160 is 1 metre
    out.extend([160; 6]);
    // The identity: w largest, the others zero
    for _ in 0..2 {
        out.extend((3u32 << 30).to_le_bytes());
    }

    out
}

#[test]
fn splats_of_spz_come_out_in_world_axes() {
    let json = json!({
        "asset": {"version": "2.0"},
        "extensionsRequired": ["KHR_gaussian_splatting", "KHR_gaussian_splatting_compression_spz_2"],
        "buffers": [{"byteLength": 4}],
        "bufferViews": [{"buffer": 0, "byteLength": 4}],
        "meshes": [{"primitives": [{
            "mode": 0,
            "attributes": {"POSITION": 0},
            "extensions": {"KHR_gaussian_splatting": {
                "kernel": "ellipse",
                "extensions": {"KHR_gaussian_splatting_compression_spz_2": {"bufferView": 0}}
            }}
        }]}],
        "accessors": [{"componentType": 5126, "count": 2, "type": "VEC3"}],
        "nodes": [{"mesh": 0, "translation": [10.0, 0.0, 0.0]}],
        "scenes": [{"nodes": [0]}]
    });
    let bytes = glb(&json, &[0; 4]);

    assert_eq!(spz_requests(&bytes).unwrap()[0].view, 0);
    // Without the stream inflated: an error, not a panic
    assert!(decode(&bytes, &DMat4::IDENTITY, false, &[], &[]).is_err());

    let inflated = [Inflated {
        view: 0,
        bytes: spz_stream(),
    }];
    let mesh = decode(&bytes, &DMat4::IDENTITY, false, &[], &inflated).unwrap();
    let s = &mesh.splats[0];
    let at = |i: usize| mesh.anchor + DVec3::from(std::array::from_fn(|k| f64::from(s.positions[i * 3 + k])));

    assert!((at(0) - DVec3::new(11.0, 0.0, 0.0)).length() < 1e-3);
    assert!((at(1) - DVec3::new(10.0, 2.0, 0.0)).length() < 1e-3);
    // Unit spheres: a covariance of the identity
    assert!(
        s.covariances[0]
            .iter()
            .zip([1.0, 0.0, 0.0, 1.0, 0.0, 1.0])
            .all(|(a, b)| (a - b).abs() < 1e-3)
    );
    // Red, opaque; green, faint
    assert_eq!(s.colors[0][3], 255);
    assert!(s.colors[0][0] > 200 && s.colors[0][1] < 100);
    assert_eq!(s.colors[1][3], 64);

    // A truncated stream is an error
    let short = [Inflated {
        view: 0,
        bytes: spz_stream()[..30].to_vec(),
    }];

    assert!(decode(&bytes, &DMat4::IDENTITY, false, &[], &short).is_err());
}
