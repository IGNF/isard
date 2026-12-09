//! Composite tiles (`.cmpt`, 3D Tiles 1.0): its inner tiles one after the other, each whole, decoded in turn by
//! `content::decode` and merged into one mesh here.

use super::Mesh;
use isard_graphic_engine::formats::bytes::{slice, u32_at};
use isard_graphic_engine::formats::gltf::{Points, Primitive};

/// The tiles of a Composite (`.cmpt`): after its 16-byte header, each tile whole (its own header's length)
pub(super) fn tiles(bytes: &[u8]) -> Result<Vec<&[u8]>, String> {
    let count = u32_at(bytes, 12)?;
    let end = u32_at(bytes, 8)?.min(bytes.len());
    let mut at = 16;
    let mut tiles = Vec::new();

    for _ in 0..count {
        let length = u32_at(bytes, at + 8)?;
        let tile = slice(bytes, at, length)
            .filter(|_| at + length <= end && length >= 12)
            .ok_or("truncated cmpt")?;

        tiles.push(tile);
        at += length;
    }

    Ok(tiles)
}

/// The meshes of a Composite's tiles as one, around the first's anchor: their primitives, images and points; the
/// features' properties kept when a single tile has some (they index each tile's own features)
pub(super) fn merge(meshes: Vec<Mesh>) -> Result<Mesh, String> {
    let mut meshes = meshes.into_iter();
    let mut out = meshes.next().ok_or("an empty cmpt")?;
    let mut properties = usize::from(out.properties.is_some());

    for mesh in meshes {
        let shift = (mesh.anchor - out.anchor).as_vec3().to_array();
        let images = out.images.len();
        let moved = |positions: Vec<f32>| -> Vec<f32> {
            positions
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|p| [p[0] + shift[0], p[1] + shift[1], p[2] + shift[2]])
                .collect()
        };

        out.images.extend(mesh.images);
        out.primitives.extend(mesh.primitives.into_iter().map(|p| Primitive {
            positions: moved(p.positions),
            image: p.image.map(|i| i + images),
            ..p
        }));
        out.points.extend(mesh.points.into_iter().map(|p| Points {
            positions: moved(p.positions),
            ..p
        }));
        if mesh.properties.is_some() {
            properties += 1;
            out.properties = out.properties.or(mesh.properties);
        }
    }
    if properties > 1 {
        out.properties = None;
    }
    out.rig = None;

    Ok(out)
}
