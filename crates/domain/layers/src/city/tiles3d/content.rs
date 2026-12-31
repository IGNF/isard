//! Decoding of 3D Tiles content: Batched 3D Model (`.b3dm`, 3D Tiles 1.0), Instanced 3D Model (`.i3dm`), Point Cloud
//! (`.pnts`), Composite (`.cmpt`, its tiles merged) and binary glTF (`.glb`, 3D Tiles 1.1, its triangles and points),
//! into meshes and points ready for the GPU. Pure Rust, no I/O: images stay encoded, the browser decodes them.
//!
//! Positions go through the glTF node transforms, the y-up to z-up rotation, `RTC_CENTER` and the tile transform, to
//! ECEF; they are stored in f32 relative to an anchor (the tile's center), exact to the millimetre over tens of
//! kilometres.
//!
//! Content comes from the network: every size and offset is checked (overflow included) before it is used or
//! allocated, so a malformed tile is an error, never a panic.
//!
//! `b3dm` opens the b3dm container, `table` reads the feature tables of 3D Tiles 1.0, `pnts` their point clouds, `i3dm`
//! the instanced models, `cmpt` the composites; `super::metadata` the properties of the features; the glTF itself (its
//! scene, accessors, meshopt, Draco, splats and animations) is read by `isard_graphic_engine::formats::gltf`, given the
//! tile's root matrix, and a SOG file by `isard_graphic_engine::formats::sog` (feature `sog`).

mod b3dm;
#[cfg(any(feature = "instanced", test))]
mod cmpt;
#[cfg(any(feature = "instanced", test))]
mod i3dm;
mod pnts;
mod table;

