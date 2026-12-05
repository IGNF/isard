//! The KTX2 module (`isard_ktx2_bg.wasm`): KTX2 images (Basis Universal, `KHR_texture_basisu`) transcoded for the GPU
//! by `isard-graphic-engine::formats::ktx2` for the decoding workers, fetched with the first KTX2 image. Only the
//! JavaScript boundary is here: the formats the page's GPU reads in, the texture out with its WebGL format.

use isard_graphic_engine::formats::ktx2::{self, Formats};
use isard_rhi::memory::BlockFormat;
use js_sys::{Array, Object, Reflect, Uint8Array};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r#"
/** The compressed texture formats the page's GPU reads */
export interface TextureFormats {
  astc: boolean;
  bptc: boolean;
  etc: boolean;
  s3tc: boolean;
}

/**
 * A texture compressed for the GPU, a KTX2 image transcoded here or an image encoded by the 3D Tiles module's
 * `compressImage`: a WebGL internal format and its mip levels, from the largest
 */
export interface CompressedTexture {
  /** WebGL internal format (compressed, or RGBA8 for a KTX2 image when the GPU reads none of the targets) */
  format: number;
  levels: { width: number; height: number; data: Uint8Array<ArrayBuffer> }[];
}
"#;

/// A KTX2 image transcoded into the best format of `formats` (`TextureFormats`)
///
/// # Errors
///
/// Not a Basis Universal KTX2 file, or one that cannot be transcoded
#[wasm_bindgen(js_name = transcodeKtx2, unchecked_return_type = "CompressedTexture")]
pub fn transcode_ktx2(
    bytes: &[u8],
    #[wasm_bindgen(unchecked_param_type = "TextureFormats")] formats: &JsValue,
) -> Result<Object, JsValue> {
    let has = |name: &str| Reflect::get(formats, &name.into()).is_ok_and(|v| v.is_truthy());
    let formats = Formats {
        astc: has("astc"),
        bptc: has("bptc"),
        etc: has("etc"),
        s3tc: has("s3tc"),
    };
    let transcoded = ktx2::transcode(bytes, formats).map_err(|e| JsError::new(&e))?;
    let out = Object::new();
    let levels = Array::new();
    let set = |target: &Object, key: &str, value: &JsValue| Reflect::set(target, &key.into(), value).map(|_| ());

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

/// The WebGL internal format of a transcoded format, as the engine's `CompressedTexture::format` takes it
const fn gl_format(format: BlockFormat) -> u32 {
    match format {
        // COMPRESSED_RGBA_ASTC_4x4_KHR
        BlockFormat::Astc4x4 => 0x93b0,
        // COMPRESSED_RGBA_BPTC_UNORM
        BlockFormat::Bc7 => 0x8e8c,
        // COMPRESSED_RGBA8_ETC2_EAC
        BlockFormat::Etc2Rgba => 0x9278,
        // COMPRESSED_RGB8_ETC2
        BlockFormat::Etc2Rgb => 0x9274,
        // COMPRESSED_RGBA_S3TC_DXT5_EXT
        BlockFormat::Bc3 => 0x83f3,
        // COMPRESSED_RGB_S3TC_DXT1_EXT
        BlockFormat::Bc1 => 0x83f0,
        // RGBA8
        BlockFormat::Rgba8 => 0x8058,
    }
}
