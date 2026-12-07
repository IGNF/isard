//! A mesh in words and back (`Mesh::to_words`, `Mesh::from_words`), as a thread or a worker hands a model to the engine,
//! on Khronos' glTF-Sample-Assets: a textured box (meshopt-compressed) and a skinned, animated mesh (feature
//! `animation`)

#![cfg(feature = "animation")]

use glam::DMat4;
use isard_graphic_engine::formats::gltf::Mesh;

const TEXTURED: &[u8] = include_bytes!("../data/BoxTextured_meshopt.glb");
const RIGGED: &[u8] = include_bytes!("../data/RiggedSimple.glb");

fn read(glb: &[u8]) -> Mesh {
    Mesh::from_glb(glb, &DMat4::IDENTITY).expect("the model decoded")
}

#[test]
fn a_mesh_reads_back_from_its_words() {
    for model in [TEXTURED, RIGGED] {
        let mesh = read(model);
        let back = Mesh::from_words(&mesh.to_words()).expect("the mesh read back");

        assert_alike(&back, &mesh);
    }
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
        assert_eq!(a.color, b.color);
        assert_eq!(a.features.as_deref(), b.features.as_deref());
        assert_eq!(a.skin, b.skin);
    }
    assert_eq!(read.images, mesh.images);
    assert_eq!(read.rig.is_some(), mesh.rig.is_some());
    assert_eq!(read.listed_features, mesh.listed_features);
}
