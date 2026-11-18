//! Decoding of 3D Tiles content: Batched 3D Model (`.b3dm`, 3D Tiles 1.0), Instanced 3D Model (`.i3dm`), Point Cloud
//! (`.pnts`), Composite (`.cmpt`, its tiles merged) and binary glTF (`.glb`, 3D Tiles 1.1, its triangles and points),
//! into meshes and points ready for the GPU. Pure Rust, no I/O:
//! images stay encoded, the browser decodes them.
//!
//! Positions go through the glTF node transforms, the y-up to z-up rotation, `RTC_CENTER` and the tile transform, to
//! ECEF; they are stored in f32 relative to an anchor (the tile's center), exact to the millimetre over tens of
//! kilometres.
//!
//! Content comes from the network: every size and offset is checked (overflow included) before it is used or
//! allocated, so a malformed tile is an error, never a panic.
//!
//! `container` opens the b3dm and glb containers, `gltf` walks the scene and builds the primitives, `accessor` reads
//! their values, `meshopt` decompresses the `EXT_meshopt_compression` buffer views, `pnts` reads the point clouds of
//! 3D Tiles 1.0, `splats` the Gaussian splats of glTF (`KHR_gaussian_splatting`), `sog` those of a SOG file,
//! `metadata` the properties of the features, `animation` the rig of a model with animations.

#![forbid(unsafe_code)]

mod accessor;
mod animation;
mod container;
mod gltf;
#[cfg(any(feature = "module", test))]
mod i3dm;
pub mod meshopt;
mod metadata;
mod pnts;
#[cfg(feature = "sog")]
mod sog;
mod splats;
mod table;
#[cfg(test)]
mod tests;

/// A SOG file's splats as stored, in its scene's axes (`bun run splats:tiles`)
#[cfg(feature = "sog")]
pub use sog::{core as splats_core, decode as read_sog};
/// Splats as a file stores them: centers, unit quaternions (x, y, z, w), linear scales, colors of degree 0 (0-1) and
/// opacities (0-1)
pub use splats::Stored as StoredSplats;

pub use animation::{MAX_JOINTS, Rig, Skin, blend};
pub use metadata::{Properties, Property};

use container::{parse_glb, split};
use glam::{DMat4, DVec3};
use gltf::{DRACO, Gltf, decode_glb, index, uv_set};
pub use pnts::oct_decode;
use std::rc::Rc;

/// One textured triangle mesh. A mesh used by several nodes of the scene (instances) gives a primitive per node: its
/// positions are its own (moved by the node), its texture coordinates, triangles and image shared
pub struct Primitive {
    /// x, y, z relative to the anchor (ECEF axes, metres)
    pub positions: Vec<f32>,
    /// u, v per vertex (zeros without texture coordinates)
    pub uvs: Rc<[f32]>,
    /// Triangles, three vertex indices each (counter-clockwise front faces, as glTF)
    pub indices: Rc<[u32]>,
    /// Its image in `Mesh::images`
    pub image: Option<usize>,
    /// Base color factor of its material (linear RGBA, white by default), which multiplies the image
    pub color: [f32; 4],
    /// The feature of each vertex (`EXT_mesh_features` feature IDs, a b3dm's `_BATCHID`), None without
    pub features: Option<Rc<[f32]>>,
    /// The palette entries of each vertex and their weights (`Mesh::rig`), None in a model without animations
    pub skin: Option<Vec<Skin>>,
    /// Its morph targets, in a model whose clips move their weights; None without (a model without animations has its
    /// targets' weights at rest applied to its positions)
    pub morph: Option<MorphTargets>,
}

/// The morph targets of a primitive: its set of weights in the rig (`Rig::weights`) and each target's offsets, x, y, z
/// a vertex in the axes of `Primitive::positions`
pub struct MorphTargets {
    /// Its set of weights in `Mesh::rig`
    pub set: u32,
    /// Each target's offsets, x, y, z a vertex (empty for a target without positions)
    pub offsets: Vec<Vec<f32>>,
}

/// Points (a `.pnts`, or a glTF primitive of mode 0)
pub struct Points {
    /// x, y, z relative to the anchor (ECEF axes, metres)
    pub positions: Vec<f32>,
    /// RGBA per point (white without colors)
    pub colors: Vec<[u8; 4]>,
    /// Unit normal per point (ECEF axes), empty without normals
    pub normals: Vec<[f32; 3]>,
}

