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
//! `container` opens the b3dm container, `pnts` reads the point clouds of 3D Tiles 1.0, `i3dm` the instanced models,
//! `sog` the splats of a SOG file, `metadata` the properties of the features; the glTF itself (its scene, accessors,
//! meshopt, Draco, splats and animations) is read by `isard_graphic_engine::formats::gltf`, given the tile's root
//! matrix.

#![forbid(unsafe_code)]

mod container;
#[cfg(any(feature = "instanced", test))]
mod i3dm;
mod metadata;
mod pnts;
#[cfg(feature = "sog")]
mod sog;
mod table;

/// A SOG file's splats as stored, in its scene's axes (`bun run splats:tiles`)
#[cfg(feature = "sog")]
pub use sog::{core as splats_core, decode as read_sog};

pub use metadata::{Properties, Property};

use container::split;
use glam::{DMat4, DVec3};
use isard_graphic_engine::formats::draco;
use isard_graphic_engine::formats::gltf::{
    self, Gltf, Inflated, Points, Primitive, Splats, animation::Rig, center, parse_glb, relative,
};
pub use pnts::oct_decode;
use std::rc::Rc;

/// A decoded tile: its triangle primitives, its points, its splats, their images (as `gltf::Mesh`) and its features'
/// properties, all relative to one ECEF anchor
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
    draco: &[draco::Geometry],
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
        #[cfg(any(feature = "instanced", test))]
        return decode_instanced(bytes, transform, y_up, (draco, spz));
        #[cfg(not(any(feature = "instanced", test)))]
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
#[cfg(any(feature = "instanced", test))]
fn decode_instanced(
    bytes: &[u8],
    transform: &DMat4,
    y_up: bool,
    (draco, spz): (&[draco::Geometry], &[Inflated]),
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
#[cfg(any(feature = "instanced", test))]
fn cmpt_tiles(bytes: &[u8]) -> Result<Vec<&[u8]>, String> {
    let count = isard_graphic_engine::formats::bytes::u32_at(bytes, 12)?;
    let end = isard_graphic_engine::formats::bytes::u32_at(bytes, 8)?.min(bytes.len());
    let mut at = 16;
    let mut tiles = Vec::new();

    for _ in 0..count {
        let length = isard_graphic_engine::formats::bytes::u32_at(bytes, at + 8)?;
        let tile = isard_graphic_engine::formats::bytes::slice(bytes, at, length)
            .filter(|_| at + length <= end && length >= 12)
            .ok_or("truncated cmpt")?;

        tiles.push(tile);
        at += length;
    }

    Ok(tiles)
}

/// The meshes of a Composite's tiles as one, around the first's anchor: their primitives, images and points; the
/// features' properties kept when a single tile has some (they index each tile's own features)
#[cfg(any(feature = "instanced", test))]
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
#[cfg(any(feature = "instanced", test))]
fn decode_i3dm(
    bytes: &[u8],
    transform: &DMat4,
    y_up: bool,
    requests: (&[draco::Geometry], &[Inflated]),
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
    #[cfg(any(feature = "instanced", test))]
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

/// The Draco-compressed primitives of a tile, to decode before `decode` (empty when there are none)
///
/// # Errors
///
/// Errors on a malformed container (as for `decode`), or on a Draco extension without its `bufferView` or
/// its `POSITION` attribute, or whose view is out of the buffer
pub fn draco_requests(bytes: &[u8]) -> Result<Vec<draco::Request>, String> {
    if is_pnts(bytes) {
        return Ok(pnts::draco_request(bytes)?.into_iter().collect());
    }

    #[cfg(any(feature = "instanced", test))]
    if bytes.get(..4) == Some(b"cmpt") {
        return Ok(cmpt_tiles(bytes)?
            .into_iter()
            .map(draco_requests)
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .flatten()
            .collect());
    }

    let (json, bin) = parse_glb(glb_of(bytes)?)?;

    Gltf::new(&json, bin, &[], &[]).draco_requests()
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

    #[cfg(any(feature = "instanced", test))]
    if bytes.get(..4) == Some(b"cmpt") {
        return Ok(cmpt_tiles(bytes)?
            .into_iter()
            .map(spz_requests)
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .flatten()
            .collect());
    }

    let (json, bin) = parse_glb(glb_of(bytes)?)?;

    Gltf::new(&json, bin, &[], &[]).spz_requests()
}

/// A glTF binary as a tile's content: its scene walked through `transform` · `rtc` (and the glTF's own `CESIUM_RTC`) ·
/// the y-up to z-up rotation (`y_up`), to ECEF; `draco`, `spz`: the Draco primitives decoded and the SPZ streams inflated
/// by the caller; `batch`: the b3dm's batch table and its length, for the features' properties without a property table
fn decode_glb(
    bytes: &[u8],
    transform: &DMat4,
    y_up: bool,
    rtc: DVec3,
    (draco, spz): (&[draco::Geometry], &[Inflated]),
    batch: Option<&(serde_json::Value, usize)>,
) -> Result<Mesh, String> {
    let (json, bin) = parse_glb(bytes)?;
    let gltf = Gltf::new(&json, bin, draco, spz);
    let root = *transform * DMat4::from_translation(rtc + gltf.cesium_rtc()) * y_up_rotation(y_up);
    let mesh = gltf.mesh(&root)?;
    let properties = feature_properties(&gltf, batch)?;

    Ok(Mesh {
        anchor: mesh.anchor,
        primitives: mesh.primitives,
        images: mesh.images,
        points: mesh.points,
        splats: mesh.splats,
        properties,
        rig: mesh.rig,
    })
}

/// The properties of the features: the property table of the first primitive with one (3D Tiles 1.1), else the
/// b3dm's batch table, None without either
fn feature_properties(gltf: &Gltf, batch: Option<&(serde_json::Value, usize)>) -> Result<Option<Properties>, String> {
    let table = gltf.json["meshes"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|m| m["primitives"].as_array().into_iter().flatten())
        .find_map(|p| gltf::index(&p["extensions"]["EXT_mesh_features"]["featureIds"][0]["propertyTable"]));

    match table {
        Some(table) => metadata::property_table(gltf, table),
        None => Ok(batch.and_then(|(table, count)| metadata::batch_table(table, *count))),
    }
}

/// A tile decoded entirely here, as the page's decoding workers decode it: its Draco geometry by `draco::decode`, its
/// SPZ streams inflated (gzip), then `decode`
///
/// # Errors
///
/// As `decode`, and a Draco or SPZ stream that cannot be decoded
#[cfg(feature = "native")]
pub fn decode_here(bytes: &[u8], transform: &DMat4, y_up: bool) -> Result<Mesh, String> {
    let geometry = draco_requests(bytes)?
        .iter()
        .map(draco::decode)
        .collect::<Result<Vec<_>, _>>()?;
    let spz = spz_requests(bytes)?
        .into_iter()
        .map(|stream| {
            let mut bytes = Vec::new();

            std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(stream.bytes.as_slice()), &mut bytes)
                .map_err(|e| format!("SPZ: {e}"))?;

            Ok(Inflated {
                view: stream.view,
                bytes,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;

    decode(bytes, transform, y_up, &geometry, &spz)
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_geodesy::body as geodesy;
    use isard_graphic_engine::formats::gltf::{BIN_CHUNK, JSON_CHUNK};
    use serde_json::{Value, json};

    /// A tile of the Lille photomesh (Métropole Européenne de Lille, 2020, 5 cm)
    const LILLE: &[u8] = include_bytes!("../data/lille_L11_00.b3dm");

    /// The instanced and composite test tiles of `CesiumJS` (Apache-2.0): 25 instances of a box each
    const INSTANCED: &[u8] = include_bytes!("../data/instancedWithBatchTable.i3dm");
    const ORIENTED: &[u8] = include_bytes!("../data/instancedOrientation.i3dm");
    const QUANTIZED: &[u8] = include_bytes!("../data/instancedQuantized.i3dm");
    const SCALED: &[u8] = include_bytes!("../data/instancedScaleNonUniform.i3dm");
    const COMPOSITE: &[u8] = include_bytes!("../data/composite.cmpt");
    const NESTED: &[u8] = include_bytes!("../data/compositeOfComposite.cmpt");
    const BY_URL: &[u8] = include_bytes!("../data/compositeOfInstanced.cmpt");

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

        let (bytes, mime) = &mesh.images[p.image.unwrap()];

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
            (
                "noq",
                &include_bytes!("../../../../crates/technique/graphic-engine/data/lille_noq.glb")[..],
                0.01,
            ),
            (
                "q",
                &include_bytes!("../../../../crates/technique/graphic-engine/data/lille_q.glb")[..],
                0.6,
            ),
            (
                "vpf",
                &include_bytes!("../../../../crates/technique/graphic-engine/data/lille_vpf.glb")[..],
                0.6,
            ),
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
        let bytes = include_bytes!("../../../../crates/technique/graphic-engine/data/lille_draco.glb");
        let requests = draco_requests(bytes).unwrap();

        assert_eq!(requests.len(), 1);

        let r = &requests[0];

        assert_eq!((r.mesh, r.primitive, r.position, r.uv), (0, 0, 0, Some(1)));
        assert!(r.data.len() > 100);
        // Without the decoded geometry, the tile cannot be built
        assert!(decode(bytes, &DMat4::IDENTITY, true, &[], &[]).is_err());

        // With it (here a single triangle standing in for the Draco output), the usual path applies
        let geometry = draco::Geometry {
            mesh: 0,
            primitive: 0,
            positions: vec![0.0, 0.0, 0.0, 10.0, 0.0, 0.0, 0.0, 10.0, 0.0],
            uvs: vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0],
            indices: vec![0, 1, 2],
            ..draco::Geometry::default()
        };
        let mesh = decode(bytes, &DMat4::IDENTITY, true, &[geometry], &[]).unwrap();

        assert_eq!(*mesh.primitives[0].indices, [0, 1, 2]);
        assert!(mesh.primitives[0].image.is_some());
    }

    /// The tile with a KTX2 texture (`KHR_texture_basisu`): the KTX2 image is the one handed over
    #[test]
    fn basisu_textures_prefer_the_ktx2_image() {
        let mesh = decode(
            include_bytes!("../data/lille_ktx2.glb"),
            &DMat4::IDENTITY,
            true,
            &[],
            &[],
        )
        .unwrap();
        let (bytes, mime) = &mesh.images[mesh.primitives[0].image.unwrap()];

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
            let draco: Vec<draco::Geometry> = requests
                .iter()
                .map(|r| draco::Geometry {
                    mesh: r.mesh,
                    primitive: r.primitive,
                    positions: vec![0.0; 9],
                    uvs: vec![0.0; 4],
                    indices: vec![0, 1, 5],
                    ..draco::Geometry::default()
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
            include_bytes!("../../../../crates/technique/graphic-engine/data/helix_points_meshopt.glb"),
            include_bytes!("../../../../crates/technique/graphic-engine/data/lille_noq.glb"),
            include_bytes!("../../../../crates/technique/graphic-engine/data/lille_q.glb"),
            include_bytes!("../../../../crates/technique/graphic-engine/data/lille_vpf.glb"),
            include_bytes!("../../../../crates/technique/graphic-engine/data/lille_draco.glb"),
            include_bytes!("../data/lille_ktx2.glb"),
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

    /// The Lille tile compressed by gltf-pipeline, its Draco decoded here: as many triangles as the original, its
    /// texture coordinates kept, its extent within Draco's quantization of the original's
    #[test]
    #[cfg(feature = "native")]
    fn a_draco_tile_decodes_like_the_original() {
        let original = decode(LILLE, &DMat4::IDENTITY, true, &[], &[]).unwrap();
        // The glb was extracted from the b3dm without its RTC_CENTER: given back as the tile transform
        let rtc = DMat4::from_translation(DVec3::new(
            4_056_896.270_481_2,
            202_047.449_822_138,
            4_900_910.163_547_64,
        ));
        let mesh = decode_here(
            include_bytes!("../../../../crates/technique/graphic-engine/data/lille_draco.glb"),
            &rtc,
            true,
        )
        .unwrap();
        let (p, o) = (&mesh.primitives[0], &original.primitives[0]);

        assert_eq!(p.indices.len(), o.indices.len());
        assert!(p.image.is_some());

        let bounds = |positions: &[f32], shift: DVec3| {
            positions
                .as_chunks::<3>()
                .0
                .iter()
                .fold((DVec3::splat(f64::MAX), DVec3::splat(f64::MIN)), |(lo, hi), p| {
                    let v = DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2])) + shift;

                    (lo.min(v), hi.max(v))
                })
        };
        let (a, b) = (
            bounds(&p.positions, mesh.anchor - original.anchor),
            bounds(&o.positions, DVec3::ZERO),
        );

        // gltf-pipeline's 14-bit quantization of a tile 8 km across: a step of about half a metre
        let step = (b.1 - b.0).max_element() / f64::from(1 << 14);

        assert!(
            (a.0 - b.0).abs().max_element() < 2.5 * step && (a.1 - b.1).abs().max_element() < 2.5 * step,
            "{a:?} vs {b:?}"
        );
    }

    /// The Draco point cloud of the 3D Tiles samples, decoded here: its 1000 points, their colors and normals
    #[test]
    #[cfg(feature = "draco")]
    fn a_draco_point_cloud_decodes() {
        let bytes = include_bytes!("../data/pointCloudDraco.pnts");
        let geometry = draco::decode(&draco_requests(bytes).unwrap()[0]).unwrap();

        assert_eq!(geometry.positions.len(), 3000);
        assert_eq!(geometry.colors.len(), 3000);
        assert_eq!(geometry.normals.len(), 3000);

        let mesh = decode(bytes, &DMat4::IDENTITY, true, &[geometry], &[]).unwrap();

        assert_eq!(mesh.points[0].normals.len(), 1000);
    }
}
