//! The 3D Tiles module (`isard_tiles3d_bg.wasm`): what the decoding workers run on a tile's content, apart from the
//! engines. The tile decoded into typed arrays ready for the GPU, transferred to the main thread without a copy; its
//! Draco primitives listed for the Draco module first, its SPZ streams for the page's gzip.

use crate::decode;
use glam::DMat4;
use isard_graphic_engine::formats::gltf::{Inflated, Primitive};
use isard_graphic_engine::formats::{draco, texture};
use js_sys::{Array, Float32Array, Float64Array, Object, Reflect, Uint8Array, Uint16Array, Uint32Array};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r#"
/**
 * A primitive of a tile decoded by `decodeTile`: vertices x, y, z, u, v around the anchor; the image still encoded,
 * the same array for the primitives sharing it
 */
export interface EncodedPrimitive {
  /** x, y, z, u, v a vertex (f32); quantized, three words a vertex (`EncodedTile.quantization`) */
  vertices: Float32Array<ArrayBuffer> | Uint32Array<ArrayBuffer>;
  /** In 16 bits where the vertices fit (fewer than 65,536) */
  indices: Uint16Array<ArrayBuffer> | Uint32Array<ArrayBuffer>;
  image?: Uint8Array<ArrayBuffer>;
  mime?: string;
  /** Base color factor of its material (RGBA 0-1), when not white */
  color?: Float32Array<ArrayBuffer>;
  /** The feature of each vertex (`EncodedTile.properties` index them), when the tile has features */
  features?: Float32Array<ArrayBuffer>;
  /** The skin of each vertex, 20 bytes: its four palette entries (u16), their weights (unorm16), its feature (f32);
   * in a model with animations */
  skin?: Uint8Array<ArrayBuffer>;
  /** Its morph targets' offsets, x, y, z a vertex, target after target; in a model whose clips move their weights */
  morph?: Float32Array<ArrayBuffer>;
  /** Their set of weights in the rig (`Rig::weights`) */
  morphSet?: number;
}

/** A tile decoded by `decodeTile` */
export interface EncodedTile {
  /** ECEF origin of the vertices (metres) */
  anchor: Float64Array<ArrayBuffer>;
  /** Decoded quantized: the box its primitives' positions are in and their texture coordinates' range (min x, y, z,
   * the steps, min u, v, their range), each primitive's vertices three words */
  quantization?: Float32Array<ArrayBuffer>;
  primitives: EncodedPrimitive[];
  /** Its points (`.pnts`, glTF points), 20 bytes a vertex: x, y, z (f32) around the anchor, RGB, a normal */
  points: Uint8Array<ArrayBuffer>[];
  /** Its Gaussian splats, 32 bytes each: x, y, z (f32) around the anchor, RGBA, the covariance in six half floats */
  splats: Uint8Array<ArrayBuffer>[];
  /** The properties of its features, one object per feature */
  properties?: Record<string, unknown>[];
  /** Its animations (nodes, palette, clips), as bytes for the engine */
  rig?: Uint8Array<ArrayBuffer>;
}

/**
 * A texture compressed for the GPU, transcoded (KTX2 / Basis Universal) or encoded (`compressImage`): a WebGL
 * internal format and its mip levels
 */
export interface CompressedTexture {
  /** WebGL internal format (compressed, or RGBA8 for a KTX2 image when the GPU supports none of the targets) */
  format: number;
  levels: { width: number; height: number; data: Uint8Array<ArrayBuffer> }[];
}

/**
 * A primitive ready for the GPU: its image decoded (bitmap) or transcoded (texture); primitives given the same bitmap
 * or texture object share one GPU texture
 */
export interface DecodedPrimitive {
  vertices: Float32Array<ArrayBuffer> | Uint32Array<ArrayBuffer>;
  /** In 16 bits where the vertices fit (fewer than 65,536) */
  indices: Uint16Array<ArrayBuffer> | Uint32Array<ArrayBuffer>;
  bitmap: ImageBitmap | null;
  texture?: CompressedTexture;
  /** Base color factor of its material (RGBA 0-1), when not white */
  color?: Float32Array<ArrayBuffer>;
  /** The feature of each vertex, when the tile has features */
  features?: Float32Array<ArrayBuffer>;
  /** The skin of each vertex (`EncodedPrimitive.skin`) */
  skin?: Uint8Array<ArrayBuffer>;
  /** Its morph targets' offsets and their set of weights (`EncodedPrimitive.morph`, `morphSet`) */
  morph?: Float32Array<ArrayBuffer>;
  morphSet?: number;
}

