//! glTF 2.0 binaries (`.glb`) read into meshes: the scene's node hierarchy walked down from a root matrix the caller
//! gives (its axes and its place), the triangle primitives with their texture coordinates and image, the point
//! primitives with their colors and normals, the Gaussian splats (`splats`), the animations' rig (`animation`), the
//! buffer views sliced from the binary chunk or decompressed by meshopt. The positions come out in f32 relative to an
//! anchor, the center of their bounds, exact to the millimetre over tens of kilometres.
//!
//! What a mesh means on a map is the caller's: a 3D tile puts its glTF y up on the ground and in ECEF (its root
//! matrix), reads its features' properties and its `RTC_CENTER`. The decoder only reads the `CESIUM_RTC` extension's
//! center (`Gltf::cesium_rtc`) for the caller to put in its root matrix.
//!
//! The bytes come from the network: every size and offset is checked (overflow included) before it is used or
//! allocated, and the values and bytes a file may hand over are bounded (`budget`), so a malformed file is an error, never a
//! panic.
//!
//! - `accessor`: the values of the accessors (strides, normalization, sparse)
//! - `animation`: the rig of a model with animations, as read (its pose is `scene::rig`'s)
//! - `splats`: the splats of `KHR_gaussian_splatting`, from accessors or an SPZ stream
//! - `words`: a mesh in one buffer of 8-byte words, for a thread or a worker to hand over (`Mesh::to_words`)

mod accessor;
pub mod animation;
pub mod splats;
mod words;

#[cfg(feature = "animation")]
use self::animation::Builder;
use self::animation::{Rig, Skin};
use self::splats::Stored;
use super::budget::{Budget, MAX_VALUES, VALUES_PER_PRIMITIVE, VALUES_PER_VERTEX};
use super::bytes::{index, slice, trim_padding, u32_at};
use super::draco;
use super::meshopt;
use glam::{DMat3, DMat4, DQuat, DVec2, DVec3};
use isard_data::bounds;
use isard_rhi::memory::Wrap;
use serde_json::Value;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::ops::Deref;
use std::rc::Rc;
use std::sync::LazyLock;

/// One textured triangle mesh. A mesh used by several nodes of the scene (instances) gives a primitive per node: its
/// positions are its own (moved by the node), its image shared, and its texture coordinates and triangles too when they
/// are the file's (not transformed, wound back or made from a strip)
pub struct Primitive {
    /// x, y, z relative to the anchor, in the axes of the root matrix
    pub positions: Vec<f32>,
    /// u, v per vertex (zeros without texture coordinates)
    pub uvs: Rc<[f32]>,
    /// Triangles, three vertex indices each (counter-clockwise front faces, as glTF)
    pub indices: Rc<[u32]>,
    /// Its image in `Mesh::images`
    pub image: Option<usize>,
    /// How its image is read past its edges, along u and v
    pub wrap: [Wrap; 2],
    /// Base color of its material as the screen shows it (sRGB-encoded RGBA, white by default), which multiplies the
    /// image. The colors of the vertices (`COLOR_0`) are read for points and splats, not for triangles
    pub color: [f32; 4],
    /// The feature of each vertex (`EXT_mesh_features` feature IDs, a b3dm's `_BATCHID`), None without
    pub features: Option<Rc<[f32]>>,
    /// The palette entries of each vertex and their weights (`Mesh::rig`), None in a model without animations:
    /// it is drawn by its node's transform (glTF asks for the joints')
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

/// Points (a glTF primitive of mode 0, or a 3D Tiles point cloud)
pub struct Points {
    /// x, y, z relative to the anchor
    pub positions: Vec<f32>,
    /// RGBA per point (white without colors)
    pub colors: Vec<[u8; 4]>,
    /// Unit normal per point (in the axes of the positions), empty without normals
    pub normals: Vec<[f32; 3]>,
}

/// Gaussian splats (glTF primitives of `KHR_gaussian_splatting`)
pub struct Splats {
    /// x, y, z relative to the anchor
    pub positions: Vec<f32>,
    /// The 3D covariance of each (in the axes of the positions, square metres): xx, xy, xz, yy, yz, zz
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

/// A decoded glTF: its triangle primitives, its points, its splats, their images, all relative to one anchor
pub struct Mesh {
    /// Origin of the positions, in the axes of the root matrix
    pub anchor: DVec3,
    /// Triangle meshes, one per glTF primitive and node using it
    pub primitives: Vec<Primitive>,
    /// Encoded images (JPEG, PNG, WebP, KTX2) and their media types, each once however many primitives use it
    pub images: Vec<(Rc<[u8]>, String)>,
    /// Point primitives (mode 0)
    pub points: Vec<Points>,
    /// Gaussian splats
    pub splats: Vec<Splats>,
    /// Its animations (glTF `animations`), None without
    pub rig: Option<Rig>,
    /// The features its property tables list (`EXT_structural_metadata`), which may be more than its vertices name; 0
    /// without
    pub listed_features: usize,
}

impl Mesh {
    /// The mesh of a glTF binary file, its Draco geometry decoded here (feature `draco`), its scene walked from
    /// `root` (`Gltf::mesh`)
    ///
    /// # Errors
    ///
    /// Not a glTF binary, or one malformed (a Draco primitive in a build without the feature `draco`)
    pub fn from_glb(bytes: &[u8], root: &DMat4) -> Result<Self, String> {
        let (json, bin) = parse_glb(bytes)?;
        #[cfg(feature = "draco")]
        let geometry = draco::decode_all(&Gltf::new(&json, bin, &[], &[]).draco_requests()?)?;
        // Without the Draco decoder: a Draco primitive is an error of `Gltf::mesh`
        #[cfg(not(feature = "draco"))]
        let geometry = Vec::new();

        Gltf::new(&json, bin, &geometry, &[]).mesh(root)
    }

    /// The encoded image of a primitive and its media type
    #[must_use]
    pub fn image(&self, primitive: &Primitive) -> Option<(&[u8], &str)> {
        let (bytes, mime) = self.images.get(primitive.image?)?;

        Some((bytes, mime))
    }
}

/// Chunk type of the JSON chunk of a glTF binary (`JSON` in ASCII)
pub const JSON_CHUNK: usize = 0x4E4F_534A;
/// Chunk type of the binary chunk of a glTF binary (`BIN\0` in ASCII)
pub const BIN_CHUNK: usize = 0x004E_4942;

/// A glTF binary of its JSON text and its binary chunk, each padded to 4 bytes (the JSON with spaces, the binary with
/// zeros)
#[must_use]
pub fn write_glb(json: &str, bin: &[u8]) -> Vec<u8> {
    let mut text = json.as_bytes().to_vec();

    text.resize(text.len().next_multiple_of(4), b' ');
    let mut bin = bin.to_vec();

    bin.resize(bin.len().next_multiple_of(4), 0);
    let length = 12 + 8 + text.len() + 8 + bin.len();
    let mut glb = Vec::with_capacity(length);

    // The header: magic, version, whole length
    glb.extend_from_slice(b"glTF");
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&(length as u32).to_le_bytes());
    // Each chunk: its length, its type, its bytes
    glb.extend_from_slice(&(text.len() as u32).to_le_bytes());
    glb.extend_from_slice(&(JSON_CHUNK as u32).to_le_bytes());
    glb.extend_from_slice(&text);
    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(&(BIN_CHUNK as u32).to_le_bytes());
    glb.extend_from_slice(&bin);

    glb
}

/// The JSON and the binary chunk of a glTF binary (the binary empty without one)
///
/// # Errors
///
/// Not a glTF 2.0 binary, a chunk cut short, or a JSON chunk that does not parse
pub fn parse_glb(bytes: &[u8]) -> Result<(Value, &[u8]), String> {
    if bytes.trim_ascii_start().starts_with(b"{") {
        return Err(
            "a glTF in JSON (.gltf) is not read: made a binary one (.glb), its buffers and images in it".into(),
        );
    }
    if bytes.get(..4) != Some(b"glTF") || u32_at(bytes, 4)? != 2 {
        return Err("glTF 2.0 binary expected".into());
    }

    // The declared length bounds the chunks (trailing bytes are not part of it)
    let bytes = &bytes[..u32_at(bytes, 8)?.min(bytes.len())];
    let json_length = u32_at(bytes, 12)?;

    if u32_at(bytes, 16)? != JSON_CHUNK {
        return Err("glTF binary without its JSON chunk".into());
    }

    let text = slice(bytes, 20, json_length).ok_or("truncated glTF")?;
    let json: Value = serde_json::from_slice(trim_padding(text)).map_err(|e| e.to_string())?;
    let bin_start = 20 + json_length;
    // The binary chunk, if any, comes second; another chunk type there is not it
    let bin = match (u32_at(bytes, bin_start), u32_at(bytes, bin_start + 4)) {
        (Ok(length), Ok(BIN_CHUNK)) => slice(bytes, bin_start + 8, length).ok_or("truncated glTF binary")?,
        _ => &[],
    };

    Ok((json, bin))
}

/// Decodes a glTF binary into a mesh, its scene walked from `root` (the caller's axes and place). Its Draco primitives
/// are decoded beforehand by the caller (`Gltf::draco_requests`) and passed in `draco`, its SPZ streams inflated
/// (`Gltf::spz_requests`) and passed in `spz`
///
/// # Errors
///
/// Not a glTF 2.0 binary, or one that does not decode (as `Gltf::mesh`)
pub fn decode(bytes: &[u8], root: &DMat4, draco: &[draco::Geometry], spz: &[Inflated]) -> Result<Mesh, String> {
    let (json, bin) = parse_glb(bytes)?;

    Gltf::new(&json, bin, draco, spz).mesh(root)
}

/// glTF's y-up turned to the map's z-up (+90° about x), the root matrix of a model read at rest
#[must_use]
pub fn y_up_to_z_up() -> DMat4 {
    DMat4::from_rotation_x(std::f64::consts::FRAC_PI_2)
}

/// The corners of the bounds of positions, None if there is none (or one is not finite)
#[must_use]
pub fn bounds(positions: &[DVec3]) -> Option<[DVec3; 2]> {
    let (mut min, mut max) = (DVec3::INFINITY, DVec3::NEG_INFINITY);

    for p in positions {
        min = min.min(*p);
        max = max.max(*p);
    }

    (min.is_finite() && max.is_finite()).then_some([min, max])
}

/// The center of the bounds of positions, None if there is none (or one is not finite)
#[must_use]
pub fn center(positions: &[DVec3]) -> Option<DVec3> {
    bounds(positions).map(|[min, max]| (min + max) / 2.0)
}

/// Positions relative to an anchor, in f32
#[must_use]
pub fn relative(positions: &[DVec3], anchor: DVec3) -> Vec<f32> {
    positions
        .iter()
        .flat_map(|p| (*p - anchor).as_vec3().to_array())
        .collect()
}

/// Colors given as floats from 0 to 1, three or four a point, as bytes; white when they are not three or four a point
#[must_use]
pub fn float_colors(colors: &[f32], count: usize) -> Vec<[u8; 4]> {
    let components = colors.len().checked_div(count).unwrap_or(3);
    let byte = |c: f32| (c * 255.0).round().clamp(0.0, 255.0) as u8;

    if !(3..=4).contains(&components) {
        return vec![[255; 4]; count];
    }

    colors
        .chunks_exact(components)
        .map(|c| [byte(c[0]), byte(c[1]), byte(c[2]), c.get(3).map_or(255, |&a| byte(a))])
        .collect()
}

/// The weights at rest of the `count` morph targets of a node's mesh: the node's, else the mesh's, else zeros (glTF)
fn morph_weights(node: &Value, mesh: &Value, count: usize) -> Vec<f32> {
    let given = node["weights"].as_array().or(mesh["weights"].as_array());

    (0..count)
        .map(|i| given.and_then(|w| w.get(i)).and_then(Value::as_f64).unwrap_or(0.0) as f32)
        .collect()
}

/// A byte offset: 0 when absent, an error when invalid
pub(crate) fn offset(v: &Value) -> Result<usize, String> {
    if v.is_null() {
        return Ok(0);
    }

    index(v).ok_or_else(|| "bad byteOffset".into())
}

/// The triangles of a strip (each from the two before it, every other one turned round to keep its winding) or of a fan
/// (each from the first index and the two before it)
fn triangles(indices: &[u32], fan: bool) -> Vec<u32> {
    (2..indices.len())
        .flat_map(|i| {
            if fan {
                [indices[0], indices[i - 1], indices[i]]
            } else if i % 2 == 0 {
                [indices[i - 2], indices[i - 1], indices[i]]
            } else {
                [indices[i - 1], indices[i - 2], indices[i]]
            }
        })
        .collect()
}

/// Triangles turned round: a transform that mirrors turns their faces inside out (glTF 2.0, 3.7.4)
fn wound_back(indices: &[u32]) -> Rc<[u32]> {
    indices
        .as_chunks::<3>()
        .0
        .iter()
        .flat_map(|&[a, b, c]| [a, c, b])
        .collect()
}

/// The extension of the Draco-compressed primitives
pub const DRACO: &str = "KHR_draco_mesh_compression";

/// Whether a primitive is Draco-compressed (its geometry decoded by the caller, its attributes the decoder's)
fn is_draco(primitive: &Value) -> bool {
    primitive["extensions"][DRACO].is_object()
}

/// The property table of a primitive's first feature ID set (`EXT_mesh_features`), None without
fn property_table(primitive: &Value) -> Option<usize> {
    index(&feature_set(primitive)?["propertyTable"])
}

/// The feature ID set of a primitive that is read (`EXT_mesh_features`): the first given by an attribute, else the
/// first that numbers the vertices themselves (neither an attribute nor a texture). One given by a texture is not read
fn feature_set(primitive: &Value) -> Option<&Value> {
    let sets = primitive["extensions"]["EXT_mesh_features"]["featureIds"].as_array()?;

    sets.iter()
        .find(|set| !set["attribute"].is_null())
        .or_else(|| sets.iter().find(|set| set["texture"].is_null()))
}

/// The material of a primitive (`Value::Null` without one)
fn material<'a>(json: &'a Value, primitive: &Value) -> &'a Value {
    &json["materials"][index(&primitive["material"]).unwrap_or(usize::MAX)]
}

