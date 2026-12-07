//! A model's file decoded and packed as the threads hand it to the engine (`city::models::file`), on Khronos'
//! glTF-Sample-Assets kept by the graphic engine: a textured box (meshopt-compressed) and a skinned, animated mesh

use isard_graphic_engine::formats::gltf::Mesh;
use isard_layers::city::models::file::{decode, pack, unpack};

const TEXTURED: &[u8] = include_bytes!("../../../technique/graphic-engine/data/BoxTextured_meshopt.glb");
const RIGGED: &[u8] = include_bytes!("../../../technique/graphic-engine/data/RiggedSimple.glb");

#[test]
fn a_decoded_model_reads_back_as_packed() {
    for model in [TEXTURED, RIGGED] {
        let mesh = decode(model).expect("the model decoded");
        let read = unpack(&pack(&mesh)).expect("the model read back");

        assert_alike(&read, &mesh);
    }
}

#[test]
fn a_buffer_cut_short_is_an_error() {
    let words = pack(&decode(TEXTURED).expect("the model decoded"));

    assert!(unpack(&words[..words.len() / 2]).is_err());
    assert!(unpack(&[]).is_err());
}

#[test]
fn a_file_that_is_not_a_model_is_an_error() {
    assert!(decode(b"not a glTF").is_err());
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
}
