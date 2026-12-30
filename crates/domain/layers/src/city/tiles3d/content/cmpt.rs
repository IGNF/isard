//! Composite tiles (`.cmpt`, 3D Tiles 1.0): the tiles it holds one after the other, those of the composites among them
//! in their place, each decoded in turn by `content::decode` and merged into one mesh here.

use super::Mesh;
use crate::city::tiles3d::metadata::Properties;
use isard_graphic_engine::formats::bytes::{slice, u32_at};
use isard_graphic_engine::formats::gltf::{Points, Primitive, Splats};
use std::rc::Rc;

/// Composites read one inside the other at most. The format sets no limit; a file nesting them deeper is taken for a
/// malformed one (a header is 16 bytes: a small file could nest tens of thousands, past the end of the stack)
const MAX_DEPTH: u32 = 8;

/// Whether a content is a Composite, by its magic
pub(super) fn is_cmpt(bytes: &[u8]) -> bool {
    bytes.starts_with(b"cmpt")
}

/// The tiles of a Composite, none of them one itself: those of the composites it holds in their place
pub(super) fn tiles(bytes: &[u8]) -> Result<Vec<&[u8]>, String> {
    let mut out = Vec::new();

    add_tiles(bytes, 0, &mut out)?;

    Ok(out)
}

/// Adds the tiles of a Composite `depth` composites deep to `out`: after its 16-byte header, each tile whole (its own
/// header's length)
fn add_tiles<'a>(bytes: &'a [u8], depth: u32, out: &mut Vec<&'a [u8]>) -> Result<(), String> {
    if depth == MAX_DEPTH {
        return Err(format!("cmpt: more than {MAX_DEPTH} one inside the other"));
    }

    let count = u32_at(bytes, 12)?;
    let end = u32_at(bytes, 8)?.min(bytes.len());
    let mut at = 16;

    for _ in 0..count {
        let length = u32_at(bytes, at + 8)?;
        let tile = slice(bytes, at, length)
            .filter(|_| at + length <= end && length >= 12)
            .ok_or("truncated cmpt")?;

        if is_cmpt(tile) {
            add_tiles(tile, depth + 1, out)?;
        } else {
            out.push(tile);
        }
        at += length;
    }

    Ok(())
}

/// Features a mesh has: its properties' rows, or more where its vertices name others
fn feature_count(mesh: &Mesh) -> usize {
    let named = mesh
        .primitives
        .iter()
        .filter_map(|primitive| primitive.features.as_ref())
        .flat_map(|features| features.iter())
        .fold(-1.0, |last: f32, &feature| last.max(feature));

    ((named + 1.0) as usize).max(
        mesh.properties
            .as_ref()
            .map_or(0, |properties| properties.features.len()),
    )
}

/// The meshes of a Composite's tiles as one, around the first's anchor: their primitives, images, points and splats,
/// each tile's features numbered after those of the tiles before it, its properties after theirs
pub(super) fn merge(meshes: Vec<Mesh>) -> Result<Mesh, String> {
    let mut meshes = meshes.into_iter();
    let mut out = meshes.next().ok_or("an empty cmpt")?;
    let mut features = feature_count(&out);
    let mut tables = vec![(out.properties.take(), features)];

    for mesh in meshes {
        let shift = (mesh.anchor - out.anchor).as_vec3().to_array();
        let images = out.images.len();
        let count = feature_count(&mesh);
        let moved = |positions: Vec<f32>| -> Vec<f32> {
            positions
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|p| [p[0] + shift[0], p[1] + shift[1], p[2] + shift[2]])
                .collect()
        };
        let numbered = |own: Rc<[f32]>| -> Rc<[f32]> { own.iter().map(|&feature| feature + features as f32).collect() };

        out.images.extend(mesh.images);
        out.primitives.extend(mesh.primitives.into_iter().map(|p| Primitive {
            positions: moved(p.positions),
            image: p.image.map(|i| i + images),
            features: p.features.map(numbered),
            ..p
        }));
        out.points.extend(mesh.points.into_iter().map(|p| Points {
            positions: moved(p.positions),
            ..p
        }));
        out.splats.extend(mesh.splats.into_iter().map(|s| Splats {
            positions: moved(s.positions),
            ..s
        }));
        tables.push((mesh.properties, count));
        features = features.saturating_add(count);
    }
    out.properties = Properties::joined(tables);
    // Each tile's palette is its own, and a tile is drawn at rest
    out.rig = None;

    Ok(out)
}