/**
 * A Draco-compressed primitive of a tile (`KHR_draco_mesh_compression`), or its points
 * (`3DTILES_draco_point_compression`), to decode with the Draco module
 */
export interface DracoRequest {
  mesh: number;
  primitive: number;
  data: Uint8Array<ArrayBuffer>;
  /** Draco attribute ids */
  position: number;
  uv?: number;
  color?: number;
  normal?: number;
  /** A point cloud: no triangles */
  points?: boolean;
}

/** The Draco module's output for a request: positions, uv, colors and normals as stored, triangles (not for points) */
export interface DracoGeometry {
  mesh: number;
  primitive: number;
  positions: Float32Array;
  uvs?: Float32Array;
  indices?: Uint32Array;
  colors?: Float32Array;
  normals?: Float32Array;
}

/** Compressed texture formats supported by the GPU */
export interface TextureFormats {
  astc: boolean;
  bptc: boolean;
  etc: boolean;
  s3tc: boolean;
}

/** A tile ready for the GPU, as the decoding workers deliver it */
export interface DecodedTile {
  anchor: Float64Array<ArrayBuffer>;
  /** Its primitives' vertices quantized in this box and range (`EncodedTile.quantization`) */
  quantization?: Float32Array<ArrayBuffer>;
  primitives: DecodedPrimitive[];
  /** Its points' vertices (`EncodedTile.points`) */
  points?: Uint8Array<ArrayBuffer>[];
  /** The properties of its features (`EncodedTile.properties`) */
  properties?: Record<string, unknown>[];
}

/** What the engine expects from a pool of decoding workers (`Engine.setTileLoader`) */
export interface TileLoaderLike {
  /**
   * `reload`: bypass the HTTP cache (the tile failed before: the cache may hold the error); `priority`: the Fetch
   * Priority for the download (the first tiles in view of a frame are urgent); `quantized`: its vertices quantized
   * (`decodeTile`), a 3D Tiles layer's tile (a model keeps f32); `compressed`: its opaque images compressed for the
   * GPU (`compressImage`), a 3D Tiles layer's unless its `compressTextures` is false
   */
  load(
    id: number,
    url: string,
    transform: Float64Array,
    yUp: boolean,
    reload: boolean,
    priority?: 'high' | 'low',
    quantized?: boolean,
    compressed?: boolean,
  ): Promise<DecodedTile>;
  abort(id: number): void;
  /**
   * The points of a COPC node: its LAZ chunk (`size` bytes at `offset` of the file at `url`, a range request), the
   * data of the file's LAZ VLR, its layout (format, record length, scale, offset), the grid positioning its points
   * and its point count; resolves with its vertices (20 bytes each, see `EncodedTile.points`)
   */
  loadPoints?(
    id: number,
    url: string,
    offset: number,
    size: number,
    laz: Uint8Array,
    layout: Float64Array,
    grid: Float64Array,
    count: number,
    priority?: 'high' | 'low',
  ): Promise<Uint8Array<ArrayBuffer>>;
  /**
   * A raster tile's image decoded at `size` × `size`, with its four edges' pixels (`size` RGBA8 pixels each: the top
   * and bottom rows from the left, the left and right columns from the top), which the engine reads for the
   * orthophotos padded with white (`raster::blank`); null when the pool cannot (no worker left): the engine decodes it
   * then. Rejects when decoding fails or `signal` aborts
   */
  decodeImage?(
    blob: Blob,
    size: number,
    signal: AbortSignal,
  ): Promise<{ bitmap: ImageBitmap; edges: Uint8Array<ArrayBuffer> } | null>;
}
"#;