use super::metadata::{self, Properties};
use b3dm::split;
use glam::{DMat4, DVec3};
use isard_graphic_engine::formats::draco;
use isard_graphic_engine::formats::gltf::{
    Gltf, Inflated, Points, Primitive, Splats, animation::Rig, center, parse_glb, relative,
};
#[cfg(feature = "sog")]
use isard_graphic_engine::formats::sog;
#[cfg(any(feature = "instanced", test))]
use isard_rhi::memory::MAX_BUFFER_BYTES;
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
/// Errors on a malformed tile: a JSON document or a format not read, a truncated or bad header, feature table or glTF
/// chunk, a glTF that does not decode (an unsupported required extension, bad accessors or views, Draco geometry
/// missing from `draco`…); the error says which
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

    #[cfg(any(feature = "instanced", test))]
    if bytes.get(..4) == Some(b"i3dm") {
        return decode_i3dm(bytes, transform, y_up, (draco, spz));
    }
    #[cfg(any(feature = "instanced", test))]
    if cmpt::is_cmpt(bytes) {
        return decode_cmpt(bytes, transform, y_up, (draco, spz));
    }
    // The decoding workers read them; the engine of the web page does not
    #[cfg(not(any(feature = "instanced", test)))]
    if matches!(bytes.get(..4), Some(b"i3dm" | b"cmpt")) {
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

/// A `.cmpt`: its tiles decoded in turn and merged (`cmpt::merge`). Each takes its own Draco geometry and SPZ streams:
/// they come in the order of `draco_requests` and `spz_requests`, one tile's after the other's
#[cfg(any(feature = "instanced", test))]
fn decode_cmpt(
    bytes: &[u8],
    transform: &DMat4,
    y_up: bool,
    (mut draco, mut spz): (&[draco::Geometry], &[Inflated]),
) -> Result<Mesh, String> {
    let mut meshes = Vec::new();

    for tile in cmpt::tiles(bytes)? {
        let (own_draco, own_spz);

        (own_draco, draco) = split_own(draco, || Ok(draco_requests(tile)?.len()))?;
        (own_spz, spz) = split_own(spz, || Ok(spz_requests(tile)?.len()))?;
        meshes.push(decode(tile, transform, y_up, own_draco, own_spz)?);
    }

    cmpt::merge(meshes)
}

/// The first `count()` of `given`, a tile's own, and the others; `count` not asked where nothing is given
#[cfg(any(feature = "instanced", test))]
fn split_own<T>(given: &[T], count: impl Fn() -> Result<usize, String>) -> Result<(&[T], &[T]), String> {
    if given.is_empty() {
        return Ok((&[], &[]));
    }

    given
        .split_at_checked(count()?)
        .ok_or_else(|| "cmpt: fewer decoded than its tiles asked for".into())
}

/// An `.i3dm`: its model decoded once, then its triangles repeated at each instance (`tile transform × instance ×
/// model`), each instance's vertices its feature. Refused before anything is repeated when its vertices, or its indices,
/// would take more than a GPU's buffer holds (`MAX_BUFFER_BYTES`): a few megabytes of instances may ask for gigabytes.
/// The model's points and splats are not drawn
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
    let count = instances.transforms.len();
    let vertices: usize = model
        .primitives
        .iter()
        .map(|p| size_of_val(p.positions.as_slice()) + size_of_val(&*p.uvs))
        .sum();
    let indices: usize = model.primitives.iter().map(|p| size_of_val(&*p.indices)).sum();

    if count.saturating_mul(vertices.max(indices)) > MAX_BUFFER_BYTES {
        return Err(format!(
            "i3dm too large: {count} instances of a model of {vertices} bytes of vertices and {indices} of indices, \
             {MAX_BUFFER_BYTES} bytes of either in all at most"
        ));
    }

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
                wrap: p.wrap,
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
    if cmpt::is_cmpt(bytes) {
        return Ok(cmpt::tiles(bytes)?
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
    if cmpt::is_cmpt(bytes) {
        return Ok(cmpt::tiles(bytes)?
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

/// The properties of the features: the property tables its primitives name (3D Tiles 1.1), one after the other as
/// their features are numbered (`Gltf::property_tables`), else the b3dm's batch table, None without either
fn feature_properties(gltf: &Gltf, batch: Option<&(serde_json::Value, usize)>) -> Result<Option<Properties>, String> {
    let tables = gltf.property_tables();

    if tables.is_empty() {
        return Ok(batch.and_then(|(table, count)| metadata::batch_table(table, *count)));
    }

    let tables = tables
        .iter()
        .map(|&(table, count)| Ok((metadata::property_table(gltf, table)?, count)))
        .collect::<Result<_, String>>()?;

    Ok(Properties::joined(tables))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use isard_data::features::PropertyValue;
    use isard_geodesy::body as geodesy;
    use isard_graphic_engine::formats::gltf::{BIN_CHUNK, JSON_CHUNK};
    use serde_json::{Value, json};

    /// A tile of the Lille photomesh (Métropole Européenne de Lille, 2020, 5 cm)
    const LILLE: &[u8] = include_bytes!("../../../data/tiles3d/lille_L11_00.b3dm");

    /// The instanced and composite test tiles of `CesiumJS` (Apache-2.0): 25 instances of a box each
    const INSTANCED: &[u8] = include_bytes!("../../../data/tiles3d/instancedWithBatchTable.i3dm");
    const ORIENTED: &[u8] = include_bytes!("../../../data/tiles3d/instancedOrientation.i3dm");
    const QUANTIZED: &[u8] = include_bytes!("../../../data/tiles3d/instancedQuantized.i3dm");
    const SCALED: &[u8] = include_bytes!("../../../data/tiles3d/instancedScaleNonUniform.i3dm");
    const COMPOSITE: &[u8] = include_bytes!("../../../data/tiles3d/composite.cmpt");
    const NESTED: &[u8] = include_bytes!("../../../data/tiles3d/compositeOfComposite.cmpt");
    const BY_URL: &[u8] = include_bytes!("../../../data/tiles3d/compositeOfInstanced.cmpt");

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
    }

    /// The first instance's first corner, ECEF: the box's own first vertex is (10, -10, -10) in glTF's axes (y up), so
    /// (10, 10, -10) once z is up, 24 vertices a box
    fn first_corner(tile: &[u8]) -> DVec3 {
        let mesh = decode(tile, &DMat4::IDENTITY, true, &[], &[]).unwrap();
        let positions = &mesh.primitives[0].positions;

        assert_eq!(positions.len(), 25 * 24 * 3);

        mesh.anchor + DVec3::from(std::array::from_fn(|k| f64::from(positions[k])))
    }

    #[test]
    fn an_instance_is_turned_by_its_normals() {
        // Read in the file's feature table: the first POSITION, NORMAL_UP and NORMAL_RIGHT
        let place = DVec3::new(1_214_949.125, -4_736_386.5, 4_081_547.25);
        let up = DVec3::new(0.508_650_005, 0.549_458_802, 0.662_850_082);
        let right = DVec3::new(0.338_429_153, 0.580_315_351, -0.740_742_743);
        // 3D Tiles 1.0, Instanced 3D Model, "Rotation": x goes to the right, y up, z to their cross product
        let forward = DVec3::new(
            right.y * up.z - right.z * up.y,
            right.z * up.x - right.x * up.z,
            right.x * up.y - right.y * up.x,
        );
        let expected = place + right * 10.0 + up * 10.0 - forward * 10.0;
        let corner = first_corner(ORIENTED);

        assert!((corner - expected).length() < 1e-3, "{corner} {expected}");
    }

    /// East, north and up at a place on WGS 84, from its geodetic latitude and longitude (Bowring's formula)
    fn east_north_up([x, y, z]: [f64; 3]) -> [DVec3; 3] {
        let (a, f) = (6_378_137.0_f64, 1.0 / 298.257_223_563);
        let b = a * (1.0 - f);
        let (e2, second_e2) = (1.0 - (b / a).powi(2), (a / b).powi(2) - 1.0);
        let p = x.hypot(y);
        let reduced = (z * a).atan2(p * b);
        let latitude = (z + second_e2 * b * reduced.sin().powi(3)).atan2(p - e2 * a * reduced.cos().powi(3));
        let ((sin, cos), (sin_lon, cos_lon)) = (latitude.sin_cos(), y.atan2(x).sin_cos());

        [
            DVec3::new(-sin_lon, cos_lon, 0.0),
            DVec3::new(-sin * cos_lon, -sin * sin_lon, cos),
            DVec3::new(cos * cos_lon, cos * sin_lon, sin),
        ]
    }

    #[test]
    fn an_instance_is_scaled_along_its_own_axes() {
        // The first POSITION and SCALE_NON_UNIFORM of the file, EAST_NORTH_UP true
        let place = [1_214_949.125, -4_736_386.5, 4_081_547.25];
        let [east, north, up] = east_north_up(place);
        let expected =
            DVec3::from(place) + east * 10.0 * 1.048_813_462 + north * 10.0 * 1.092_844_605 - up * 10.0 * 1.215_189_338;
        let corner = first_corner(SCALED);

        assert!((corner - expected).length() < 1e-3, "{corner} {expected}");
    }

    #[test]
    fn an_instance_is_placed_in_its_quantized_volume() {
        // The first POSITION_QUANTIZED is (11566, 9917, 12698), of 65535 across a volume of 200 m
        let at = |offset: f64, quantized: f64| offset + quantized / 65_535.0 * 200.0;
        let place = [
            at(1_214_913.834_049_004_6, 11_566.0),
            at(-4_736_416.758_977_42, 9_917.0),
            at(4_081_508.438_040_753_4, 12_698.0),
        ];
        let [east, north, up] = east_north_up(place);
        let expected = DVec3::from(place) + (east + north - up) * 10.0;
        let corner = first_corner(QUANTIZED);

        assert!((corner - expected).length() < 1e-3, "{corner} {expected}");
    }

    #[test]
    fn decodes_composite_tiles() {
        let mesh = decode(COMPOSITE, &DMat4::IDENTITY, true, &[], &[]).unwrap();
        // A b3dm of 360 indices (its glTF's accessor) and an i3dm of 25 boxes of 36: a primitive each
        let triangles: Vec<usize> = mesh.primitives.iter().map(|p| p.indices.len() / 3).collect();

        assert_eq!(triangles, [120, 25 * 12]);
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

    #[test]
    fn rejects_garbage() {
        assert!(decode(b"nope", &DMat4::IDENTITY, true, &[], &[]).is_err());
        assert!(decode(&LILLE[..40], &DMat4::IDENTITY, true, &[], &[]).is_err());
    }

    /// A glTF binary from its JSON and binary chunk
    pub(crate) fn glb(json: &Value, bin: &[u8]) -> Vec<u8> {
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
    pub(crate) fn f32s(values: &[f32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    /// A Composite of `tiles`
    fn cmpt(tiles: &[&[u8]]) -> Vec<u8> {
        let length = 16 + tiles.iter().map(|tile| tile.len()).sum::<usize>();
        let mut out = b"cmpt".to_vec();

        for v in [1, length, tiles.len()] {
            out.extend((v as u32).to_le_bytes());
        }
        out.extend(tiles.concat());

        out
    }

    /// A triangle of three features, its buildings', without properties
    fn triangle_of_features() -> Vec<u8> {
        let mut bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);

        bin.extend(f32s(&[0.0, 1.0, 2.0]));
        glb(
            &json!({
                "asset": {"version": "2.0"},
                "buffers": [{"byteLength": bin.len()}],
                "bufferViews": [
                    {"buffer": 0, "byteOffset": 0, "byteLength": 36},
                    {"buffer": 0, "byteOffset": 36, "byteLength": 12}
                ],
                "accessors": [
                    {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
                    {"bufferView": 1, "componentType": 5126, "count": 3, "type": "SCALAR"}
                ],
                "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "_BATCHID": 1}}]}],
                "nodes": [{"mesh": 0}]
            }),
            &bin,
        )
    }

    #[test]
    fn the_features_of_a_composite_keep_their_own_properties() {
        let alone = decode(INSTANCED, &DMat4::IDENTITY, true, &[], &[]).unwrap();
        let own = alone.properties.unwrap();
        let bytes = cmpt(&[INSTANCED, &triangle_of_features(), INSTANCED]);
        let mesh = decode(&bytes, &DMat4::IDENTITY, true, &[], &[]).unwrap();
        let properties = mesh.properties.unwrap();
        let features = |k: usize| mesh.primitives[k].features.as_deref().unwrap();
        let last = mesh.primitives.len() - 1;

        assert_eq!(properties.names, own.names);
        // 25 trees, the triangle's 3 features without properties, then 25 other trees
        assert_eq!(properties.features.len(), 25 + 3 + 25);
        assert_eq!(properties.features[..25], own.features);
        assert!(
            properties.features[25..28]
                .iter()
                .flatten()
                .all(|v| *v == PropertyValue::Null)
        );
        assert_eq!(properties.features[28..], own.features);
        assert_eq!(features(0)[0], 0.0);
        assert!(
            mesh.primitives
                .iter()
                .any(|p| p.features.as_deref() == Some(&[25.0, 26.0, 27.0]))
        );
        assert_eq!((features(last)[0], *features(last).last().unwrap()), (28.0, 52.0));
    }

    #[test]
    fn a_composite_s_tiles_take_their_own_splats() {
        let splats = |x: f64| {
            glb(
                &json!({
                    "asset": {"version": "2.0"},
                    "buffers": [{"byteLength": 4}],
                    "bufferViews": [{"buffer": 0, "byteLength": 4}],
                    "meshes": [{"primitives": [{
                        "mode": 0,
                        "attributes": {},
                        "extensions": {"KHR_gaussian_splatting": {
                            "extensions": {"KHR_gaussian_splatting_compression_spz_2": {"bufferView": 0}}
                        }}
                    }]}],
                    "nodes": [{"mesh": 0, "translation": [x, 0.0, 0.0]}]
                }),
                &[0; 4],
            )
        };
        let bytes = cmpt(&[&splats(10.0), &splats(20.0)]);

        assert_eq!(spz_requests(&bytes).unwrap().len(), 2);

        // The second stream's two splats moved a metre up, to tell them from the first's
        let mut other = spz_stream();

        other[16 + 6..16 + 9].copy_from_slice(&4096i32.to_le_bytes()[..3]);

        let inflated = [spz_stream(), other].map(|bytes| Inflated { view: 0, bytes });
        let mesh = decode(&bytes, &DMat4::IDENTITY, false, &[], &inflated).unwrap();
        let first =
            |tile: usize| mesh.anchor + DVec3::from(std::array::from_fn(|k| f64::from(mesh.splats[tile].positions[k])));

        assert_eq!(mesh.splats.len(), 2);
        assert!((first(0) - DVec3::new(11.0, 0.0, 0.0)).length() < 1e-3, "{}", first(0));
        assert!((first(1) - DVec3::new(21.0, 0.0, 1.0)).length() < 1e-3, "{}", first(1));
    }

    #[test]
    fn composites_nested_too_deep_are_an_error() {
        let nested = |levels: usize| {
            let triangle = triangle_of_features();

            // Written from the innermost out
            (0..levels).fold(triangle, |inner, _| cmpt(&[&inner]))
        };

        assert!(decode(&nested(8), &DMat4::IDENTITY, true, &[], &[]).is_ok());

        let error = decode(&nested(9), &DMat4::IDENTITY, true, &[], &[]).err().unwrap();

        assert!(error.contains("one inside the other"), "{error}");
        assert!(draco_requests(&nested(2000)).is_err());
        assert!(spz_requests(&nested(2000)).is_err());
    }

    #[test]
    fn instances_of_too_many_vertices_are_refused_before_they_are_made() {
        // The box of 24 vertices of `INSTANCED`, 20 bytes each, at a million instances: 480 MB of vertices
        let model = i3dm::parse(INSTANCED).unwrap().glb;
        let count = 1_000_000;
        let mut table = format!(r#"{{"INSTANCES_LENGTH":{count},"POSITION":{{"byteOffset":0}}}}"#).into_bytes();

        while !table.len().is_multiple_of(8) {
            table.push(b' ');
        }

        let positions = vec![0u8; count * 12];
        let mut bytes = b"i3dm".to_vec();

        for v in [
            1,
            32 + table.len() + positions.len() + model.len(),
            table.len(),
            positions.len(),
            0,
            0,
            1,
        ] {
            bytes.extend((v as u32).to_le_bytes());
        }
        bytes.extend(table);
        bytes.extend(positions);
        bytes.extend(model);

        let error = decode(&bytes, &DMat4::IDENTITY, true, &[], &[]).err().unwrap();

        assert!(error.contains("too large"), "{error}");
    }

    /// A glb of two primitives, roofs and walls, each naming a table of its own (or, `None`, none)
    fn roofs_and_walls(wall_table: Option<usize>) -> Vec<u8> {
        let mut bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);

        // The features of three vertices, then the values of both tables: 2 roofs, 3 walls
        bin.extend(f32s(&[0.0, 1.0, 1.0]));
        bin.extend([10u8, 11, 20, 21, 22, 0, 0, 0]);

        let primitive = |table: Option<usize>| {
            json!({
                "attributes": {"POSITION": 0, "_FEATURE_ID_0": 1},
                "extensions": {"EXT_mesh_features": {"featureIds": [{"attribute": 0, "propertyTable": table}]}}
            })
        };

        glb(
            &json!({
                "asset": {"version": "2.0"},
                "buffers": [{"byteLength": bin.len()}],
                "bufferViews": [
                    {"buffer": 0, "byteOffset": 0, "byteLength": 36},
                    {"buffer": 0, "byteOffset": 36, "byteLength": 12},
                    {"buffer": 0, "byteOffset": 48, "byteLength": 2},
                    {"buffer": 0, "byteOffset": 50, "byteLength": 3}
                ],
                "accessors": [
                    {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
                    {"bufferView": 1, "componentType": 5126, "count": 3, "type": "SCALAR"}
                ],
                "meshes": [{"primitives": [primitive(Some(0)), primitive(wall_table)]}],
                "nodes": [{"mesh": 0}],
                "extensions": {"EXT_structural_metadata": {
                    "schema": {"classes": {
                        "roof": {"properties": {"slope": {"type": "SCALAR", "componentType": "UINT8"}}},
                        "wall": {"properties": {"height": {"type": "SCALAR", "componentType": "UINT8"}}}
                    }},
                    "propertyTables": [
                        {"class": "roof", "count": 2, "properties": {"slope": {"values": 2}}},
                        {"class": "wall", "count": 3, "properties": {"height": {"values": 3}}}
                    ]
                }}
            }),
            &bin,
        )
    }

    #[test]
    fn each_primitive_s_features_have_the_properties_of_its_own_table() {
        let mesh = decode(&roofs_and_walls(Some(1)), &DMat4::IDENTITY, true, &[], &[]).unwrap();
        let properties = mesh.properties.unwrap();
        let of = |primitive: usize, vertex: usize| {
            let feature = mesh.primitives[primitive].features.as_deref().unwrap()[vertex] as usize;
            let row = &properties.features[feature];

            properties
                .names
                .iter()
                .cloned()
                .zip(row.iter().cloned())
                .collect::<Vec<_>>()
        };
        let row = |slope, height| vec![("slope".to_owned(), slope), ("height".to_owned(), height)];

        assert_eq!(properties.features.len(), 5);
        assert_eq!(of(0, 1), row(PropertyValue::Number(11.0), PropertyValue::Null));
        assert_eq!(of(1, 1), row(PropertyValue::Null, PropertyValue::Number(21.0)));

        // Walls without a table: features without properties, not the roofs'
        let mesh = decode(&roofs_and_walls(None), &DMat4::IDENTITY, true, &[], &[]).unwrap();
        let walls = mesh.primitives[1].features.as_deref().unwrap();

        assert_eq!(mesh.properties.unwrap().features.len(), 2);
        assert!(walls.iter().all(|&feature| feature >= 2.0), "{walls:?}");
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
        // The Lille tile compressed by gltfpack and gltf-pipeline, as glb: `tests/tiles3d_contents.rs`
        let table = roofs_and_walls(Some(1));
        let fixtures: [&[u8]; 4] = [LILLE, INSTANCED, COMPOSITE, &table];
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

            // JSON fields of its glTF (a composite's are its tiles')
            if cmpt::is_cmpt(fixture) {
                continue;
            }

            let (json, bin) = parse_glb(glb_of(fixture).unwrap()).unwrap();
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

    /// The Draco point cloud of the 3D Tiles samples, decoded here: its 1000 points, their colors and normals
    #[test]
    #[cfg(feature = "draco")]
    fn a_draco_point_cloud_decodes() {
        let bytes = include_bytes!("../../../data/tiles3d/pointCloudDraco.pnts");
        let geometry = draco::decode(&draco_requests(bytes).unwrap()[0]).unwrap();

        assert_eq!(geometry.positions.len(), 3000);
        assert_eq!(geometry.colors.len(), 3000);
        assert_eq!(geometry.normals.len(), 3000);

        let mesh = decode(bytes, &DMat4::IDENTITY, true, &[geometry], &[]).unwrap();

        let points = &mesh.points[0];

        assert_eq!(points.normals.len(), 1000);
        // Its RTC_CENTER is the center of a sphere 10 m across: each point within 5 m of it, its normal outwards
        let center = DVec3::new(1_215_012.882_887_673_8, -4_736_313.051_199_594, 4_081_605.221_260_42);
        let mut farthest: f64 = 0.0;

        for (position, normal) in points.positions.as_chunks::<3>().0.iter().zip(&points.normals) {
            let out = mesh.anchor + DVec3::from(position.map(f64::from)) - center;
            let normal = DVec3::from(normal.map(f64::from));

            farthest = farthest.max(out.length());
            assert!((normal.length() - 1.0).abs() < 0.01, "{normal}");
            assert!(normal.dot(out) > 0.0, "{normal} at {out}");
        }
        assert!((4.5..5.01).contains(&farthest), "{farthest}");
        // Colors of their own, not one for all
        assert!(points.colors.iter().any(|color| *color != points.colors[0]));
    }
}
