//! The glTF decoder against the reference: the summaries of `data/gltf.json`, made by
//! `bun scripts/test/gltf-fixture.ts` from glTF Transform on Khronos sample models and tiles of the repository. Their
//! Draco primitives decoded by `formats::draco`, their animations read (features `draco` and `animation`).

#![cfg(all(feature = "draco", feature = "animation"))]

use glam::{DMat4, DVec3};
use isard_graphic_engine::formats::gltf::Mesh;
use serde_json::Value;

/// What a decoder reads of a model, in the fixture's terms
struct Summary {
    /// Per triangle primitive: vertices, triangles, their indices' hash, bounds, texture coordinates' bounds, color, textured, targets
    triangles: Vec<Value>,
    /// Per point primitive: count and bounds
    points: Vec<Value>,
    images: usize,
    clips: Vec<String>,
}

fn bounds(values: impl Iterator<Item = [f64; 3]>) -> Value {
    let (min, max) = values.fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(a, b), p| {
        (a.min(DVec3::from(p)), b.max(DVec3::from(p)))
    });

    serde_json::json!([min.to_array(), max.to_array()])
}

fn uv_bounds(uvs: &[f32]) -> Value {
    let (mut min, mut max) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);

    for uv in uvs.as_chunks::<2>().0 {
        for k in 0..2 {
            min[k] = min[k].min(f64::from(uv[k]));
            max[k] = max[k].max(f64::from(uv[k]));
        }
    }

    serde_json::json!([min, max])
}

/// A color as the screen shows it back to glTF's linear factor
fn linear([r, g, b, a]: [f32; 4]) -> [f64; 4] {
    let channel = |c: f32| {
        let c = f64::from(c);

        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };

    [channel(r), channel(g), channel(b), f64::from(a)]
}

/// The triangles' indices as one number, each triangle from its smallest index: swapped corners or triangles change it,
/// the corner a triangle starts from does not
fn index_hash(indices: &[u32]) -> u32 {
    indices
        .as_chunks::<3>()
        .0
        .iter()
        .flat_map(|&[a, b, c]| {
            if a <= b && a <= c {
                [a, b, c]
            } else if b <= c {
                [b, c, a]
            } else {
                [c, a, b]
            }
        })
        .fold(0, |hash: u32, index| hash.wrapping_mul(31).wrapping_add(index))
}

/// The decoder's reading of a glTF binary, in the scene's axes
fn summary(bytes: &[u8]) -> Summary {
    let mesh = Mesh::from_glb(bytes, &DMat4::IDENTITY).expect("a model that decodes");
    let at = |p: &[f32; 3]| (mesh.anchor + DVec3::from(p.map(f64::from))).to_array();
    let triangles = mesh
        .primitives
        .iter()
        .map(|p| {
            serde_json::json!({
                "vertices": p.positions.len() / 3,
                "triangles": p.indices.len() / 3,
                "indexHash": index_hash(&p.indices),
                "bounds": bounds(p.positions.as_chunks::<3>().0.iter().map(at)),
                "uvBounds": uv_bounds(&p.uvs),
                "color": linear(p.color),
                "textured": p.image.is_some(),
                "targets": p.morph.as_ref().map_or(0, |m| m.offsets.len()),
            })
        })
        .collect();
    let points = mesh
        .points
        .iter()
        .map(|p| {
            serde_json::json!({
                "count": p.positions.len() / 3,
                "bounds": bounds(p.positions.as_chunks::<3>().0.iter().map(at)),
            })
        })
        .collect();

    Summary {
        triangles,
        points,
        images: mesh.images.len(),
        clips: mesh
            .rig
            .as_ref()
            .map_or_else(Vec::new, |r| r.clips().map(str::to_owned).collect()),
    }
}

/// Whether two numbers or two trees of numbers agree within `tolerance` (absolute) plus `relative` of their size
fn close(a: &Value, b: &Value, tolerance: f64, relative: f64) -> bool {
    match (a, b) {
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| close(a, b, tolerance, relative))
        }
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap_or(f64::NAN), b.as_f64().unwrap_or(f64::NAN));

            (a - b).abs() <= tolerance + relative * a.abs().max(b.abs())
        }
        _ => a == b,
    }
}

#[test]
fn decodes_as_gltf_transform_reads() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/data/");
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(format!("{root}gltf.json")).unwrap()).unwrap();
    let tolerance = &fixture["tolerance"];
    let number = |key: &str| tolerance[key].as_f64().unwrap();
    let mut failures = Vec::new();

    for model in fixture["models"].as_array().unwrap() {
        let file = model["file"].as_str().unwrap();
        let read = summary(&std::fs::read(format!("{root}{file}")).unwrap());
        let mut check = |what: String, ok: bool, expected: &Value, got: &Value| {
            if !ok {
                failures.push(format!("{file} {what}: expected {expected}, got {got}"));
            }
        };
        let expected = model["triangles"].as_array().unwrap();

        check(
            "triangle primitives".into(),
            expected.len() == read.triangles.len(),
            &expected.len().into(),
            &read.triangles.len().into(),
        );
        for (k, (e, g)) in expected.iter().zip(&read.triangles).enumerate() {
            for (key, tolerance, relative) in [
                ("vertices", 0.0, 0.0),
                ("triangles", 0.0, 0.0),
                ("indexHash", 0.0, 0.0),
                ("bounds", number("position"), number("relative")),
                ("uvBounds", number("uv"), 0.0),
                ("color", number("color"), 0.0),
                ("textured", 0.0, 0.0),
                ("targets", 0.0, 0.0),
            ] {
                check(
                    format!("triangles {k} {key}"),
                    close(&e[key], &g[key], tolerance, relative),
                    &e[key],
                    &g[key],
                );
            }
        }

        let expected = model["points"].as_array().unwrap();

        check(
            "point primitives".into(),
            expected.len() == read.points.len(),
            &expected.len().into(),
            &read.points.len().into(),
        );
        for (k, (e, g)) in expected.iter().zip(&read.points).enumerate() {
            check(
                format!("points {k} count"),
                e["count"] == g["count"],
                &e["count"],
                &g["count"],
            );
            check(
                format!("points {k} bounds"),
                close(&e["bounds"], &g["bounds"], number("position"), number("relative")),
                &e["bounds"],
                &g["bounds"],
            );
        }
        check(
            "images".into(),
            model["images"] == read.images,
            &model["images"],
            &read.images.into(),
        );

        let clips: Vec<Value> = read.clips.iter().map(|c| Value::from(c.as_str())).collect();

        check(
            "clips".into(),
            model["clips"] == Value::from(clips.clone()),
            &model["clips"],
            &clips.into(),
        );
    }

    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