/// The Draco-compressed primitives of a tile, to decode before `decodeTile`
#[wasm_bindgen(js_name = dracoRequests, unchecked_return_type = "DracoRequest[]")]
pub fn draco_requests(bytes: &[u8]) -> Result<Array, JsValue> {
    let out = Array::new();

    for request in decode::draco_requests(bytes)? {
        let object = Object::new();

        Reflect::set(&object, &"mesh".into(), &(request.mesh as u32).into())?;
        Reflect::set(&object, &"primitive".into(), &(request.primitive as u32).into())?;
        Reflect::set(&object, &"data".into(), &Uint8Array::from(&request.data[..]))?;
        Reflect::set(&object, &"position".into(), &request.position.into())?;

        for (key, value) in [("uv", request.uv), ("color", request.color), ("normal", request.normal)] {
            if let Some(id) = value {
                Reflect::set(&object, &key.into(), &id.into())?;
            }
        }

        if request.points {
            Reflect::set(&object, &"points".into(), &true.into())?;
        }

        out.push(&object);
    }

    Ok(out)
}

/// The SPZ streams of a tile's splats, gzip-compressed, to inflate before `decodeTile`: `{ view, data }`
#[wasm_bindgen(js_name = spzRequests, unchecked_return_type = "{ view: number; data: Uint8Array<ArrayBuffer> }[]")]
pub fn spz_requests(bytes: &[u8]) -> Result<Array, JsValue> {
    let out = Array::new();

    for request in decode::spz_requests(bytes)? {
        let object = Object::new();

        Reflect::set(&object, &"view".into(), &(request.view as u32).into())?;
        Reflect::set(&object, &"data".into(), &Uint8Array::from(&request.bytes[..]))?;
        out.push(&object);
    }

    Ok(out)
}

/// An image's pixels (RGBA8, `width` × `height`) compressed for the GPU with its mip levels (`texture::compress`):
/// `format` the WebGL internal format, BC1 (`0x83f0`) or ETC2 RGB (`0x9274`, in ETC1 blocks); undefined for an image
/// with transparent pixels or sides that are not multiples of 4
#[wasm_bindgen(js_name = compressImage, unchecked_return_type = "CompressedTexture | undefined")]
pub fn compress_image(pixels: &[u8], width: u32, height: u32, format: u32) -> Result<JsValue, JsValue> {
    let block = match format {
        0x83f0 => texture::Block::Bc1,
        0x9274 => texture::Block::Etc1,
        _ => return Err(JsValue::from_str("compressImage: BC1 or ETC2 RGB only")),
    };
    let Some(levels) = texture::compress(pixels, width, height, block) else {
        return Ok(JsValue::UNDEFINED);
    };
    let (texture, out) = (Object::new(), Array::new());

    for level in levels {
        let object = Object::new();

        set(&object, "width", &level.width.into())?;
        set(&object, "height", &level.height.into())?;
        set(&object, "data", &Uint8Array::from(&level.data[..]))?;
        out.push(&object);
    }

    set(&texture, "format", &format.into())?;
    set(&texture, "levels", &out)?;

    Ok(texture.into())
}

/// The SPZ streams inflated in JavaScript: `{ view, data }`
fn inflated(value: &JsValue) -> Result<Vec<Inflated>, JsValue> {
    if value.is_undefined() || value.is_null() {
        return Ok(Vec::new());
    }

    Array::from(value)
        .iter()
        .map(|stream| {
            let view = Reflect::get(&stream, &"view".into())?
                .as_f64()
                .ok_or("inflated stream without view")?;
            let data = Reflect::get(&stream, &"data".into())?.dyn_into::<Uint8Array>()?;

            Ok(Inflated {
                view: view as usize,
                bytes: data.to_vec(),
            })
        })
        .collect()
}

/// Draco geometries handed over from JavaScript
fn draco_geometries(value: &JsValue) -> Result<Vec<draco::Geometry>, JsValue> {
    if value.is_undefined() || value.is_null() {
        return Ok(Vec::new());
    }

    let number = |geometry: &JsValue, key: &str| {
        Reflect::get(geometry, &key.into())
            .ok()
            .and_then(|v| v.as_f64())
            .map(|v| v as usize)
    };

    Array::from(value)
        .iter()
        .map(|geometry| {
            let floats = |key: &str| -> Vec<f32> {
                Reflect::get(&geometry, &key.into())
                    .ok()
                    .and_then(|v| v.dyn_into::<Float32Array>().ok())
                    .map(|a| a.to_vec())
                    .unwrap_or_default()
            };
            // Points have no triangles
            let indices = Reflect::get(&geometry, &"indices".into())?;
            let indices = if indices.is_undefined() {
                Vec::new()
            } else {
                indices.dyn_into::<Uint32Array>()?.to_vec()
            };

            Ok(draco::Geometry {
                mesh: number(&geometry, "mesh").ok_or("Draco geometry without mesh")?,
                primitive: number(&geometry, "primitive").ok_or("Draco geometry without primitive")?,
                positions: floats("positions"),
                uvs: floats("uvs"),
                indices,
                colors: floats("colors"),
                normals: floats("normals"),
            })
        })
        .collect()
}