/// Texture coordinate set of the base color texture of a primitive (`texCoord`, overridden by
/// `KHR_texture_transform`)
fn uv_set(json: &Value, primitive: &Value) -> u64 {
    let base = &material(json, primitive)["pbrMetallicRoughness"]["baseColorTexture"];

    base["extensions"]["KHR_texture_transform"]["texCoord"]
        .as_u64()
        .or(base["texCoord"].as_u64())
        .unwrap_or(0)
}

/// How `texture` is read past its image's edges, along u and v (its sampler's `wrapS` and `wrapT`): repeated without a
/// sampler, without a mode, or with a mode glTF does not have (glTF 2.0, "Samplers")
fn wrap(json: &Value, texture: &Value) -> [Wrap; 2] {
    let sampler = &json["samplers"][index(&texture["sampler"]).unwrap_or(usize::MAX)];

    ["wrapS", "wrapT"].map(|axis| match sampler[axis].as_u64() {
        // WebGL's CLAMP_TO_EDGE and MIRRORED_REPEAT
        Some(33071) => Wrap::Clamp,
        Some(33648) => Wrap::Mirror,
        _ => Wrap::Repeat,
    })
}

/// A linear channel from 0 to 1 encoded in sRGB, as the images and the canvas hold it (IEC 61966-2-1)
fn srgb_encoded(linear: f64) -> f64 {
    if linear <= 0.003_130_8 {
        12.92 * linear
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    }
}

/// How finely a linear channel is read in `SRGB_BYTES`: within one level of the exact byte, the darkest included
const LINEAR_STEPS: f32 = 4095.0;

/// The sRGB byte of each linear channel, `LINEAR_STEPS` apart: the points' colors, without a power for each
static SRGB_BYTES: LazyLock<Vec<u8>> = LazyLock::new(|| {
    (0..=LINEAR_STEPS as u32)
        .map(|i| (srgb_encoded(f64::from(i) / f64::from(LINEAR_STEPS)) * 255.0).round() as u8)
        .collect()
});

/// The colors of `count` points as the screen shows them: `COLOR_0` (`colors`, three or four a point, linear, from 0
/// to 1; none: white) times the material's base color factor (linear)
fn point_colors(colors: &[f32], count: usize, factor: [f64; 4]) -> Vec<[u8; 4]> {
    let [r, g, b, a] = factor.map(|f| f as f32);
    let table = &*SRGB_BYTES;
    // A float cast to an integer stays within its bounds: a negative channel is 0
    let encoded = |c: f32| table[((c * LINEAR_STEPS).round() as usize).min(LINEAR_STEPS as usize)];
    let alpha = |a: f32| (a * 255.0).round() as u8;

    if colors.is_empty() {
        return vec![[encoded(r), encoded(g), encoded(b), alpha(a)]; count];
    }

    let opaque = alpha(factor[3] as f32);

    colors
        .chunks_exact(colors.len() / count)
        .map(|c| {
            [
                encoded(c[0] * r),
                encoded(c[1] * g),
                encoded(c[2] * b),
                c.get(3).map_or(opaque, |&c| alpha(c * a)),
            ]
        })
        .collect()
}

/// The base color factor of a primitive's material (linear RGBA, clamped to 0-1): white without one, or with one
/// that is not four numbers
fn base_color_factor(json: &Value, primitive: &Value) -> [f64; 4] {
    numbers(
        &material(json, primitive)["pbrMetallicRoughness"]["baseColorFactor"],
        [1.0; 4],
    )
    .unwrap_or([1.0; 4])
    .map(|c| c.clamp(0.0, 1.0))
}

/// Texture coordinates through `KHR_texture_transform` (gltfpack uses it for quantized uv):
/// uv' = offset + rotation · (scale · uv), the rotation counterclockwise as the extension's text and example have it
/// (the GLSL sample of its README turns the other way)
fn texture_transform(transform: &Value, uvs: &[f32]) -> Rc<[f32]> {
    let mut uvs = uvs.to_vec();
    let pair = |key: &str, default: f64| {
        let v = &transform[key];

        DVec2::new(v[0].as_f64().unwrap_or(default), v[1].as_f64().unwrap_or(default))
    };
    let (offset, scale) = (pair("offset", 0.0), pair("scale", 1.0));
    let (sin, cos) = transform["rotation"].as_f64().unwrap_or(0.0).sin_cos();

    for uv in uvs.as_chunks_mut::<2>().0 {
        let (u, v) = (f64::from(uv[0]) * scale.x, f64::from(uv[1]) * scale.y);

        *uv = [
            (cos * u + sin * v + offset.x) as f32,
            (-sin * u + cos * v + offset.y) as f32,
        ];
    }

    uvs.into()
}

/// Translation, rotation, scale or matrix of a node: `default` when absent, an error unless N numbers
fn numbers<const N: usize>(value: &Value, default: [f64; N]) -> Result<[f64; N], String> {
    match value {
        Value::Null => Ok(default),
        Value::Array(a) if a.len() == N => {
            let mut out = [0.0; N];

            for (o, v) in out.iter_mut().zip(a) {
                *o = v.as_f64().ok_or("bad glTF node transform")?;
            }

            Ok(out)
        }
        _ => Err("bad glTF node transform".into()),
    }
}

/// An error if the glTF requires an extension this decoder does not handle (`SUPPORTED`)
fn check_extensions(json: &Value) -> Result<(), String> {
    for required in json["extensionsRequired"].as_array().into_iter().flatten() {
        let name = required.as_str().unwrap_or("");

        if !SUPPORTED.contains(&name) {
            return Err(format!("glTF extension {name} unsupported"));
        }
    }

    Ok(())
}

/// The root nodes of the glTF's scene (`scene`, else the first); without scenes, the nodes no other node holds
fn scene_roots(json: &Value) -> Vec<usize> {
    let scene = index(&json["scene"]).unwrap_or(0);
    let nodes = json["nodes"].as_array().map_or(&[][..], Vec::as_slice);

    if let Some(roots) = json["scenes"][scene]["nodes"].as_array() {
        return roots.iter().filter_map(index).collect();
    }

    let mut child = vec![false; nodes.len()];

    for c in nodes
        .iter()
        .flat_map(|n| n["children"].as_array().into_iter().flatten())
    {
        if let Some(slot) = index(c).and_then(|c| child.get_mut(c)) {
            *slot = true;
        }
    }

    (0..nodes.len()).filter(|&n| !child[n]).collect()
}

/// The anchor of a tile: the center of the bounds of all its world positions (ECEF), None without finite ones
fn anchor(out: &Out) -> Option<DVec3> {
    let corners: Vec<DVec3> = out
        .triangles
        .iter()
        .map(|(_, world)| world)
        .chain(out.points.iter().map(|(_, world)| world))
        .chain(out.splats.iter().map(|(_, world)| world))
        .filter_map(|world| bounds(world))
        .flatten()
        .collect();

    center(&corners)
}

/// The primitives of the scene with their world positions: triangles, points, splats; the rig being made (a model
/// with animations), None once a binding failed
#[derive(Default)]
struct Out {
    triangles: Vec<(Primitive, Vec<DVec3>)>,
    points: Vec<(Points, Vec<DVec3>)>,
    splats: Vec<(Splats, Vec<DVec3>)>,
    #[cfg(feature = "animation")]
    rig: Option<Builder>,
}

/// Positions and uv as stored (before the node transforms), triangle indices: shared by the nodes using a mesh
type Geometry = (Rc<[f32]>, Rc<[f32]>, Rc<[u32]>);

/// glTF extensions this decoder handles (a tile requiring another one is refused)
const SUPPORTED: [&str; 12] = [
    "CESIUM_RTC",
    splats::EXTENSION,
    splats::SPZ,
    "EXT_meshopt_compression",
    "KHR_mesh_quantization",
    "KHR_texture_transform",
    "KHR_materials_unlit",
    DRACO,
    "KHR_texture_basisu",
    WEBP,
    "EXT_mesh_features",
    "EXT_structural_metadata",
];

