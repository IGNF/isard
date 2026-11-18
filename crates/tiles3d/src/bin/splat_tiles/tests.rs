use super::*;
use flate2::read::GzDecoder;
use glam::DMat4;
use isard_tiles3d::decode::{Inflated, decode, spz_requests};
use std::io::Read;

/// The SPZ streams of a tile, inflated as the page does
fn inflated(tile: &[u8]) -> Vec<Inflated> {
    spz_requests(tile)
        .unwrap()
        .into_iter()
        .map(|request| {
            let mut bytes = Vec::new();

            GzDecoder::new(&request.bytes[..]).read_to_end(&mut bytes).unwrap();

            Inflated {
                view: request.view,
                bytes,
            }
        })
        .collect()
}

fn frame() -> Frame {
    Frame {
        centers: vec![[1.0, 2.0, 3.0], [-4.0, 0.5, 2.0]],
        rotations: vec![[0.0, 0.0, 0.0, 1.0], [0.5, 0.5, 0.5, 0.5]],
        scales: vec![[0.1, 0.2, 0.3], [0.05, 0.05, 0.5]],
        colors: vec![[0.2, 0.5, 0.8], [0.9, 0.1, 0.4]],
        opacities: vec![0.8, 0.3],
    }
}

#[test]
fn a_tile_reads_back_as_written() {
    let frame = frame();
    let origin = [1.0, 1.0, 1.0];
    let tile = glb(&spz(&frame, origin), origin);
    let streams = inflated(&tile);
    // The reader turns glTF's y up to z up: back to the tileset's frame
    let mesh = decode(&tile, &DMat4::IDENTITY, true, &[], &streams).unwrap();
    let splats = &mesh.splats[0];
    let at =
        |i: usize| -> [f64; 3] { std::array::from_fn(|k| f64::from(splats.positions[i * 3 + k]) + mesh.anchor[k]) };

    for (i, c) in frame.centers.iter().enumerate() {
        let p = at(i);

        assert!((0..3).all(|k| (p[k] - f64::from(c[k])).abs() < 1e-3), "{p:?} {c:?}");
    }
    // The first splat's covariance: its axes' squared scales, unturned
    let [xx, xy, xz, yy, yz, zz] = splats.covariances[0];

    assert!(
        (xx - 0.01).abs() < 0.002 && (yy - 0.04).abs() < 0.006 && (zz - 0.09).abs() < 0.012,
        "{xx} {yy} {zz}"
    );
    assert!(xy.abs() < 1e-3 && xz.abs() < 1e-3 && yz.abs() < 1e-3);
    assert!(splats.colors[0][2] > splats.colors[0][0]);
}

#[test]
fn a_turned_splat_reads_back_turned() {
    let frame = frame();
    let tile = glb(&spz(&frame, [0.0; 3]), [0.0; 3]);
    let streams = inflated(&tile);
    let mesh = decode(&tile, &DMat4::IDENTITY, true, &[], &streams).unwrap();
    // The second splat's covariance as written: R diag(s²) Rᵀ
    let r = rotation(frame.rotations[1]);
    let s2 = frame.scales[1].map(|v| f64::from(v * v));
    let sigma = |a: usize, b: usize| (0..3).map(|k| r[a][k] * s2[k] * r[b][k]).sum::<f64>();
    let expected = [
        sigma(0, 0),
        sigma(0, 1),
        sigma(0, 2),
        sigma(1, 1),
        sigma(1, 2),
        sigma(2, 2),
    ];
    let got = mesh.splats[0].covariances[1].map(f64::from);

    assert!(
        expected.iter().zip(got).all(|(e, g)| (e - g).abs() < 0.02),
        "{expected:?} {got:?}"
    );
}

#[test]
fn one_splat_merges_into_itself() {
    let frame = frame();
    let one = Frame {
        centers: vec![frame.centers[1]; 8],
        rotations: vec![frame.rotations[1]; 8],
        scales: vec![frame.scales[1]; 8],
        colors: vec![frame.colors[1]; 8],
        opacities: vec![frame.opacities[1]; 8],
    };
    let merged = merged(&one, &(0..8).collect::<Vec<_>>(), 1);
    let mut scales = merged.scales[0];
    let mut expected = frame.scales[1];

    scales.sort_by(f32::total_cmp);
    expected.sort_by(f32::total_cmp);
    assert_eq!(merged.centers.len(), 1);
    assert!((0..3).all(|k| (scales[k] - expected[k]).abs() < 1e-3), "{scales:?}");
    assert!((merged.colors[0][0] - 0.9).abs() < 1e-5);
    // Eight on one another: their coverage, at most opaque
    assert!((merged.opacities[0] - 1.0).abs() < 1e-5);
}