/// Gaussian splats (glTF primitives of `KHR_gaussian_splatting`)
pub struct Splats {
    /// x, y, z relative to the anchor (ECEF axes, metres)
    pub positions: Vec<f32>,
    /// The 3D covariance of each (ECEF axes, square metres): xx, xy, xz, yy, yz, zz
    pub covariances: Vec<[f32; 6]>,
    /// RGB of degree 0 (display) and opacity, per splat
    pub colors: Vec<[u8; 4]>,
}

/// A buffer view the caller inflated (an SPZ stream, gzip-compressed): its index in the glTF and its bytes
pub struct Inflated {
    /// The buffer view
    pub view: usize,
    /// Its bytes inflated
    pub bytes: Vec<u8>,
}

/// A decoded tile: its triangle primitives, its points, its splats, their images and feature properties, all relative
/// to one ECEF anchor
pub struct Mesh {
    /// ECEF origin of the positions
    pub anchor: DVec3,
    /// Triangle meshes, one per glTF primitive and node using it
    pub primitives: Vec<Primitive>,
    /// Encoded images (JPEG, PNG, WebP, KTX2) and their media types, each once however many primitives use it
    pub images: Vec<(Rc<[u8]>, String)>,
    /// Point primitives (a `.pnts`, glTF primitives of mode 0)
    pub points: Vec<Points>,
    /// Gaussian splats
    pub splats: Vec<Splats>,
    /// The properties of its features (`Primitive::features` index them)
    pub properties: Option<Properties>,
    /// Its animations (glTF `animations`), None without
    pub rig: Option<Rig>,
}

impl Mesh {
    /// The encoded image of a primitive and its media type
    #[must_use]
    pub fn image(&self, primitive: &Primitive) -> Option<(&[u8], &str)> {
        let (bytes, mime) = self.images.get(primitive.image?)?;

        Some((bytes, mime))
    }
}

/// A Draco-compressed primitive (`KHR_draco_mesh_compression`) or point cloud (`3DTILES_draco_point_compression`,
/// mesh and primitive 0), for an external Draco decoder
pub struct DracoRequest {
    /// Index of the glTF mesh (0 for a `.pnts`)
    pub mesh: usize,
    /// Index of the primitive in that mesh (0 for a `.pnts`)
    pub primitive: usize,
    /// The compressed geometry
    pub data: Vec<u8>,
    /// Draco attribute id of the positions
    pub position: u32,
    /// Draco attribute id of the texture coordinates (triangles only), None without
    pub uv: Option<u32>,
    /// Draco attribute id of the colors (points only), None without
    pub color: Option<u32>,
    /// Draco attribute id of the normals (points only), None without
    pub normal: Option<u32>,
    /// Points (no triangles)
    pub points: bool,
}

/// What a Draco decoder returns for a request: positions, uv, colors and normals as stored (before the node
/// transforms), triangles (none for points)
#[derive(Default)]
pub struct DracoGeometry {
    /// The `DracoRequest::mesh` it answers
    pub mesh: usize,
    /// The `DracoRequest::primitive` it answers
    pub primitive: usize,
    /// x, y, z per vertex, in the primitive's own frame
    pub positions: Vec<f32>,
    /// u, v per vertex, empty without
    pub uvs: Vec<f32>,
    /// Triangles, three vertex indices each (empty for points)
    pub indices: Vec<u32>,
    /// Three or four per point
    pub colors: Vec<f32>,
    /// x, y, z per point, empty without
    pub normals: Vec<f32>,
}