/// The extension of the textures given as WebP images
const WEBP: &str = "EXT_texture_webp";

/// Deepest node hierarchy followed
const MAX_DEPTH: u32 = 32;
/// Node visits allowed per node of the file: a hierarchy is a tree (each node once), some slack for files sharing
/// nodes, none for a graph whose shared children would multiply the visits
const VISITS_PER_NODE: usize = 4;

/// The bytes of a buffer view
#[derive(Clone)]
pub enum ViewBytes<'a> {
    /// As the binary chunk holds them
    Stored(&'a [u8]),
    /// Decompressed (`EXT_meshopt_compression`)
    Decoded(Rc<[u8]>),
}

impl Deref for ViewBytes<'_> {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            Self::Stored(bytes) => bytes,
            Self::Decoded(bytes) => bytes,
        }
    }
}

/// An image of the glTF used by a primitive: its index in the glTF, its bytes, its media type
type Image = (usize, Rc<[u8]>, String);

/// A glTF being decoded: its JSON and binary chunk, the buffer views, accessors and images read so far (each once
/// however many primitives use it), and the budgets that bound a malicious file
pub struct Gltf<'a> {
    /// The JSON chunk
    pub json: &'a Value,
    /// The binary chunk (empty without)
    bin: &'a [u8],
    /// Draco primitives decoded by the caller
    draco: &'a [draco::Geometry],
    /// SPZ streams inflated by the caller
    spz: &'a [Inflated],
    /// Buffer views decompressed so far (`EXT_meshopt_compression`)
    views: RefCell<HashMap<usize, Rc<[u8]>>>,
    /// Bytes of views left to copy or decompress (`bounds::MAX_DECODED_BYTES`): many views may name the same ones
    bytes: Budget,
    /// Accessors read so far, by index (`floats`, `indices`)
    floats: RefCell<HashMap<usize, Rc<[f32]>>>,
    /// Index accessors read so far, by index
    indices: RefCell<HashMap<usize, Rc<[u32]>>>,
    /// Indices 0 to n - 1 of the primitives without indices, by n
    sequences: RefCell<HashMap<usize, Rc<[u32]>>>,
    /// Images used so far, in that order: their index in the glTF, bytes and media type
    images: RefCell<Vec<Image>>,
    /// Node visits left
    visits: Cell<usize>,
    /// Values left to hand over, counted for each primitive of each node: an accessor is decoded once however many use
    /// it, but each use is a primitive to upload, and one without buffer view costs no byte of the file. An accessor is
    /// decoded only if it fits in what is left
    values: Budget,
    /// The property tables its primitives name (`property_tables`), once asked
    tables: OnceCell<Vec<(usize, usize)>>,
}

impl<'a> Gltf<'a> {
    /// The mesh of the glTF: its scene walked from its roots through the node transforms, then `root`
    ///
    /// # Errors
    ///
    /// The glTF requires an extension this decoder does not handle, or has bad accessors, views or nodes, Draco geometry
    /// missing from the caller's, more values than allowed (`budget`)…; the error says which
    pub fn mesh(&self, root: &DMat4) -> Result<Mesh, String> {
        check_extensions(self.json)?;

        // The nodes kept as a tree for the animations, if there are any
        let mut out = Out {
            #[cfg(feature = "animation")]
            rig: self.json["animations"]
                .as_array()
                .is_some_and(|a| !a.is_empty())
                .then(Builder::default),
            ..Out::default()
        };

        for node in scene_roots(self.json) {
            self.node(node, (root, None), &mut out, 0)?;
        }

        let anchor = anchor(&out).unwrap_or_else(|| root.transform_point3(DVec3::ZERO));
        #[cfg(feature = "animation")]
        let rig = match out.rig {
            Some(builder) => builder.finish(root, anchor, self.clips()?),
            None => None,
        };
        #[cfg(not(feature = "animation"))]
        let rig = None;
        let primitives = out
            .triangles
            .into_iter()
            .map(|(mut primitive, world)| {
                primitive.positions = relative(&world, anchor);
                // A rig not made (too many joints): the model at rest
                if rig.is_none() {
                    primitive.skin = None;
                }

                primitive
            })
            .collect();
        let points = out
            .points
            .into_iter()
            .map(|(mut points, world)| {
                points.positions = relative(&world, anchor);

                points
            })
            .collect();
        let splats = out
            .splats
            .into_iter()
            .map(|(mut splats, world)| {
                splats.positions = relative(&world, anchor);

                splats
            })
            .collect();

        Ok(Mesh {
            anchor,
            primitives,
            images: self
                .images
                .take()
                .into_iter()
                .map(|(_, bytes, mime)| (bytes, mime))
                .collect(),
            points,
            splats,
            rig,
            listed_features: self.listed_features(),
        })
    }

    /// The center of the `CESIUM_RTC` extension (`ContextCapture`'s exports: a center of the positions in the glTF
    /// itself, in the caller's axes after its own rotation), zero without it
    #[must_use]
    pub fn cesium_rtc(&self) -> DVec3 {
        let center = &self.json["extensions"]["CESIUM_RTC"]["center"];
        let at = |i: usize| center[i].as_f64().unwrap_or(0.0);

        DVec3::new(at(0), at(1), at(2))
    }

    /// The property tables (`EXT_structural_metadata`) its primitives name by their first feature ID set
    /// (`EXT_mesh_features`), each once in the order they name them, with the features it counts. A mesh has one list of
    /// features: a table's are numbered after those of the tables before it (`numbered`)
    #[must_use]
    pub fn property_tables(&self) -> &[(usize, usize)] {
        self.tables.get_or_init(|| {
            let mut tables: Vec<(usize, usize)> = Vec::new();

            for primitive in self.json["meshes"]
                .as_array()
                .into_iter()
                .flatten()
                .flat_map(|mesh| mesh["primitives"].as_array().into_iter().flatten())
            {
                if let Some(table) = property_table(primitive)
                    && tables.iter().all(|&(known, _)| known != table)
                {
                    let count =
                        index(&self.json["extensions"]["EXT_structural_metadata"]["propertyTables"][table]["count"]);

                    tables.push((table, count.unwrap_or(0)));
                }
            }

            tables
        })
    }

    /// The features its property tables list, all together
    fn listed_features(&self) -> usize {
        self.property_tables()
            .iter()
            .fold(0, |sum, &(_, count)| sum.saturating_add(count))
    }

    /// The features of a primitive's vertices numbered in the mesh's list: `own`, a row of the primitive's own table,
    /// after the rows of the tables before it; one that is no row of it (`nullFeatureId`, a primitive without a table)
    /// after all the tables, a feature without properties. As they are in a mesh without a table, or with one that all
    /// its primitives name
    fn numbered(&self, primitive: &Value, own: Rc<[f32]>) -> Rc<[f32]> {
        let tables = self.property_tables();
        let at = property_table(primitive).and_then(|table| tables.iter().position(|&(known, _)| known == table));

        if tables.is_empty() || (tables.len() == 1 && at.is_some()) {
            return own;
        }

        let rows = at.map_or(0, |at| tables[at].1) as f32;
        let before = tables[..at.unwrap_or(0)]
            .iter()
            .map(|&(_, count)| count as f32)
            .sum::<f32>();
        let listed = self.listed_features() as f32;

        own.iter()
            .map(|&feature| feature + if feature < rows { before } else { listed })
            .collect()
    }

    /// The Draco-compressed primitives, to decode before `mesh` (empty when there are none)
    ///
    /// # Errors
    ///
    /// A Draco extension without its `bufferView` or its `POSITION` attribute, or whose view is out of the buffer
    pub fn draco_requests(&self) -> Result<Vec<draco::Request>, String> {
        let mut out = Vec::new();

        for (mesh_index, mesh) in self.json["meshes"].as_array().into_iter().flatten().enumerate() {
            for (primitive_index, primitive) in mesh["primitives"].as_array().into_iter().flatten().enumerate() {
                let ext = &primitive["extensions"][DRACO];

                if !ext.is_object() {
                    continue;
                }

                let view = index(&ext["bufferView"]).ok_or("Draco extension without bufferView")?;
                let attribute = |name: &str| ext["attributes"][name].as_u64().and_then(|v| u32::try_from(v).ok());
                let points = primitive["mode"].as_u64() == Some(0);

                out.push(draco::Request {
                    mesh: mesh_index,
                    primitive: primitive_index,
                    data: self.copy(view)?,
                    position: attribute("POSITION").ok_or("Draco without POSITION")?,
                    uv: if points {
                        None
                    } else {
                        attribute(&format!("TEXCOORD_{}", uv_set(self.json, primitive)))
                    },
                    color: attribute("COLOR_0").filter(|_| points),
                    normal: attribute("NORMAL").filter(|_| points),
                    points,
                });
            }
        }

        Ok(out)
    }

    /// The SPZ streams of the splats (`KHR_gaussian_splatting_compression_spz_2`), gzip-compressed: to inflate before
    /// `mesh` (empty when there are none)
    ///
    /// # Errors
    ///
    /// A stream whose view is out of the buffer
    pub fn spz_requests(&self) -> Result<Vec<Inflated>, String> {
        let mut out: Vec<Inflated> = Vec::new();

        for mesh in self.json["meshes"].as_array().into_iter().flatten() {
            for primitive in mesh["primitives"].as_array().into_iter().flatten() {
                // Each view once, however many primitives share it
                if let Some(view) = splats::spz_view(primitive).filter(|&v| out.iter().all(|i| i.view != v)) {
                    out.push(Inflated {
                        view,
                        bytes: self.copy(view)?,
                    });
                }
            }
        }

        Ok(out)
    }

    /// A glTF from its chunks (`parse_glb`), nothing read yet, its node visits bounded by its node count; `draco`,
    /// `spz`: its Draco primitives decoded and its SPZ streams inflated by the caller
    #[must_use]
    pub fn new(json: &'a Value, bin: &'a [u8], draco: &'a [draco::Geometry], spz: &'a [Inflated]) -> Self {
        let nodes = json["nodes"].as_array().map_or(0, Vec::len);

        Self {
            json,
            bin,
            draco,
            spz,
            views: RefCell::default(),
            floats: RefCell::default(),
            indices: RefCell::default(),
            sequences: RefCell::default(),
            images: RefCell::default(),
            visits: Cell::new(nodes.saturating_mul(VISITS_PER_NODE)),
            bytes: Budget::new(bounds::MAX_DECODED_BYTES, "glTF"),
            values: Budget::new(MAX_VALUES, "glTF"),
            tables: OnceCell::new(),
        }
    }

    /// Takes `count` values from the file's budget, before they are handed over
    ///
    /// # Errors
    ///
    /// More than are left
    pub fn spend(&self, count: usize) -> Result<(), String> {
        self.values.spend(count)
    }

