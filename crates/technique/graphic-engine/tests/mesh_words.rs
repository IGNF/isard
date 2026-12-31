//! A mesh in words and back (`Mesh::to_words`, `Mesh::from_words`), as a thread or a worker hands a model to the engine,
//! on Khronos' glTF-Sample-Assets: a textured box (meshopt-compressed) and a skinned, animated mesh (feature
//! `animation`), a cube with morph targets; and on a helix of points, and splats made here

#![cfg(feature = "animation")]

use glam::DMat4;
use isard_graphic_engine::formats::gltf::{Mesh, Splats};

const TEXTURED: &[u8] = include_bytes!("../data/BoxTextured_meshopt.glb");
const RIGGED: &[u8] = include_bytes!("../data/RiggedSimple.glb");
const MORPHED: &[u8] = include_bytes!("../data/AnimatedMorphCube.glb");
const POINTS: &[u8] = include_bytes!("../data/helix_points.glb");

fn read(glb: &[u8]) -> Mesh {
    Mesh::from_glb(glb, &DMat4::IDENTITY).expect("the model decoded")
}

#[test]
fn a_mesh_reads_back_from_its_words() {
    // Each holds what it is here for: a rig, morph targets, points
    assert!(read(RIGGED).rig.is_some());
    assert!(read(MORPHED).primitives.iter().any(|p| p.morph.is_some()));
    assert!(!read(POINTS).points.is_empty());

    for model in [TEXTURED, RIGGED, MORPHED, POINTS] {
        let mesh = read(model);
        let back = Mesh::from_words(&mesh.to_words()).expect("the mesh read back");

        assert_alike(&back, &mesh);
    }
}

#[test]
fn splats_read_back_from_their_words() {
    let mut mesh = read(TEXTURED);

    mesh.splats = vec![Splats {
        positions: vec![1.0, -2.0, 3.5, 4.0, 5.0, -6.25],
        covariances: vec![[1.0, 0.1, 0.2, 2.0, 0.3, 3.0], [4.0, -0.4, 0.5, 5.0, -0.6, 6.0]],
        colors: vec![[1, 2, 3, 4], [250, 128, 0, 255]],
    }];

    let back = Mesh::from_words(&mesh.to_words()).expect("the mesh read back");

    assert_eq!(back.splats.len(), 1);
    assert_alike(&back, &mesh);
}

#[test]
fn words_cut_short_are_an_error() {
    let words = read(TEXTURED).to_words();

    assert!(Mesh::from_words(&words[..words.len() / 2]).is_err());
    assert!(Mesh::from_words(&[]).is_err());
}

#[test]
fn a_file_that_is_not_a_glb_is_an_error() {
    assert!(Mesh::from_glb(b"not a glTF", &DMat4::IDENTITY).is_err());
}

fn assert_alike(read: &Mesh, mesh: &Mesh) {
    assert_eq!(read.anchor, mesh.anchor);
    assert_eq!(read.primitives.len(), mesh.primitives.len());
    for (a, b) in read.primitives.iter().zip(&mesh.primitives) {
        assert_eq!(a.positions, b.positions);
        assert_eq!(*a.uvs, *b.uvs);
        assert_eq!(*a.indices, *b.indices);
        assert_eq!(a.image, b.image);
        assert_eq!(a.wrap, b.wrap);
        assert_eq!(a.color, b.color);
        assert_eq!(a.features.as_deref(), b.features.as_deref());
        assert_eq!(a.skin, b.skin);
        assert_eq!(
            a.morph.as_ref().map(|m| (m.set, &m.offsets)),
            b.morph.as_ref().map(|m| (m.set, &m.offsets))
        );
    }
    assert_eq!(read.points.len(), mesh.points.len());
    for (a, b) in read.points.iter().zip(&mesh.points) {
        assert_eq!(a.positions, b.positions);
        assert_eq!(a.colors, b.colors);
        assert_eq!(a.normals, b.normals);
    }
    assert_eq!(read.splats.len(), mesh.splats.len());
    for (a, b) in read.splats.iter().zip(&mesh.splats) {
        assert_eq!(a.positions, b.positions);
        assert_eq!(a.covariances, b.covariances);
        assert_eq!(a.colors, b.colors);
    }
    assert_eq!(read.images, mesh.images);
    assert_eq!(read.rig, mesh.rig);
    assert_eq!(read.listed_features, mesh.listed_features);
}