/// Decodes a `.b3dm` or `.glb` tile. `transform`: the tile's world transform; `y_up`: glTF y-up to 3D Tiles z-up
/// (always for `.b3dm` of 3D Tiles 1.0, unless the tileset says `gltfUpAxis: Z`).
/// Draco primitives are decoded beforehand by the caller (`draco_requests`) and passed in `draco`; the SPZ streams of
/// splats inflated (`spz_requests`) and passed in `spz`.
///
/// # Errors
///
/// Errors on a malformed tile: a JSON document or an unsupported format (b3dm, pnts and glb only), a truncated or bad
/// header, feature table or glTF chunk, or glTF content that does not decode (an unsupported required extension, bad
/// accessors or views, Draco geometry missing from `draco`…); the error says which
pub fn decode(
    bytes: &[u8],
    transform: &DMat4,
    y_up: bool,
    draco: &[DracoGeometry],
    spz: &[Inflated],
) -> Result<Mesh, String> {
    if is_pnts(bytes) {
        let (world, mut points) = pnts::decode(bytes, transform, draco)?;
        let anchor = center(&world).unwrap_or_else(|| transform.transform_point3(DVec3::ZERO));

        points.positions = relative(&world, anchor);

        return Ok(Mesh {
            anchor,
            primitives: Vec::new(),
            images: Vec::new(),
            points: vec![points],
            splats: Vec::new(),
            properties: None,
            rig: None,
        });
    }

    // Instanced and composite tiles: decoded in the workers only (the engines without workers leave them out)
    if matches!(bytes.get(..4), Some(b"i3dm" | b"cmpt")) {
        #[cfg(any(feature = "module", test))]
        return decode_instanced(bytes, transform, y_up, (draco, spz));
        #[cfg(not(any(feature = "module", test)))]
        return Err("i3dm and cmpt tiles need the decoding workers".to_owned());
    }

    // A zip: SOG splats, decoded in the workers only
    if bytes.get(..4) == Some(b"PK\x03\x04") {
        #[cfg(feature = "sog")]
        return decode_sog(bytes, transform, y_up);
        #[cfg(not(feature = "sog"))]
        return Err("SOG splats need the decoding workers".to_owned());
    }

    let (glb, rtc, batch) = split(bytes)?;

    decode_glb(glb, transform, y_up, rtc, (draco, spz), batch.as_ref())
}

/// An `.i3dm` or a `.cmpt` (its tiles decoded in turn and merged)
#[cfg(any(feature = "module", test))]
fn decode_instanced(
    bytes: &[u8],
    transform: &DMat4,
    y_up: bool,
    (draco, spz): (&[DracoGeometry], &[Inflated]),
) -> Result<Mesh, String> {
    if bytes.get(..4) == Some(b"i3dm") {
        return decode_i3dm(bytes, transform, y_up, (draco, spz));
    }

    let tiles = cmpt_tiles(bytes)?;

    if tiles
        .iter()
        .filter(|t| !draco_requests(t).unwrap_or_default().is_empty())
        .count()
        > 1
    {
        return Err("cmpt with Draco in more than one of its tiles: not read".into());
    }

    let meshes = tiles
        .iter()
        .map(|t| decode(t, transform, y_up, draco, spz))
        .collect::<Result<Vec<_>, _>>()?;

    merge(meshes)
}

/// The tiles of a Composite (`.cmpt`): after its 16-byte header, each tile whole (its own header's length)
#[cfg(any(feature = "module", test))]
fn cmpt_tiles(bytes: &[u8]) -> Result<Vec<&[u8]>, String> {
    let count = crate::bytes::u32_at(bytes, 12)?;
    let end = crate::bytes::u32_at(bytes, 8)?.min(bytes.len());
    let mut at = 16;
    let mut tiles = Vec::new();

    for _ in 0..count {
        let length = crate::bytes::u32_at(bytes, at + 8)?;
        let tile = crate::bytes::slice(bytes, at, length)
            .filter(|_| at + length <= end && length >= 12)
            .ok_or("truncated cmpt")?;

        tiles.push(tile);
        at += length;
    }

    Ok(tiles)
}