    /// A copy of the bytes of buffer view `index`, taken from the bytes the file may ask for
    fn copy<T: for<'b> From<&'b [u8]>>(&self, index: usize) -> Result<T, String> {
        let view = self.view(index)?;

        self.bytes.spend(view.len())?;

        Ok(T::from(&view))
    }

    /// Walks node `index` and its children (depth-first), pushing the primitives of their meshes to `out` in world
    /// positions; `parent`: the world transform above it and its place in the rig's tree. Errors past `MAX_DEPTH` or
    /// the visits budget
    fn node(
        &self,
        index: usize,
        (parent, above): (&DMat4, Option<u32>),
        out: &mut Out,
        depth: u32,
    ) -> Result<(), String> {
        if depth > MAX_DEPTH {
            return Err("glTF node hierarchy too deep".into());
        }

        let Some(visits) = self.visits.get().checked_sub(1) else {
            return Err("glTF nodes shared too often (not a tree)".into());
        };

        self.visits.set(visits);

        let node = self.json["nodes"].get(index).ok_or("glTF node out of the file")?;
        // The node's own translation, rotation and scale, which a clip replaces one by one: taken apart from their
        // product, a mirror would come back on another axis with another rotation
        let (local, rest) = if node["matrix"].is_null() {
            let t = numbers(&node["translation"], [0.0; 3])?;
            let r = numbers(&node["rotation"], [0.0, 0.0, 0.0, 1.0])?;
            let s = numbers(&node["scale"], [1.0; 3])?;

            let (s, r, t) = (DVec3::from(s), DQuat::from_array(r), DVec3::from(t));

            (DMat4::from_scale_rotation_translation(s, r, t), (s, r, t))
        } else {
            let matrix = DMat4::from_cols_array(&numbers(&node["matrix"], [0.0; 16])?);

            (matrix, matrix.to_scale_rotation_translation())
        };
        let world = *parent * local;
        #[cfg(feature = "animation")]
        let at = out.rig.as_mut().map(|rig| {
            let (s, r, t) = rest;

            rig.node(index, above, (t.as_vec3(), r.as_quat(), s.as_vec3()))
        });
        // Without the animations, no tree of nodes: neither where the node is in it nor its own parts are read
        #[cfg(not(feature = "animation"))]
        let at = {
            let _ = rest;

            above.and(None)
        };

        if let Some(mesh) = self::index(&node["mesh"]) {
            for (primitive_index, primitive) in self.json["meshes"][mesh]["primitives"]
                .as_array()
                .into_iter()
                .flatten()
                .enumerate()
            {
                let key = (mesh, primitive_index);

                self.spend(VALUES_PER_PRIMITIVE)?;

                if primitive["extensions"][splats::EXTENSION].is_object() {
                    if let Some(stored) = self.splats(primitive)? {
                        out.splats.push(stored.to_world(&world));
                    }
                } else if primitive["mode"].as_u64() == Some(0) {
                    if let Some(points) = self.points(key, primitive, &world)? {
                        out.points.push(points);
                    }
                } else if let Some((triangles, mut positions)) = self.primitive(key, primitive, &world)? {
                    let offsets = self.targets(primitive, &world, positions.len())?;
                    let weights = morph_weights(node, &self.json["meshes"][mesh], offsets.len());
                    // An animated primitive keeps its targets apart, posed at each frame
                    #[cfg(feature = "animation")]
                    let (triangles, offsets) = match at {
                        Some(at) => {
                            let skin = self.skin(out, (at, &world), node, primitive, positions.len())?;
                            let (morph, offsets) = match out.rig.as_mut().filter(|_| !offsets.is_empty()) {
                                Some(rig) => {
                                    let set = rig.morph(at, weights.clone());

                                    (Some(MorphTargets { set, offsets }), Vec::new())
                                }
                                None => (None, offsets),
                            };

                            (
                                Primitive {
                                    skin,
                                    morph,
                                    ..triangles
                                },
                                offsets,
                            )
                        }
                        None => (triangles, offsets),
                    };

                    // Not animated: its targets at their weights at rest, once
                    offsets
                        .iter()
                        .zip(&weights)
                        .filter(|&(_, &w)| w != 0.0)
                        .for_each(|(target, &w)| {
                            positions.iter_mut().zip(target.as_chunks::<3>().0).for_each(|(p, d)| {
                                *p += DVec3::from(d.map(f64::from)) * f64::from(w);
                            });
                        });
                    out.triangles.push((triangles, positions));
                }
            }
        }
        for child in node["children"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(self::index)
        {
            self.node(child, (&world, at), out, depth + 1)?;
        }

        Ok(())
    }

    /// The skin of each of the `count` vertices of a primitive of node `at` (`world` its transform) in a model with
    /// animations: its joints and weights (`JOINTS_0`, `WEIGHTS_0`) under the node's skin, else its node alone; the
    /// rig given up (None) past `animation::MAX_JOINTS`
    #[cfg(feature = "animation")]
    fn skin(
        &self,
        out: &mut Out,
        (at, world): (u32, &DMat4),
        node: &Value,
        primitive: &Value,
        count: usize,
    ) -> Result<Option<Vec<animation::Skin>>, String> {
        let Some(rig) = out.rig.as_mut() else {
            return Ok(None);
        };
        let attributes = &primitive["attributes"];
        // Draco primitives: their attributes are the decoder's, the vertices follow their node
        let skinned = index(&node["skin"])
            .zip(index(&attributes["JOINTS_0"]))
            .zip(index(&attributes["WEIGHTS_0"]))
            .filter(|_| !is_draco(primitive));
        let skin = match skinned {
            Some(((skin, joints), weights)) => {
                let bound = self.joints(skin)?;
                let (joints, weights) = (self.floats(joints)?, self.floats(weights)?);

                self.spend(joints.len() + weights.len())?;

                if joints.len() != count * 4 || weights.len() != count * 4 {
                    return Err("glTF skin: joints or weights not one a vertex".into());
                }

                rig.binding(at, world, Some((skin, &bound)))
                    .and_then(|base| animation::skins(base, bound.len(), &joints, &weights))
            }
            None => rig
                .binding(at, world, None)
                .map(|base| vec![([base, 0, 0, 0], [65535, 0, 0, 0]); count]),
        };

        if skin.is_none() {
            out.rig = None;
        }

        Ok(skin)
    }

    /// The joints of skin `skin`: their nodes and inverse bind matrices (identities without)
    #[cfg(feature = "animation")]
    fn joints(&self, skin: usize) -> Result<Vec<(usize, DMat4)>, String> {
        let skin = &self.json["skins"][skin];
        let nodes: Vec<usize> = skin["joints"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(index)
            .collect();
        let matrices = match index(&skin["inverseBindMatrices"]) {
            Some(accessor) => self.floats(accessor)?,
            None => Rc::from(vec![]),
        };

        if !matrices.is_empty() && matrices.len() != nodes.len() * 16 {
            return Err("glTF skin: an inverse bind matrix a joint expected".into());
        }

        Ok(nodes
            .iter()
            .enumerate()
            .map(|(k, &node)| {
                let matrix = matrices.get(k * 16..k * 16 + 16).map_or(DMat4::IDENTITY, |m| {
                    DMat4::from_cols_array(&std::array::from_fn(|i| f64::from(m[i])))
                });

                (node, matrix)
            })
            .collect())
    }

    /// The clips of the file: their names (else `Animation <n>`), their channels on glTF nodes and those of the morph
    /// targets' weights
    #[cfg(feature = "animation")]
    fn clips(&self) -> Result<animation::Clips, String> {
        let mut clips = Vec::new();
        let list = |value: &'a Value| value.as_array().map_or(&[][..], Vec::as_slice);

        for (n, clip) in list(&self.json["animations"]).iter().enumerate() {
            let mut channels = Vec::new();
            let mut weights = Vec::new();

            for channel in list(&clip["channels"]) {
                let target = &channel["target"];
                let sampler = &clip["samplers"][index(&channel["sampler"]).unwrap_or(usize::MAX)];
                let path = target["path"].as_str().unwrap_or("");
                let (Some(node), Some(input), Some(output)) = (
                    index(&target["node"]),
                    index(&sampler["input"]),
                    index(&sampler["output"]),
                ) else {
                    continue;
                };

                let (times, values) = (self.floats(input)?, self.floats(output)?);
                let interpolation = sampler["interpolation"].as_str().unwrap_or("LINEAR");

                self.spend(times.len() + values.len())?;
                if path == "weights" {
                    if let Some(c) = animation::weight_channel(interpolation, times.to_vec(), values.to_vec()) {
                        weights.push((node, c));
                    }
                } else if let Some(c) = animation::channel(path, interpolation, times.to_vec(), values.to_vec()) {
                    channels.push((node, c));
                }
            }

            let name = clip["name"]
                .as_str()
                .map_or_else(|| format!("Animation {n}"), str::to_owned);

            clips.push((name, channels, weights));
        }

        Ok(clips)
    }

    /// Geometry of a primitive as stored: from the Draco decoder (`KHR_draco_mesh_compression`) or the accessors
    fn geometry(&self, key: (usize, usize), primitive: &Value) -> Result<Option<Geometry>, String> {
        if is_draco(primitive) {
            let decoded = self.draco_geometry(key)?;
            let count = decoded.positions.len() / 3;

            self.spend(
                count
                    .saturating_mul(VALUES_PER_VERTEX)
                    .saturating_add(decoded.indices.len()),
            )?;

            let uvs: Rc<[f32]> = if decoded.uvs.is_empty() {
                vec![0.0; count * 2].into()
            } else {
                decoded.uvs.as_slice().into()
            };

            return Ok(Some((
                decoded.positions.as_slice().into(),
                uvs,
                decoded.indices.as_slice().into(),
            )));
        }

        let Some(position) = self::index(&primitive["attributes"]["POSITION"]) else {
            return Ok(None);
        };
        let positions = self.floats(position)?;
        let count = positions.len() / 3;
        let uv = &primitive["attributes"][format!("TEXCOORD_{}", uv_set(self.json, primitive))];
        let uv = self::index(uv);
        let indices = self::index(&primitive["indices"]);
        // This use of the mesh: its vertices and indices, counted before any is made
        let index_count = match indices {
            Some(i) => self.indices(i)?.len(),
            None => count,
        };

        self.spend(count.saturating_mul(VALUES_PER_VERTEX).saturating_add(index_count))?;

        let uvs = match uv {
            Some(uv) => self.floats(uv)?,
            None => vec![0.0; count * 2].into(),
        };
        let indices = if let Some(i) = indices {
            self.indices(i)?
        } else {
            let n = u32::try_from(count).map_err(|_| "too many vertices")?;

            self.sequences
                .borrow_mut()
                .entry(count)
                .or_insert_with(|| (0..n).collect())
                .clone()
        };

        Ok(Some((positions, uvs, indices)))
    }

    /// Triangles (mode 4, the default), strips and fans of them (5, 6: made lists); points and lines are skipped
    fn primitive(
        &self,
        key: (usize, usize),
        primitive: &Value,
        world: &DMat4,
    ) -> Result<Option<(Primitive, Vec<DVec3>)>, String> {
        let mode = primitive["mode"].as_u64().unwrap_or(4);

        if !matches!(mode, 4..=6) {
            return Ok(None);
        }

        let Some((positions, uvs, indices)) = self.geometry(key, primitive)? else {
            return Ok(None);
        };
        let indices = if mode == 4 {
            indices
        } else {
            // Three indices a triangle where the strip or the fan had one
            self.spend(indices.len().saturating_mul(2))?;
            triangles(&indices, mode == 6).into()
        };
        let indices = if world.determinant() < 0.0 {
            wound_back(&indices)
        } else {
            indices
        };
        let count = positions.len() / 3;
        // The feature of each vertex: its feature ID set's (`feature_set`), else a b3dm's `_BATCHID`; not for Draco
        // primitives (their attributes are the decoder's)
        let set = feature_set(primitive);
        let set_attribute = set.and_then(|set| set["attribute"].as_u64());
        let attribute = set_attribute.map_or_else(|| "_BATCHID".to_owned(), |n| format!("_FEATURE_ID_{n}"));
        let features = match self::index(&primitive["attributes"][attribute]) {
            // Each vertex a feature of its own
            None if set.is_some() && set_attribute.is_none() && !is_draco(primitive) => {
                self.spend(count)?;

                Some(self.numbered(primitive, (0..count).map(|vertex| vertex as f32).collect()))
            }
            // One value a vertex, checked before they are decoded: a file could declare millions for each small
            // primitive
            Some(accessor)
                if !is_draco(primitive) && self::index(&self.json["accessors"][accessor]["count"]) == Some(count) =>
            {
                self.spend(count)?;

                Some(self.floats(accessor)?)
                    .filter(|f| f.len() == count)
                    .map(|f| self.numbered(primitive, f))
            }
            _ => None,
        };

        if !positions.len().is_multiple_of(3) || uvs.len() != count * 2 || indices.iter().any(|&i| i as usize >= count)
        {
            return Err("inconsistent glTF primitive".into());
        }

        let world_positions: Vec<DVec3> = positions
            .as_chunks::<3>()
            .0
            .iter()
            .map(|&[x, y, z]| world.transform_point3(DVec3::new(f64::from(x), f64::from(y), f64::from(z))))
            .collect();
        let base_color = &material(self.json, primitive)["pbrMetallicRoughness"]["baseColorTexture"];
        let texture = index(&base_color["index"]).map(|t| &self.json["textures"][t]);
        // Encoded once here rather than for each pixel: exact without an image; an image's texels, sRGB already, are
        // multiplied by it as they are, close to the linear product, a little
        // lighter in the dark (a few levels of 255)
        let [r, g, b, a] = base_color_factor(self.json, primitive);
        let color = [srgb_encoded(r), srgb_encoded(g), srgb_encoded(b), a].map(|c| c as f32);
        let transform = &base_color["extensions"]["KHR_texture_transform"];
        let uvs = if transform.is_object() {
            texture_transform(transform, &uvs)
        } else {
            uvs
        };
        // The KTX2 image first (transcoded by the workers), then the WebP one, else the plain one
        let image = texture.and_then(|texture| {
            let extension = |name: &str| index(&texture["extensions"][name]["source"]);
            let source = extension("KHR_texture_basisu")
                .or_else(|| extension(WEBP))
                .or_else(|| index(&texture["source"]))?;

            self.image(source)
        });

        Ok(Some((
            Primitive {
                positions: Vec::new(),
                uvs,
                indices,
                image,
                wrap: texture.map_or([Wrap::Clamp; 2], |texture| wrap(self.json, texture)),
                color,
                features,
                skin: None,
                morph: None,
            },
            world_positions,
        )))
    }

    /// The offsets of a primitive's morph targets (their `POSITION`s, x, y, z a vertex) in world axes (`world` without
    /// its translation), each of `count` vertices; empty without targets, a target without positions empty
    fn targets(&self, primitive: &Value, world: &DMat4, count: usize) -> Result<Vec<Vec<f32>>, String> {
        let list = primitive["targets"].as_array().map_or(&[][..], Vec::as_slice);

        // Those without positions too: each node using the mesh has its own list of them
        self.spend(list.len())?;

        list.iter()
            .map(|target| {
                let Some(accessor) = index(&target["POSITION"]) else {
                    return Ok(Vec::new());
                };

                self.spend(count * 3)?;

                let offsets = self.floats(accessor)?;

                if offsets.len() != count * 3 {
                    return Err("glTF morph target: positions not one a vertex".into());
                }

                Ok(offsets
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .flat_map(|d| {
                        world
                            .transform_vector3(DVec3::from(d.map(f64::from)))
                            .as_vec3()
                            .to_array()
                    })
                    .collect())
            })
            .collect()
    }

    /// A point primitive (mode 0): its positions, colors (`COLOR_0` times the material's base color, else that color,
    /// as the screen shows them) and normals, from the accessors or the Draco decoder
    fn points(
        &self,
        key: (usize, usize),
        primitive: &Value,
        world: &DMat4,
    ) -> Result<Option<(Points, Vec<DVec3>)>, String> {
        let attributes = &primitive["attributes"];
        let [positions, colors, normals]: [Rc<[f32]>; 3] = if is_draco(primitive) {
            let decoded = self.draco_geometry(key)?;

            self.spend((decoded.positions.len() / 3).saturating_mul(VALUES_PER_VERTEX))?;

            [
                decoded.positions.as_slice().into(),
                decoded.colors.as_slice().into(),
                decoded.normals.as_slice().into(),
            ]
        } else {
            let Some(position) = index(&attributes["POSITION"]) else {
                return Ok(None);
            };
            let positions = self.floats(position)?;

            self.spend((positions.len() / 3).saturating_mul(VALUES_PER_VERTEX))?;

            let optional = |name: &str| match index(&attributes[name]) {
                Some(a) => self.floats(a),
                None => Ok(Rc::from(Vec::new())),
            };

            let colors = match index(&attributes["COLOR_0"]) {
                Some(a) => self.colors(a)?,
                None => Rc::from(Vec::new()),
            };

            [positions, colors, optional("NORMAL")?]
        };
        let count = positions.len() / 3;
        let colored = colors.len() == count * 3 || colors.len() == count * 4;

        if !positions.len().is_multiple_of(3)
            || !(colors.is_empty() || colored)
            || !(normals.is_empty() || normals.len() == count * 3)
        {
            return Err("inconsistent glTF points".into());
        }

        let colors = point_colors(&colors, count, base_color_factor(self.json, primitive));
        let world_positions = positions
            .as_chunks::<3>()
            .0
            .iter()
            .map(|&p| world.transform_point3(DVec3::from(p.map(f64::from))))
            .collect();
        // The normals by the inverse transpose, square to their faces under a scale of its own on each axis; by the
        // matrix itself when it flattens the points
        let linear = DMat3::from_mat4(*world);
        let turn = if linear.determinant() == 0.0 {
            linear
        } else {
            linear.inverse().transpose()
        };
        let normals = normals
            .as_chunks::<3>()
            .0
            .iter()
            .map(|&n| {
                (turn * DVec3::from(n.map(f64::from)))
                    .normalize_or_zero()
                    .as_vec3()
                    .to_array()
            })
            .collect();

        Ok(Some((
            Points {
                positions: Vec::new(),
                colors,
                normals,
            },
            world_positions,
        )))
    }

    /// The geometry the caller's Draco decoder made for primitive `key` (its mesh and its index there)
    fn draco_geometry(&self, (mesh, index): (usize, usize)) -> Result<&draco::Geometry, String> {
        self.draco
            .iter()
            .find(|g| g.mesh == mesh && g.primitive == index)
            .ok_or_else(|| "Draco geometry not decoded (Draco needs the decoding workers)".into())
    }

    /// The splats of a primitive as stored: from its SPZ stream (inflated by the caller), or its accessors
    fn splats(&self, primitive: &Value) -> Result<Option<Stored>, String> {
        let Some(view) = splats::spz_view(primitive) else {
            return splats::from_accessors(self, primitive);
        };
        let stream = self
            .spz
            .iter()
            .find(|i| i.view == view)
            .ok_or("SPZ stream not inflated (splats need the decoding workers)")?;

        splats::from_spz(&stream.bytes, self).map(Some)
    }

    /// The bytes of a buffer view: a slice of the binary chunk, or decompressed (`EXT_meshopt_compression`)
    ///
    /// # Errors
    ///
    /// A view outside the binary chunk, or meshopt data that does not decode
    pub fn view(&self, index: usize) -> Result<ViewBytes<'a>, String> {
        if let Some(view) = self.views.borrow().get(&index) {
            return Ok(ViewBytes::Decoded(view.clone()));
        }

        let view = &self.json["bufferViews"][index];
        let ext = &view["extensions"]["EXT_meshopt_compression"];
        let field = |v: &Value, name: &str| self::index(&v[name]).ok_or(format!("buffer view without {name}"));

        if !ext.is_object() {
            if view["buffer"].as_u64().unwrap_or(0) != 0 {
                return Err("buffer view outside the binary chunk".into());
            }

            return slice(self.bin, offset(&view["byteOffset"])?, field(view, "byteLength")?)
                .map(ViewBytes::Stored)
                .ok_or_else(|| "buffer view out of the binary chunk".into());
        }
        if ext["buffer"].as_u64().unwrap_or(0) != 0 {
            return Err("meshopt data outside the binary chunk".into());
        }

        let (count, stride) = (field(ext, "count")?, field(ext, "byteStride")?);
        let length = field(view, "byteLength")?;

        // The decoded size is the view's
        if count.checked_mul(stride) != Some(length) {
            return Err("meshopt view of the wrong size".into());
        }
        self.bytes.spend(length)?;

        let decoded: Rc<[u8]> = meshopt::decode(&meshopt::View {
            data: slice(self.bin, offset(&ext["byteOffset"])?, field(ext, "byteLength")?)
                .ok_or("meshopt view out of the binary chunk")?,
            count,
            stride,
            mode: meshopt::Mode::parse(ext["mode"].as_str().unwrap_or(""))?,
            filter: meshopt::Filter::parse(ext["filter"].as_str())?,
        })?
        .into();

        self.views.borrow_mut().insert(index, decoded.clone());

        Ok(ViewBytes::Decoded(decoded))
    }

    /// An image of the glTF as its place in `Mesh::images`: added on its first use; None without its bytes
    fn image(&self, index: usize) -> Option<usize> {
        if let Some(k) = self.images.borrow().iter().position(|(i, _, _)| *i == index) {
            return Some(k);
        }

        let image = &self.json["images"][index];
        let bytes = self.copy(self::index(&image["bufferView"])?).ok()?;
        let mime = image["mimeType"].as_str().unwrap_or("image/jpeg").to_owned();
        let mut images = self.images.borrow_mut();

        images.push((index, bytes, mime));

        Some(images.len() - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A glTF binary of `json` and `bin`, each padded to four bytes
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

    /// Little-endian bytes of f32 values
    pub(crate) fn f32s(values: &[f32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    /// One triangle: positions (x, y, z) then uv in a buffer, its accessors and node given by `json`
    pub(crate) fn triangle(json: &Value, bin: &[u8]) -> Result<Mesh, String> {
        decode(&glb(json, bin), &DMat4::IDENTITY, &[], &[])
    }

    /// Vertex `i` of the first primitive, in the root's axes
    pub(crate) fn vertex(mesh: &Mesh, i: usize) -> DVec3 {
        let p = &mesh.primitives[0].positions[i * 3..i * 3 + 3];

        mesh.anchor + DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]))
    }

    #[test]
    fn cesium_rtc_is_read_for_the_caller() {
        // ContextCapture's tiles: required CESIUM_RTC, the positions around its center
        let bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
        let json = json!({
            "asset": {"version": "2.0"},
            "extensionsUsed": ["CESIUM_RTC"],
            "extensionsRequired": ["CESIUM_RTC"],
            "extensions": {"CESIUM_RTC": {"center": [4_190_237.0, 567_154.0, 4_759_047.0]}},
            "buffers": [{"byteLength": 36}],
            "bufferViews": [{"buffer": 0, "byteLength": 36}],
            "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
            "nodes": [{"mesh": 0}]
        });
        let (json, bin) = parse_glb(&glb(&json, &bin)).map(|(j, b)| (j, b.to_vec())).unwrap();
        let gltf = Gltf::new(&json, &bin, &[], &[]);

        assert_eq!(gltf.cesium_rtc(), DVec3::new(4_190_237.0, 567_154.0, 4_759_047.0));
        // Required, it does not stop the decoding: the positions as stored, the center the caller's
        assert!((vertex(&gltf.mesh(&DMat4::IDENTITY).unwrap(), 1) - DVec3::X).length() < 1e-6);
    }

    #[test]
    fn a_gltf_in_json_is_said_to_be_one() {
        let error = parse_glb(br#" {"asset": {"version": "2.0"}}"#).unwrap_err();

        assert!(error.contains(".gltf") && error.contains(".glb"), "{error}");
    }

    #[test]
    fn morph_targets_repeated_by_many_nodes_are_refused() {
        let bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
        // 4000 targets without positions, in each of 5000 nodes
        let json = json!({
            "asset": {"version": "2.0"},
            "buffers": [{"byteLength": 36}],
            "bufferViews": [{"buffer": 0, "byteLength": 36}],
            "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "targets": vec![json!({}); 4000]}]}],
            "nodes": vec![json!({"mesh": 0}); 5000]
        });

        assert_eq!(triangle(&json, &bin).err().as_deref(), Some("glTF too large"));
    }

    #[test]
    fn vertices_are_features_by_the_first_set_that_says_so() {
        let bin = [
            f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
            f32s(&[7.0, 7.0, 8.0]),
        ]
        .concat();
        let features = |sets: Value| {
            let json = json!({
                "asset": {"version": "2.0"},
                "buffers": [{"byteLength": 48}],
                "bufferViews": [
                    {"buffer": 0, "byteLength": 36},
                    {"buffer": 0, "byteOffset": 36, "byteLength": 12}
                ],
                "accessors": [
                    {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
                    {"bufferView": 1, "componentType": 5126, "count": 3, "type": "SCALAR"}
                ],
                "meshes": [{"primitives": [{
                    "attributes": {"POSITION": 0, "_FEATURE_ID_0": 1},
                    "extensions": {"EXT_mesh_features": {"featureIds": sets}}
                }]}],
                "nodes": [{"mesh": 0}]
            });

            triangle(&json, &bin).unwrap().primitives[0]
                .features
                .as_deref()
                .map(<[f32]>::to_vec)
        };
        let by_texture = json!({"featureCount": 2, "texture": {"index": 0}});

        assert_eq!(features(json!([{"featureCount": 3}])), Some(vec![0.0, 1.0, 2.0]));
        assert_eq!(
            features(json!([by_texture, {"featureCount": 2, "attribute": 0}])),
            Some(vec![7.0, 7.0, 8.0])
        );
        assert_eq!(features(json!([by_texture])), None);
    }

    #[test]
    fn a_point_s_normal_stays_square_to_its_face_under_an_uneven_scale() {
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let bin = f32s(&[0.0, 0.0, 0.0, h, h, 0.0]);
        let json = json!({
            "asset": {"version": "2.0"},
            "buffers": [{"byteLength": 24}],
            "bufferViews": [{"buffer": 0, "byteLength": 24}],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 1, "type": "VEC3"},
                {"bufferView": 0, "byteOffset": 12, "componentType": 5126, "count": 1, "type": "VEC3"}
            ],
            "meshes": [{"primitives": [{"mode": 0, "attributes": {"POSITION": 0, "NORMAL": 1}}]}],
            "nodes": [{"mesh": 0, "scale": [2.0, 1.0, 1.0]}]
        });
        let mesh = triangle(&json, &bin).unwrap();
        let normal = mesh.points[0].normals[0];

        assert!(
            (normal[0] - 0.447_213_6).abs() < 1e-5 && (normal[1] - 0.894_427_2).abs() < 1e-5,
            "{normal:?}"
        );
    }

    #[test]
    fn interleaved_attributes_follow_the_byte_stride() {
        // x y z u v per vertex, 20 bytes apart
        let bin = f32s(&[
            0.0, 0.0, 0.0, 0.1, 0.2, //
            1.0, 0.0, 0.0, 0.3, 0.4, //
            0.0, 1.0, 0.0, 0.5, 0.6,
        ]);
        let json = json!({
            "asset": {"version": "2.0"},
            "buffers": [{"byteLength": 60}],
            "bufferViews": [{"buffer": 0, "byteLength": 60, "byteStride": 20}],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 0, "byteOffset": 12, "componentType": 5126, "count": 3, "type": "VEC2"}
            ],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "TEXCOORD_0": 1}}]}],
            "nodes": [{"mesh": 0}]
        });
        let mesh = triangle(&json, &bin).unwrap();
        let p = &mesh.primitives[0];

        assert_eq!(*p.uvs, [0.1, 0.2, 0.3, 0.4, 0.5, 0.6]);
        assert_eq!(*p.indices, [0, 1, 2]);
        assert!((vertex(&mesh, 1) - DVec3::X).length() < 1e-6);

        // A stride smaller than an element is refused
        let mut bad = json;

        bad["bufferViews"][0]["byteStride"] = json!(8);
        assert!(triangle(&bad, &bin).is_err());
    }

    #[test]
    fn the_texture_coordinate_set_of_the_material_is_used() {
        let mut bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);

        bin.extend(f32s(&[9.0; 6]));
        bin.extend(f32s(&[0.0, 0.0, 1.0, 0.0, 0.0, 1.0]));

        let json = json!({
            "asset": {"version": "2.0"},
            "buffers": [{"byteLength": 84}],
            "bufferViews": [
                {"buffer": 0, "byteLength": 36},
                {"buffer": 0, "byteOffset": 36, "byteLength": 24},
                {"buffer": 0, "byteOffset": 60, "byteLength": 24}
            ],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC2"},
                {"bufferView": 2, "componentType": 5126, "count": 3, "type": "VEC2"}
            ],
            "materials": [{"pbrMetallicRoughness": {"baseColorTexture": {"index": 0, "texCoord": 1}}}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "TEXCOORD_0": 1, "TEXCOORD_1": 2}, "material": 0}]}],
            "nodes": [{"mesh": 0}]
        });

        assert_eq!(
            *triangle(&json, &bin).unwrap().primitives[0].uvs,
            [0.0, 0.0, 1.0, 0.0, 0.0, 1.0]
        );
    }

    #[test]
    fn a_texture_repeats_unless_its_sampler_says_otherwise() {
        let bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
        let wrap = |texture: Value, sampler: Value| {
            let json = json!({
                "asset": {"version": "2.0"},
                "buffers": [{"byteLength": 36}],
                "bufferViews": [{"buffer": 0, "byteLength": 36}],
                "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}],
                "samplers": [{"wrapS": 33071, "wrapT": 33071}, sampler],
                "textures": [texture],
                "materials": [{"pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}}],
                "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "material": 0}]}],
                "nodes": [{"mesh": 0}]
            });

            triangle(&json, &bin).unwrap().primitives[0].wrap
        };
        let sampled = |sampler: Value| wrap(json!({"sampler": 1}), sampler);

        assert_eq!(wrap(json!({}), json!({})), [Wrap::Repeat; 2], "no sampler");
        assert_eq!(sampled(json!({})), [Wrap::Repeat; 2], "a sampler without modes");
        assert_eq!(
            sampled(json!({"wrapS": 33071, "wrapT": 33648})),
            [Wrap::Clamp, Wrap::Mirror]
        );
        assert_eq!(
            sampled(json!({"wrapS": 10497, "wrapT": 33071})),
            [Wrap::Repeat, Wrap::Clamp]
        );
        assert_eq!(
            sampled(json!({"wrapS": 1})),
            [Wrap::Repeat; 2],
            "a mode glTF does not have"
        );
    }

    #[test]
    fn the_base_color_of_the_material_is_encoded_as_the_screen_shows_it() {
        let bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
        let mut json = json!({
            "asset": {"version": "2.0"},
            "buffers": [{"byteLength": 36}],
            "bufferViews": [{"buffer": 0, "byteLength": 36}],
            "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}],
            "materials": [{"pbrMetallicRoughness": {"baseColorFactor": [0.8, 0.1, 0.2, 0.5]}}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "material": 0}]}],
            "nodes": [{"mesh": 0}]
        });

        // The factor is linear (glTF 2.0, 3.9.2), its alpha a coverage: linear 0.8, 0.1 and 0.2 are sRGB 231, 89 and
        // 124
        let bytes = |json: &Value| {
            triangle(json, &bin).unwrap().primitives[0]
                .color
                .map(|c| (c * 255.0).round() as u8)
        };

        assert_eq!(bytes(&json), [231, 89, 124, 128]);
        // Without material, or a factor of the wrong size: white; out of range: clamped
        json["meshes"][0]["primitives"][0]["material"] = Value::Null;
        assert_eq!(triangle(&json, &bin).unwrap().primitives[0].color, [1.0; 4]);
        json["meshes"][0]["primitives"][0]["material"] = json!(0);
        json["materials"][0]["pbrMetallicRoughness"]["baseColorFactor"] = json!([0.5, 0.5]);
        assert_eq!(triangle(&json, &bin).unwrap().primitives[0].color, [1.0; 4]);
        json["materials"][0]["pbrMetallicRoughness"]["baseColorFactor"] = json!([2.0, -1.0, 0.5, 1.0]);
        assert_eq!(bytes(&json), [255, 0, 188, 255]);
    }

    /// The one-triangle tile of the tests below, with `nodes` and `scenes` given
    fn with_nodes(nodes: &Value, scenes: Option<&Value>) -> Result<Mesh, String> {
        let bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
        let mut json = json!({
            "asset": {"version": "2.0"},
            "buffers": [{"byteLength": 36}],
            "bufferViews": [{"buffer": 0, "byteLength": 36}],
            "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
            "nodes": nodes
        });

        if let Some(scenes) = scenes {
            json["scenes"] = scenes.clone();
        }

        triangle(&json, &bin)
    }

    #[test]
    fn node_transforms_of_the_wrong_size_are_errors() {
        assert!(with_nodes(&json!([{"mesh": 0, "translation": [1.0, 2.0]}]), None).is_err());
        assert!(with_nodes(&json!([{"mesh": 0, "rotation": [0.0, 0.0, 1.0]}]), None).is_err());
        assert!(with_nodes(&json!([{"mesh": 0, "scale": "big"}]), None).is_err());
        assert!(with_nodes(&json!([{"mesh": 0, "matrix": vec![1.0; 15]}]), None).is_err());

        let moved = with_nodes(&json!([{"mesh": 0, "translation": [10.0, 0.0, 0.0]}]), None).unwrap();

        assert!((moved.anchor.x - 10.5).abs() < 1e-9);
    }

    #[test]
    fn a_mirrored_node_s_triangles_are_wound_back() {
        // glTF 2.0, 3.7.4: a negative determinant of the node's global transform turns the winding round
        let indices = |nodes: &Value| with_nodes(nodes, None).unwrap().primitives[0].indices.to_vec();

        assert_eq!(indices(&json!([{"mesh": 0, "scale": [-1.0, 1.0, 1.0]}])), [0, 2, 1]);
        assert_eq!(indices(&json!([{"mesh": 0, "scale": [-1.0, -1.0, 1.0]}])), [0, 1, 2]);
        // Mirrored by its parent and again by itself: not mirrored
        assert_eq!(
            indices(&json!([
                {"children": [1], "scale": [1.0, 1.0, -1.0]},
                {"mesh": 0, "scale": [-1.0, 1.0, 1.0]}
            ])),
            [0, 1, 2]
        );
    }

    #[test]
    fn a_file_that_requires_its_webp_textures_and_its_features_is_read() {
        // Positions, a feature a vertex, the image's bytes
        let mut bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 7.0, 7.0, 7.0]);

        bin.extend(b"RIFF");

        let extensions = ["EXT_texture_webp", "EXT_mesh_features", "EXT_structural_metadata"];
        let json = json!({
            "asset": {"version": "2.0"},
            "extensionsUsed": extensions,
            "extensionsRequired": extensions,
            "buffers": [{"byteLength": 52}],
            "bufferViews": [
                {"buffer": 0, "byteLength": 36},
                {"buffer": 0, "byteOffset": 36, "byteLength": 12},
                {"buffer": 0, "byteOffset": 48, "byteLength": 4}
            ],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 1, "componentType": 5126, "count": 3, "type": "SCALAR"}
            ],
            "images": [{"bufferView": 2, "mimeType": "image/webp"}],
            "textures": [{"extensions": {"EXT_texture_webp": {"source": 0}}}],
            "materials": [{"pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}}],
            "meshes": [{"primitives": [{
                "attributes": {"POSITION": 0, "_FEATURE_ID_0": 1},
                "material": 0,
                "extensions": {"EXT_mesh_features": {"featureIds": [{"featureCount": 8, "attribute": 0}]}}
            }]}],
            "nodes": [{"mesh": 0}]
        });
        let mesh = triangle(&json, &bin).unwrap();
        let primitive = &mesh.primitives[0];

        assert_eq!(mesh.image(primitive), Some((&b"RIFF"[..], "image/webp")));
        assert_eq!(primitive.features.as_deref(), Some(&[7.0; 3][..]));
    }

    #[test]
    fn node_graphs_neither_hang_nor_overflow() {
        // A cycle
        assert!(
            with_nodes(
                &json!([{"mesh": 0, "children": [1]}, {"children": [0]}]),
                Some(&json!([{"nodes": [0]}]))
            )
            .is_err()
        );

        // 40 levels, each node holding the next twice: 2^40 paths
        let nodes: Vec<Value> = (0..40)
            .map(|i| json!({"mesh": 0, "children": [i + 1, i + 1]}))
            .collect();

        assert!(with_nodes(&json!(nodes), Some(&json!([{"nodes": [0]}]))).is_err());

        // Without scenes, the roots are the nodes no other holds: a child is not drawn twice
        let mesh = with_nodes(&json!([{"children": [1]}, {"mesh": 0}]), None).unwrap();

        assert_eq!(mesh.primitives.len(), 1);
    }

    #[test]
    fn huge_counts_are_errors_not_allocations() {
        let bin = f32s(&[0.0; 9]);

        for count in [u64::from(u32::MAX), u64::MAX, 1 << 40, 4] {
            let json = json!({
                "asset": {"version": "2.0"},
                "buffers": [{"byteLength": 36}],
                "bufferViews": [{"buffer": 0, "byteLength": 36, "byteStride": 12}],
                "accessors": [{"bufferView": 0, "componentType": 5126, "count": count, "type": "VEC3"}],
                "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
                "nodes": [{"mesh": 0}]
            });

            assert!(triangle(&json, &bin).is_err(), "{count}");

            let mut no_view = json;

            no_view["accessors"][0].as_object_mut().unwrap().remove("bufferView");
            assert!(triangle(&no_view, &bin).is_err() || count == 4, "{count}");
        }
    }

    #[test]
    fn instances_share_their_accessors_and_images() {
        // One textured mesh used by three nodes, moved apart; the image bytes after the positions and uv
        let mut bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);

        bin.extend(f32s(&[0.0, 0.0, 1.0, 0.0, 0.0, 1.0]));
        bin.extend([0xFF, 0xD8, 0xFF, 0xE0]);

        let json = json!({
            "asset": {"version": "2.0"},
            "buffers": [{"byteLength": 64}],
            "bufferViews": [
                {"buffer": 0, "byteLength": 36},
                {"buffer": 0, "byteOffset": 36, "byteLength": 24},
                {"buffer": 0, "byteOffset": 60, "byteLength": 4}
            ],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC2"}
            ],
            "images": [{"bufferView": 2, "mimeType": "image/jpeg"}],
            "textures": [{"source": 0}],
            "materials": [{"pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "TEXCOORD_0": 1}, "material": 0}]}],
            "nodes": [
                {"mesh": 0},
                {"mesh": 0, "translation": [5.0, 0.0, 0.0]},
                {"mesh": 0, "translation": [10.0, 0.0, 0.0]}
            ]
        });
        let mesh = triangle(&json, &bin).unwrap();
        let [a, b, c] = &mesh.primitives[..] else {
            panic!("three primitives expected");
        };

        assert!(Rc::ptr_eq(&a.uvs, &b.uvs) && Rc::ptr_eq(&a.uvs, &c.uvs));
        assert!(Rc::ptr_eq(&a.indices, &c.indices));
        assert_ne!(a.positions, c.positions);
        // The image once, its bytes those of its buffer view
        assert_eq!(mesh.images.len(), 1);
        assert_eq!((a.image, b.image, c.image), (Some(0), Some(0), Some(0)));
        assert_eq!(mesh.image(b).unwrap(), (&[0xFF, 0xD8, 0xFF, 0xE0][..], "image/jpeg"));
    }

    #[test]
    fn points_without_colors_take_the_base_color() {
        let bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        let mut json = json!({
            "asset": {"version": "2.0"},
            "buffers": [{"byteLength": 24}],
            "bufferViews": [{"buffer": 0, "byteLength": 24}],
            "accessors": [{"bufferView": 0, "componentType": 5126, "count": 2, "type": "VEC3"}],
            "materials": [{"pbrMetallicRoughness": {"baseColorFactor": [1.0, 0.5, 0.0, 1.0]}}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "mode": 0, "material": 0}]}],
            "nodes": [{"mesh": 0}]
        });
        let mesh = triangle(&json, &bin).unwrap();

        assert_eq!(mesh.points[0].colors, [[255, 188, 0, 255]; 2]);
        assert_eq!(mesh.points[0].normals.len(), 0);
        // Colors of the wrong count: an error
        json["accessors"]
            .as_array_mut()
            .unwrap()
            .push(json!({"bufferView": 0, "componentType": 5126, "count": 1, "type": "VEC3"}));
        json["meshes"][0]["primitives"][0]["attributes"]["COLOR_0"] = json!(1);
        assert!(triangle(&json, &bin).is_err());
        // Lines and strips are left out
        json["meshes"][0]["primitives"][0]["mode"] = json!(1);

        let mesh = triangle(&json, &bin).unwrap();

        assert!(mesh.points.is_empty() && mesh.primitives.is_empty());
    }

    #[test]
    fn point_colors_are_linear_and_multiplied_by_the_base_color() {
        // Linear 0.5 is sRGB 188, a quarter 137; the alpha is not encoded
        assert_eq!(
            point_colors(&[1.0, 0.5, 0.0, 0.5, 0.5, 1.0], 2, [1.0, 0.5, 1.0, 1.0]),
            [[255, 137, 0, 255], [188, 137, 255, 255]]
        );
        assert_eq!(point_colors(&[1.0, 1.0, 1.0, 0.5], 1, [1.0; 4]), [[255, 255, 255, 128]]);

        // Every byte within one level of its exact encoding, the dark ones included
        for byte in 0..=255u8 {
            let linear = f32::from(byte) / 255.0;
            let exact = srgb_encoded(f64::from(linear)) * 255.0;
            let [r, ..] = point_colors(&[linear; 3], 1, [1.0; 4])[0];

            assert!((f64::from(r) - exact).abs() < 1.0, "{byte}: {r}, exact {exact}");
        }
    }

    #[test]
    fn draco_points_come_from_the_decoder() {
        let bin = [0u8; 8];
        let json = json!({
            "asset": {"version": "2.0"},
            "extensionsUsed": ["KHR_draco_mesh_compression"],
            "buffers": [{"byteLength": 8}],
            "bufferViews": [{"buffer": 0, "byteLength": 8}],
            "accessors": [
                {"componentType": 5126, "count": 2, "type": "VEC3"},
                {"componentType": 5121, "normalized": true, "count": 2, "type": "VEC3"}
            ],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "COLOR_0": 1}, "mode": 0, "extensions": {
                "KHR_draco_mesh_compression": {"bufferView": 0, "attributes": {"POSITION": 3, "COLOR_0": 5}}
            }}]}],
            "nodes": [{"mesh": 0}]
        });
        let bytes = glb(&json, &bin);
        let requests = {
            let (json, bin) = parse_glb(&bytes).unwrap();
            Gltf::new(&json, bin, &[], &[]).draco_requests().unwrap()
        };
        let r = &requests[0];

        assert!(r.points);
        assert_eq!((r.position, r.color, r.normal, r.uv), (3, Some(5), None, None));

        let geometry = draco::Geometry {
            positions: vec![0.0, 0.0, 0.0, 2.0, 0.0, 0.0],
            colors: vec![1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            ..draco::Geometry::default()
        };
        let mesh = decode(&bytes, &DMat4::IDENTITY, &[geometry], &[]).unwrap();

        assert_eq!(mesh.points[0].colors, [[255, 0, 0, 255], [0, 255, 0, 255]]);
        assert!((mesh.anchor - DVec3::X).length() < 1e-9);
    }

    #[test]
    fn values_read_again_count_against_one_budget() {
        // One accessor without buffer view, under the per-accessor cap, used by many primitives of many nodes: a
        // few hundred bytes asking for gigabytes, an error before
        let primitives: Vec<Value> = (0..64).map(|_| json!({"attributes": {"POSITION": 0}})).collect();
        let nodes: Vec<Value> = (0..64).map(|_| json!({"mesh": 0})).collect();
        let json = json!({
            "asset": {"version": "2.0"},
            "accessors": [{"componentType": 5126, "count": 1_000_000, "type": "VEC3"}],
            "meshes": [{"primitives": primitives}],
            "nodes": nodes
        });
        let bytes = glb(&json, &[]);

        assert!(bytes.len() < 4096);
        assert_eq!(
            decode(&bytes, &DMat4::IDENTITY, &[], &[]).err().as_deref(),
            Some("glTF too large")
        );

        // The same accessor once fits
        let mut once = json;

        once["meshes"][0]["primitives"] = json!([{"attributes": {"POSITION": 0}}]);
        once["nodes"] = json!([{"mesh": 0}]);
        assert!(triangle(&once, &[]).is_ok());
    }

    #[test]
    #[cfg(feature = "animation")]
    fn morph_targets_follow_their_weights_or_rest_at_theirs() {
        // A triangle whose third vertex a target raises a metre along z; its mesh's weight at rest a quarter; a clip
        // taking the weight from 0 to 1 over a second
        let mut bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);

        bin.extend(f32s(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0]));
        bin.extend(f32s(&[0.0, 1.0]));
        bin.extend(f32s(&[0.0, 1.0]));

        let mut json = json!({
            "asset": {"version": "2.0"},
            "buffers": [{"byteLength": bin.len()}],
            "bufferViews": [
                {"buffer": 0, "byteLength": 36},
                {"buffer": 0, "byteOffset": 36, "byteLength": 36},
                {"buffer": 0, "byteOffset": 72, "byteLength": 8},
                {"buffer": 0, "byteOffset": 80, "byteLength": 8}
            ],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 2, "componentType": 5126, "count": 2, "type": "SCALAR"},
                {"bufferView": 3, "componentType": 5126, "count": 2, "type": "SCALAR"}
            ],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "targets": [{"POSITION": 1}]}], "weights": [0.25]}],
            "nodes": [{"mesh": 0}],
            "scenes": [{"nodes": [0]}],
            "animations": [{
                "samplers": [{"input": 2, "output": 3}],
                "channels": [{"sampler": 0, "target": {"node": 0, "path": "weights"}}]
            }]
        });
        let mesh = triangle(&json, &bin).unwrap();
        let rig = mesh.rig.as_ref().unwrap();
        let morph = mesh.primitives[0].morph.as_ref().unwrap();
        let mut weights = Vec::new();

        // The positions at rest, the target's offset kept for the engine; its weight at the clip's time
        assert!((vertex(&mesh, 2) - vertex(&mesh, 0) - DVec3::Y).length() < 1e-6);
        assert_eq!(morph.offsets, vec![vec![0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0]]);
        crate::scene::rig::weights(rig, None, 0.0, &mut weights);
        assert_eq!(weights[morph.set as usize], vec![0.25]);
        crate::scene::rig::weights(rig, Some(0), 0.5, &mut weights);
        assert_eq!(weights[morph.set as usize], vec![0.5]);

        // Without animations: the weight at rest applied to the positions, no targets kept
        json.as_object_mut().unwrap().remove("animations");

        let mesh = triangle(&json, &bin).unwrap();

        assert!(mesh.primitives[0].morph.is_none());
        assert!((vertex(&mesh, 2) - vertex(&mesh, 0) - DVec3::new(0.0, 1.0, 0.25)).length() < 1e-6);
    }

    #[test]
    #[cfg(feature = "animation")]
    fn a_skinned_model_with_animations_has_a_rig_posing_its_vertices() {
        // A triangle (its third vertex a metre up y) on two joints: the root, and its child a metre up, which holds the
        // third vertex; a clip turning the root a quarter about z a second
        let turn = |k: f32| {
            let (s, c) = (k * std::f32::consts::FRAC_PI_4).sin_cos();

            [0.0, 0.0, s, c]
        };
        let mut bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);

        bin.extend([0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0]);
        bin.extend(f32s(&[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]));
        bin.extend(f32s(&DMat4::IDENTITY.as_mat4().to_cols_array()));
        bin.extend(f32s(&glam::Mat4::from_translation(glam::Vec3::NEG_Y).to_cols_array()));
        bin.extend(f32s(&[0.0, 1.0, 2.0]));
        bin.extend(f32s(&[turn(0.0), turn(1.0), turn(2.0)].concat()));

        let json = json!({
            "asset": {"version": "2.0"},
            "buffers": [{"byteLength": bin.len()}],
            "bufferViews": [
                {"buffer": 0, "byteLength": 36},
                {"buffer": 0, "byteOffset": 36, "byteLength": 12},
                {"buffer": 0, "byteOffset": 48, "byteLength": 48},
                {"buffer": 0, "byteOffset": 96, "byteLength": 128},
                {"buffer": 0, "byteOffset": 224, "byteLength": 12},
                {"buffer": 0, "byteOffset": 236, "byteLength": 48}
            ],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 1, "componentType": 5121, "count": 3, "type": "VEC4"},
                {"bufferView": 2, "componentType": 5126, "count": 3, "type": "VEC4"},
                {"bufferView": 3, "componentType": 5126, "count": 2, "type": "MAT4"},
                {"bufferView": 4, "componentType": 5126, "count": 3, "type": "SCALAR"},
                {"bufferView": 5, "componentType": 5126, "count": 3, "type": "VEC4"}
            ],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "JOINTS_0": 1, "WEIGHTS_0": 2}}]}],
            "skins": [{"joints": [1, 2], "inverseBindMatrices": 3}],
            "nodes": [{"mesh": 0, "skin": 0}, {"children": [2]}, {"translation": [0.0, 1.0, 0.0]}],
            "scenes": [{"nodes": [0, 1]}],
            "animations": [{
                "name": "Turn",
                "samplers": [{"input": 4, "output": 5}],
                "channels": [{"sampler": 0, "target": {"node": 1, "path": "rotation"}}]
            }]
        });
        let mesh = triangle(&json, &bin).unwrap();
        let rig = mesh.rig.as_ref().unwrap();
        let p = &mesh.primitives[0];
        let skin = p.skin.as_ref().unwrap();
        let posed = |palette: &[[f32; 12]], i: usize| {
            let r = glam::Vec3::from_slice(&p.positions[i * 3..i * 3 + 3]);
            let ([j, ..], _) = skin[i];
            let m = palette[usize::from(j)];

            glam::Vec3::new(
                m[0] * r.x + m[1] * r.y + m[2] * r.z + m[3],
                m[4] * r.x + m[5] * r.y + m[6] * r.z + m[7],
                m[8] * r.x + m[9] * r.y + m[10] * r.z + m[11],
            ) - r
        };
        let mut palette = Vec::new();

        assert_eq!(rig.clips().collect::<Vec<_>>(), ["Turn"]);
        assert_eq!(rig.joints(), 2);
        assert_eq!(skin[2].0[0], 1);
        // At rest, nothing moves; a quarter turn about the root: its vertex stays, the third goes √2 away
        crate::scene::rig::pose(rig, None, 0.0, &mut palette);
        assert!((0..3).all(|i| posed(&palette, i).length() < 1e-5));
        crate::scene::rig::pose(rig, rig.clip("Turn"), 1.0, &mut palette);
        assert!(posed(&palette, 0).length() < 1e-5);
        assert!((posed(&palette, 2).length() - std::f32::consts::SQRT_2).abs() < 1e-4);

        // Without animations: no rig, no skins
        let mut still = json;

        still["animations"] = json!([]);

        let mesh = triangle(&still, &bin).unwrap();

        assert!(mesh.rig.is_none() && mesh.primitives[0].skin.is_none());
    }

    #[test]
    #[cfg(feature = "animation")]
    fn a_mirrored_node_turned_by_a_clip_as_it_rests_does_not_move() {
        let turned = [
            0.0,
            0.0,
            std::f32::consts::FRAC_1_SQRT_2,
            std::f32::consts::FRAC_1_SQRT_2,
        ];
        let mut bin = f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);

        bin.extend(f32s(&[0.0, 1.0]));
        bin.extend(f32s(&[turned, turned].concat()));

        let moved = |scale: [f32; 3]| {
            let json = json!({
                "asset": {"version": "2.0"},
                "buffers": [{"byteLength": bin.len()}],
                "bufferViews": [
                    {"buffer": 0, "byteLength": 36},
                    {"buffer": 0, "byteOffset": 36, "byteLength": 8},
                    {"buffer": 0, "byteOffset": 44, "byteLength": 32}
                ],
                "accessors": [
                    {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
                    {"bufferView": 1, "componentType": 5126, "count": 2, "type": "SCALAR"},
                    {"bufferView": 2, "componentType": 5126, "count": 2, "type": "VEC4"}
                ],
                "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
                "nodes": [{"mesh": 0, "rotation": turned, "scale": scale}],
                "scenes": [{"nodes": [0]}],
                "animations": [{
                    "name": "Still",
                    "samplers": [{"input": 1, "output": 2}],
                    "channels": [{"sampler": 0, "target": {"node": 0, "path": "rotation"}}]
                }]
            });
            let mesh = triangle(&json, &bin).unwrap();
            let rig = mesh.rig.as_ref().unwrap();
            let mut palette = Vec::new();

            crate::scene::rig::pose(rig, rig.clip("Still"), 0.5, &mut palette);
            // The vertices at rest are already placed: the clip changes nothing, so the pose is the identity
            let identity = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];

            palette[0]
                .iter()
                .zip(identity)
                .map(|(m, i): (&f32, f32)| (m - i).abs())
                .fold(0.0, f32::max)
        };

        assert!(moved([1.0, 1.0, 1.0]) < 1e-5);
        assert!(moved([1.0, -1.0, 1.0]) < 1e-5, "mirrored on y");
        assert!(moved([-1.0, -1.0, 1.0]) < 1e-5, "mirrored on x and y");
    }

    #[test]
    fn strips_and_fans_are_triangles() {
        // A strip of four: two triangles, the second turned round; a fan of four: two around the first
        assert_eq!(super::triangles(&[0, 1, 2, 3], false), [0, 1, 2, 2, 1, 3]);
        assert_eq!(super::triangles(&[0, 1, 2, 3], true), [0, 1, 2, 0, 2, 3]);
        assert_eq!(super::triangles(&[0, 1], true), Vec::<u32>::new());
    }
}