/// Decodes a `.b3dm` / `.pnts` / `.glb` tile: `{ anchor: Float64Array(3), primitives: [{ vertices: Float32Array (x,
/// y, z, u, v per vertex, relative to the anchor), indices: Uint16Array (where the vertices fit) or Uint32Array,
/// image?: Uint8Array, mime?: string, color?: Float32Array (the material's base color, when not white) }], points:
/// [Uint8Array] (the points' vertices), splats: [Uint8Array] (the splats' vertices) }`.
/// `transform`: the tile's world transform (16 numbers, column-major).
/// `draco`: the decoded geometries of its Draco primitives (`dracoRequests`), if any; `spz`: its SPZ streams
/// inflated (`spzRequests`), if any. `quantized`: its primitives' vertices in three words each, within the box and
/// range of `quantization` (a 3D Tiles layer's; a model keeps f32: its skin and morph targets move them).
/// A KTX2 image (Basis Universal) transcoded for the GPU (the KTX2 module, feature `basis`): `{ format, levels: [{
/// width, height, data }] }`, `format` a WebGL constant, the best `formats` holds
#[cfg(feature = "basis")]
#[wasm_bindgen(js_name = transcodeKtx2, unchecked_return_type = "CompressedTexture")]
pub fn transcode_ktx2(
    bytes: &[u8],
    #[wasm_bindgen(unchecked_param_type = "TextureFormats")] formats: &JsValue,
) -> Result<Object, JsValue> {
    let has = |name: &str| js_sys::Reflect::get(formats, &name.into()).is_ok_and(|v| v.is_truthy());
    let formats = isard_graphic_engine::formats::ktx2::Formats {
        astc: has("astc"),
        bptc: has("bptc"),
        etc: has("etc"),
        s3tc: has("s3tc"),
    };
    let transcoded = isard_graphic_engine::formats::ktx2::transcode(bytes, formats)?;
    let out = Object::new();
    let levels = Array::new();

    for level in &transcoded.levels {
        let object = Object::new();

        set(&object, "width", &level.width.into())?;
        set(&object, "height", &level.height.into())?;
        set(&object, "data", &Uint8Array::from(&level.data[..]))?;
        levels.push(&object);
    }
    set(&out, "format", &gl_format(transcoded.format).into())?;
    set(&out, "levels", &levels)?;

    Ok(out)
}

#[wasm_bindgen(js_name = decodeTile, unchecked_return_type = "EncodedTile")]
pub fn decode_tile(
    bytes: &[u8],
    transform: &[f64],
    y_up: bool,
    #[wasm_bindgen(unchecked_param_type = "DracoGeometry[] | undefined")] draco: &JsValue,
    #[wasm_bindgen(unchecked_param_type = "{ view: number; data: Uint8Array }[] | undefined")] spz: &JsValue,
    quantized: bool,
) -> Result<Object, JsValue> {
    let transform = DMat4::from_cols_slice(transform.get(..16).ok_or("transform: 16 numbers expected")?);
    let geometry = draco_geometries(draco)?;
    // The Draco module (feature `draco`): the tile's Draco geometry decoded here when not given
    #[cfg(feature = "draco")]
    let geometry = if geometry.is_empty() {
        decode::draco_requests(bytes)?
            .iter()
            .map(draco::decode)
            .collect::<Result<Vec<_>, _>>()?
    } else {
        geometry
    };
    let mesh = decode::decode(bytes, &transform, y_up, &geometry, &inflated(spz)?)?;
    let out = Object::new();

    set(&out, "anchor", &Float64Array::from(&mesh.anchor.to_array()[..]))?;

    let quantization = quantized.then(|| crate::vertices::Quantization::of(&mesh.primitives));

    if let Some(q) = &quantization {
        set(&out, "quantization", &Float32Array::from(&q.to_array()[..]))?;
    }

    // One array per image, shared by the primitives that use it
    let images: Vec<Uint8Array> = mesh
        .images
        .iter()
        .map(|(bytes, _)| Uint8Array::from(&bytes[..]))
        .collect();
    let primitives = Array::new();

    for primitive in &mesh.primitives {
        let object = primitive_object(&mesh, primitive, &images, quantization.as_ref())?;

        primitives.push(&object);
    }

    set(&out, "primitives", &primitives)?;

    let points = Array::new();

    for tile_points in &mesh.points {
        points.push(&Uint8Array::from(&crate::vertices::points(tile_points)[..]));
    }

    set(&out, "points", &points)?;

    let splats = Array::new();

    for tile_splats in &mesh.splats {
        splats.push(&Uint8Array::from(&crate::vertices::splats(tile_splats)[..]));
    }

    set(&out, "splats", &splats)?;

    if let Some(properties) = &mesh.properties {
        set(&out, "properties", &crate::js::feature_properties(properties))?;
    }
    if let Some(rig) = &mesh.rig {
        set(&out, "rig", &Uint8Array::from(&rig.to_bytes()[..]))?;
    }

    Ok(out)
}