/// The meshes of a Composite's tiles as one, around the first's anchor: their primitives, images and points; the
/// features' properties kept when a single tile has some (they index each tile's own features)
#[cfg(any(feature = "module", test))]
fn merge(meshes: Vec<Mesh>) -> Result<Mesh, String> {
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

/// An `.i3dm`: its model decoded once, then its triangles repeated at each instance (`tile transform × instance ×
/// model`), each instance's vertices its feature
#[cfg(any(feature = "module", test))]
fn decode_i3dm(
    bytes: &[u8],
    transform: &DMat4,
    y_up: bool,
    requests: (&[DracoGeometry], &[Inflated]),
) -> Result<Mesh, String> {
    let instances = i3dm::parse(bytes)?;
    let model = decode_glb(
        instances.glb,
        &DMat4::IDENTITY,
        y_up,
        DVec3::ZERO,
        requests,
        instances.batch.as_ref(),
    )?;
    let to_world: Vec<DMat4> = instances.transforms.iter().map(|t| *transform * *t).collect();
    let world: Vec<Vec<DVec3>> = model
        .primitives
        .iter()
        .map(|p| {
            let local: Vec<DVec3> = p
                .positions
                .as_chunks::<3>()
                .0
                .iter()
                .map(|v| model.anchor + DVec3::new(f64::from(v[0]), f64::from(v[1]), f64::from(v[2])))
                .collect();

            to_world
                .iter()
                .flat_map(|m| local.iter().map(|&v| m.transform_point3(v)))
                .collect()
        })
        .collect();
    let all: Vec<DVec3> = world.iter().flatten().copied().collect();
    let anchor = center(&all).unwrap_or_else(|| transform.transform_point3(DVec3::ZERO));
    let primitives = model
        .primitives
        .iter()
        .zip(&world)
        .map(|(p, world)| {
            let vertices = p.positions.len() / 3;
            let indices: Vec<u32> = (0..to_world.len() as u32)
                .flat_map(|i| p.indices.iter().map(move |&v| v + i * vertices as u32))
                .collect();
            let uvs: Vec<f32> = (0..to_world.len()).flat_map(|_| p.uvs.iter().copied()).collect();
            let features: Vec<f32> = instances
                .features
                .iter()
                .flat_map(|&f| std::iter::repeat_n(f as f32, vertices))
                .collect();

            Primitive {
                positions: relative(world, anchor),
                uvs: uvs.into(),
                indices: indices.into(),
                image: p.image,
                color: p.color,
                features: Some(features.into()),
                skin: None,
                morph: None,
            }
        })
        .collect();

    Ok(Mesh {
        anchor,
        primitives,
        images: model.images,
        points: Vec::new(),
        splats: Vec::new(),
        properties: model.properties,
        rig: None,
    })
}

/// The glTF binary of a b3dm, an i3dm or a glb
fn glb_of(bytes: &[u8]) -> Result<&[u8], String> {
    #[cfg(any(feature = "module", test))]
    if bytes.get(..4) == Some(b"i3dm") {
        return Ok(i3dm::parse(bytes)?.glb);
    }

    Ok(split(bytes)?.0)
}

/// Whether a tile is a Point Cloud (`.pnts`), by its magic
fn is_pnts(bytes: &[u8]) -> bool {
    bytes.get(..4) == Some(b"pnts")
}

/// glTF y-up to 3D Tiles z-up (+90° about x) when `y_up`, else the identity
fn y_up_rotation(y_up: bool) -> DMat4 {
    if y_up {
        DMat4::from_rotation_x(std::f64::consts::FRAC_PI_2)
    } else {
        DMat4::IDENTITY
    }
}

/// Splats a piece of a SOG file (`decode_sog`): 32 MB of each of its GPU buffers
#[cfg(feature = "sog")]
const SOG_PIECE: usize = 1 << 20;

/// A SOG file's splats as a tile's content (`addSplats`): its scene's axes as a glTF's, y up unless `y_up` is false
#[cfg(feature = "sog")]
fn decode_sog(bytes: &[u8], transform: &DMat4, y_up: bool) -> Result<Mesh, String> {
    let axis = y_up_rotation(y_up);
    let stored = sog::decode(bytes)?;
    // The scene's own box, its far splats (a capture's background, kilometres away) apart: in the same piece as the
    // scene's, they would spread its sort's bins over kilometres
    let core = sog::core(&stored.centers);
    let (all, world) = stored.to_world(&(*transform * axis));
    let (near, far): (Vec<usize>, Vec<usize>) = (0..all.colors.len()).partition(|&i| core[i]);
    // Anchored at the scene's middle, not at the background's: the tile is placed about its anchor
    let middle: Vec<DVec3> = near.iter().map(|&i| world[i]).collect();
    let anchor = center(&middle)
        .or_else(|| center(&world))
        .unwrap_or_else(|| transform.transform_point3(DVec3::ZERO));
    let positions = relative(&world, anchor);
    // In pieces of consecutive splats, neighbours in space (SOG orders them along a space-filling curve): each sorted
    // on its own and drawn back to front with the others, its buffers within what every GPU holds
    let splats = near
        .chunks(SOG_PIECE)
        .chain(far.chunks(SOG_PIECE))
        .map(|piece| Splats {
            positions: piece
                .iter()
                .flat_map(|&i| [positions[i * 3], positions[i * 3 + 1], positions[i * 3 + 2]])
                .collect(),
            covariances: piece.iter().map(|&i| all.covariances[i]).collect(),
            colors: piece.iter().map(|&i| all.colors[i]).collect(),
        })
        .collect();

    Ok(Mesh {
        anchor,
        primitives: Vec::new(),
        images: Vec::new(),
        points: Vec::new(),
        splats,
        properties: None,
        rig: None,
    })
}

/// The corners of the bounds of positions, None if there is none (or one is not finite)
fn bounds(positions: &[DVec3]) -> Option<[DVec3; 2]> {
    let (mut min, mut max) = (DVec3::INFINITY, DVec3::NEG_INFINITY);

    for p in positions {
        min = min.min(*p);
        max = max.max(*p);
    }

    (min.is_finite() && max.is_finite()).then_some([min, max])
}

/// The center of the bounds of positions, None if there is none (or one is not finite)
fn center(positions: &[DVec3]) -> Option<DVec3> {
    bounds(positions).map(|[min, max]| (min + max) / 2.0)
}

/// Positions relative to an anchor, in f32
fn relative(positions: &[DVec3], anchor: DVec3) -> Vec<f32> {
    positions
        .iter()
        .flat_map(|p| (*p - anchor).as_vec3().to_array())
        .collect()
}

/// The Draco-compressed primitives of a tile, to decode before `decode` (empty when there are none)
///
/// # Errors
///
/// Errors on a malformed container (as for `decode`), or on a Draco extension without its `bufferView` or
/// its `POSITION` attribute, or whose view is out of the buffer
pub fn draco_requests(bytes: &[u8]) -> Result<Vec<DracoRequest>, String> {
    if is_pnts(bytes) {
        return Ok(pnts::draco_request(bytes)?.into_iter().collect());
    }

    #[cfg(any(feature = "module", test))]
    if bytes.get(..4) == Some(b"cmpt") {
        return Ok(cmpt_tiles(bytes)?
            .into_iter()
            .map(draco_requests)
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .flatten()
            .collect());
    }

    let glb = glb_of(bytes)?;
    let (json, bin) = parse_glb(glb)?;
    let gltf = Gltf::new(&json, bin, &[], &[]);
    let mut out = Vec::new();

    for (mesh_index, mesh) in json["meshes"].as_array().into_iter().flatten().enumerate() {
        for (primitive_index, primitive) in mesh["primitives"].as_array().into_iter().flatten().enumerate() {
            let ext = &primitive["extensions"][DRACO];

            if !ext.is_object() {
                continue;
            }

            let view = index(&ext["bufferView"]).ok_or("Draco extension without bufferView")?;
            let attribute = |name: &str| ext["attributes"][name].as_u64().and_then(|v| u32::try_from(v).ok());
            let points = primitive["mode"].as_u64() == Some(0);

            out.push(DracoRequest {
                mesh: mesh_index,
                primitive: primitive_index,
                data: gltf.view(view)?.to_vec(),
                position: attribute("POSITION").ok_or("Draco without POSITION")?,
                uv: if points {
                    None
                } else {
                    attribute(&format!("TEXCOORD_{}", uv_set(&json, primitive)))
                },
                color: attribute("COLOR_0").filter(|_| points),
                normal: attribute("NORMAL").filter(|_| points),
                points,
            });
        }
    }

    Ok(out)
}

/// The SPZ streams of a tile's splats (`KHR_gaussian_splatting_compression_spz_2`), gzip-compressed: to inflate
/// before `decode` (empty when there are none)
///
/// # Errors
///
/// Errors on a malformed container (as for `decode`), or on a stream whose view is out of the buffer
pub fn spz_requests(bytes: &[u8]) -> Result<Vec<Inflated>, String> {
    if is_pnts(bytes) {
        return Ok(Vec::new());
    }

    #[cfg(any(feature = "module", test))]
    if bytes.get(..4) == Some(b"cmpt") {
        return Ok(cmpt_tiles(bytes)?
            .into_iter()
            .map(spz_requests)
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .flatten()
            .collect());
    }

    let glb = glb_of(bytes)?;
    let (json, bin) = parse_glb(glb)?;
    let gltf = Gltf::new(&json, bin, &[], &[]);
    let mut out: Vec<Inflated> = Vec::new();

    for mesh in json["meshes"].as_array().into_iter().flatten() {
        for primitive in mesh["primitives"].as_array().into_iter().flatten() {
            // Each view once, however many primitives share it
            if let Some(view) = splats::spz_view(primitive).filter(|&v| out.iter().all(|i| i.view != v)) {
                out.push(Inflated {
                    view,
                    bytes: gltf.view(view)?.to_vec(),
                });
            }
        }
    }

    Ok(out)
}
