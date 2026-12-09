//! A 3D tile's content (glb, b3dm, i3dm, pnts, cmpt) or a SOG file's splats as `isard-tiles3d` decodes it, entirely
//! here as the native engine does (`decode::decode_here`: its Draco geometry by `isard_graphic_engine::formats::draco`, its SPZ streams
//! inflated, then `decode::decode`): its triangle meshes, points and splats relative to one ECEF anchor, their images
//! still encoded, its features' properties (a batch table, `EXT_structural_metadata`) and its animations.

use super::size;
use glam::{DMat4, DVec3};
use isard_layers::city::tiles3d::content::{Mesh, decode, decode_here};
use std::fmt::Write;

/// Property names listed at most
const NAMES: usize = 12;
/// An anchor nearer the Earth's center than this (metres) is a model's own frame, not a place on the Earth
const ON_EARTH: f64 = 6.0e6;

/// The container of a tile by its first bytes, and its version as its header says
fn container(bytes: &[u8]) -> String {
    let version = bytes
        .get(4..8)
        .map_or(0, |v| u32::from_le_bytes([v[0], v[1], v[2], v[3]]));

    match bytes.get(..4) {
        Some(b"glTF") => format!("binary glTF {version}"),
        Some(b"b3dm") => format!("Batched 3D Model (b3dm) {version}"),
        Some(b"i3dm") => format!("Instanced 3D Model (i3dm) {version}"),
        Some(b"pnts") => format!("Point Cloud (pnts) {version}"),
        Some(b"cmpt") => format!("Composite (cmpt) {version}"),
        _ => "SOG splats (a zip of WebP images)".to_owned(),
    }
}

/// What a decoded tile holds
fn mesh(out: &mut String, mesh: &Mesh) {
    let anchor = mesh.anchor;
    let on_earth = anchor.length() > ON_EARTH;

    if on_earth {
        let geodetic = isard_geodesy::body::from_ecef(anchor);

        let _ = writeln!(
            out,
            "anchor (ECEF): {:.1}, {:.1}, {:.1} = lon {:.5}, lat {:.5}, {:.1} m above the ellipsoid",
            anchor.x, anchor.y, anchor.z, geodetic.x, geodetic.y, geodetic.z
        );
    } else {
        let _ = writeln!(
            out,
            "anchor: {:.1}, {:.1}, {:.1} (a model's own frame: the tileset's transform places it)",
            anchor.x, anchor.y, anchor.z
        );
    }

    if !mesh.primitives.is_empty() {
        let vertices: usize = mesh.primitives.iter().map(|p| p.positions.len() / 3).sum();
        let triangles: usize = mesh.primitives.iter().map(|p| p.indices.len() / 3).sum();
        let textured = mesh.primitives.iter().filter(|p| p.image.is_some()).count();
        let (mut min, mut max) = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));

        for p in mesh.primitives.iter().flat_map(|p| p.positions.as_chunks::<3>().0) {
            let v = DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));

            (min, max) = (min.min(v), max.max(v));
        }

        let extent = max - min;

        let _ = writeln!(
            out,
            "{} triangle primitives: {vertices} vertices, {triangles} triangles, {textured} textured; {:.1} × {:.1} × \
             {:.1} m ({})",
            mesh.primitives.len(),
            extent.x,
            extent.y,
            extent.z,
            if on_earth { "ECEF axes" } else { "z up" }
        );
    }
    for (i, points) in mesh.points.iter().enumerate() {
        let colored = points.colors.iter().any(|c| *c != [255; 4]);

        let _ = writeln!(
            out,
            "points {i}: {} points{}{}",
            points.positions.len() / 3,
            if colored { ", colored" } else { "" },
            if points.normals.is_empty() {
                ""
            } else {
                ", with normals"
            }
        );
    }
    for (i, splats) in mesh.splats.iter().enumerate() {
        let _ = writeln!(out, "splats {i}: {} Gaussian splats", splats.positions.len() / 3);
    }
    if !mesh.images.is_empty() {
        let _ = writeln!(
            out,
            "images (left encoded, the GPU's or the browser's to decode): {}",
            mesh.images
                .iter()
                .map(|(bytes, mime)| format!("{mime} {}", size(bytes.len())))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    if let Some(properties) = &mesh.properties {
        let names = &properties.names;
        let more = names
            .len()
            .checked_sub(NAMES)
            .filter(|&n| n > 0)
            .map_or(String::new(), |n| format!(" and {n} more"));

        let _ = writeln!(
            out,
            "features: {}, their properties {}{more}",
            properties.features.len(),
            names.iter().take(NAMES).cloned().collect::<Vec<_>>().join(", ")
        );
    }
    if let Some(rig) = &mesh.rig {
        let _ = writeln!(out, "animations: {}", rig.clips().collect::<Vec<_>>().join(", "));
    }
}

/// The report of a 3D tile's content or a SOG file
pub(crate) fn report(bytes: &[u8]) -> Result<String, String> {
    // Decoded as a tileset of 3D Tiles 1.0 holds it (glTF's y up), at no transform of its own. A SOG file straight
    // through `decode`: it has neither Draco geometry nor SPZ streams, and `decode_here` looks for them in a glb
    let decoded = if bytes.starts_with(b"PK\x03\x04") {
        decode(bytes, &DMat4::IDENTITY, true, &[], &[])?
    } else {
        decode_here(bytes, &DMat4::IDENTITY, true)?
    };
    let mut out = format!(
        "{} (isard_layers::city::tiles3d::content::{})\n",
        container(bytes),
        if bytes.starts_with(b"PK\x03\x04") {
            "decode"
        } else {
            "decode_here"
        }
    );

    mesh(&mut out, &decoded);

    Ok(out.trim_end().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn containers_by_their_header() {
        assert_eq!(container(b"b3dm\x01\0\0\0"), "Batched 3D Model (b3dm) 1");
        assert_eq!(container(b"glTF\x02\0\0\0"), "binary glTF 2");
        assert!(container(b"PK\x03\x04").starts_with("SOG"));
    }

    #[test]
    fn a_malformed_tile_is_an_error() {
        assert!(report(b"b3dm\x01\0\0\0\x10\0\0\0").is_err());
    }
}