/// Sets a property of a JavaScript object
/// The WebGL internal format of a transcoded format, as the page's `CompressedTexture::format` takes it
#[cfg(feature = "basis")]
const fn gl_format(format: isard_graphic_engine::formats::ktx2::Format) -> u32 {
    use isard_graphic_engine::formats::ktx2::Format;

    match format {
        // COMPRESSED_RGBA_ASTC_4x4_KHR
        Format::Astc4x4 => 0x93b0,
        // COMPRESSED_RGBA_BPTC_UNORM
        Format::Bc7 => 0x8e8c,
        // COMPRESSED_RGBA8_ETC2_EAC
        Format::Etc2Rgba => 0x9278,
        // COMPRESSED_RGB8_ETC2
        Format::Etc2Rgb => 0x9274,
        // COMPRESSED_RGBA_S3TC_DXT5_EXT
        Format::Bc3 => 0x83f3,
        // COMPRESSED_RGB_S3TC_DXT1_EXT
        Format::Bc1 => 0x83f0,
        // RGBA8
        Format::Rgba8 => 0x8058,
    }
}

fn set(target: &Object, key: &str, value: &JsValue) -> Result<bool, JsValue> {
    Reflect::set(target, &JsValue::from_str(key), value)
}

/// A primitive of a decoded tile as JavaScript (`EncodedPrimitive`); `images`: the tile's, one array each; its
/// vertices quantized in `quantization`'s box when given
fn primitive_object(
    mesh: &decode::Mesh,
    primitive: &Primitive,
    images: &[Uint8Array],
    quantization: Option<&crate::vertices::Quantization>,
) -> Result<Object, JsValue> {
    let out = Object::new();

    match quantization {
        Some(q) => set(&out, "vertices", &Uint32Array::from(&q.quantized(primitive)[..]))?,
        None => set(
            &out,
            "vertices",
            &Float32Array::from(&crate::vertices::interleaved(primitive)[..]),
        )?,
    };
    match crate::vertices::short_indices(&primitive.indices, primitive.positions.len() / 3) {
        Some(short) => set(&out, "indices", &Uint16Array::from(&short[..]))?,
        None => set(&out, "indices", &Uint32Array::from(&primitive.indices[..]))?,
    };

    if let (Some(image), Some((_, mime))) = (
        primitive.image.and_then(|i| images.get(i)),
        primitive.image.and_then(|i| mesh.images.get(i)),
    ) {
        set(&out, "image", image)?;
        set(&out, "mime", &JsValue::from_str(mime))?;
    }

    if primitive.color.iter().any(|&c| c < 1.0) {
        set(&out, "color", &Float32Array::from(&primitive.color[..]))?;
    }

    if let Some(features) = &primitive.features {
        set(&out, "features", &Float32Array::from(&features[..]))?;
    }

    if let Some(skin) = crate::vertices::skin(primitive) {
        set(&out, "skin", &Uint8Array::from(&skin[..]))?;
    }
    if let Some(morph) = &primitive.morph {
        set(
            &out,
            "morph",
            &Float32Array::from(&crate::vertices::morph_offsets(primitive.positions.len(), morph)[..]),
        )?;
        set(&out, "morphSet", &JsValue::from(morph.set))?;
    }

    Ok(out)
}
