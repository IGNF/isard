//! The uploads of a 3D Tiles layer in a browser: the tiles a worker decoded (their typed arrays copied once into the
//! wasm heap, then uploaded, `isard_graphic_engine::renderer::meshes`), the bitmaps the browser decoded (copied,
//! mipmapped on the GPU), the textures a worker transcoded (KTX2: compressed where the GPU takes the format, by
//! `isard_graphic_engine::renderer::images`)

use super::super::fetch::{get_array, js_get};
use super::{GpuMesh, Upload, view};
use glam::DVec3;
use isard_graphic_engine::renderer::images;
use isard_graphic_engine::renderer::meshes::vertices::Quantization;
use isard_graphic_engine::renderer::meshes::{ReadyPrimitive, UploadedMesh};
use isard_rhi::memory::{BlockFormat, Image, ImageLevel};
use isard_rhi::wgpu::mips::Mips;
use wasm_bindgen::{JsCast, JsValue};

/// An image the browser decoded made a mipmapped texture of the GPU's memory, and its bytes there (the bitmap closed
/// after the submission)
#[expect(
    clippy::unnecessary_wraps,
    reason = "as natively, where an image the GPU cannot make is none"
)]
pub fn bitmap_image(up: &mut Upload, bitmap: web_sys::ImageBitmap) -> Option<(Image, usize)> {
    let (texture, bytes) = bitmap_texture(up, bitmap);

    Some((up.memory.keep_view(view(&texture)), bytes))
}

/// Uploads a tile decoded by a worker, from its typed arrays. On a failure the caller closes the tile's images
pub fn upload_decoded(up: &mut Upload, tile: &JsValue, frame: u64) -> Result<GpuMesh, JsValue> {
    let anchor: js_sys::Float64Array = js_get(tile, "anchor").dyn_into()?;

    if anchor.length() < 3 {
        return Err("decoded tile: an anchor of 3 numbers expected".into());
    }

    let mut made = UploadedMesh::new(DVec3::new(
        anchor.get_index(0),
        anchor.get_index(1),
        anchor.get_index(2),
    ));
    let properties = js_get(tile, "properties");

    made.quantization = js_get(tile, "quantization")
        .dyn_into::<js_sys::Float32Array>()
        .ok()
        .and_then(|q| Quantization::from_slice(&q.to_vec()));

    let listed = properties.clone().dyn_into::<js_sys::Array>().ok();

    if let Some(list) = &listed {
        made.feature_count = list.length();
    }

    // The bitmaps and transcoded textures met so far and their textures: the same object, the same texture
    let mut shared: Vec<(JsValue, Option<usize>)> = Vec::new();

    for decoded in get_array(tile, "primitives").iter() {
        let (bitmap, compressed) = (js_get(&decoded, "bitmap"), js_get(&decoded, "texture"));
        let source = if bitmap.is_object() { bitmap } else { compressed };
        let texture = if !source.is_object() {
            None
        } else if let Some((_, texture)) = shared.iter().find(|(s, _)| js_sys::Object::is(s, &source)) {
            *texture
        } else {
            let texture = match source.clone().dyn_into::<web_sys::ImageBitmap>() {
                Ok(bitmap) => bitmap_image(up, bitmap),
                Err(_) => transcoded_image(up, &source)?,
            }
            .map(|(image, bytes)| made.add_texture(image, bytes));

            shared.push((source, texture));

            texture
        };

        add_decoded(up, &mut made, &decoded, texture)?;
    }

    for_each_array(up, tile, "points", |up, vertices| made.add_points(up.memory, vertices))
        .map_err(|_| JsValue::from_str("decoded tile: points of no Uint8Array"))?;

    let mut gpu = GpuMesh::new(made, frame);

    gpu.properties = listed.map(|_| properties);

    for_each_array(up, tile, "splats", |up, vertices| {
        gpu.add_scene_splats(up.memory, vertices);
    })
    .map_err(|_| JsValue::from_str("decoded tile: splats of no Uint8Array"))?;

    Ok(gpu)
}

/// A primitive a worker decoded added to `mesh`: its vertices (quantized in three words, or f32), its indices (16 or
/// 32 bits), the feature of each vertex if any, each array copied once into the wasm heap
fn add_decoded(up: &mut Upload, mesh: &mut UploadedMesh, p: &JsValue, texture: Option<usize>) -> Result<(), JsValue> {
    let copied = |array: js_sys::Uint8Array| {
        let mut bytes = Vec::new();

        copy_into(&mut bytes, &array);

        bytes
    };
    let floats = |a: js_sys::Float32Array| bytes_of((a.buffer(), a.byte_offset(), a.byte_length()));
    let vertices = match js_get(p, "vertices").dyn_into::<js_sys::Uint32Array>() {
        Ok(words) => bytes_of((words.buffer(), words.byte_offset(), words.byte_length())),
        Err(other) => floats(other.dyn_into()?),
    };
    let (indices, short) = match js_get(p, "indices").dyn_into::<js_sys::Uint16Array>() {
        Ok(a) => (copied(bytes_of((a.buffer(), a.byte_offset(), a.byte_length()))), true),
        Err(other) => {
            let a: js_sys::Uint32Array = other.dyn_into()?;

            (copied(bytes_of((a.buffer(), a.byte_offset(), a.byte_length()))), false)
        }
    };
    let features = js_get(p, "features")
        .dyn_into::<js_sys::Float32Array>()
        .ok()
        .map(|f| copied(floats(f)));

    copy_into(up.scratch, &vertices);
    mesh.upload(
        up.memory,
        ReadyPrimitive {
            vertices: up.scratch,
            indices: &indices,
            short,
            features: features.as_deref(),
            skin: None,
            texture,
            color: [1.0; 4],
            morph: None,
        },
    );

    Ok(())
}

/// Each typed array of a decoded tile's `key` given to `add`, copied through the scratch buffer; an error at the first
/// that is not a `Uint8Array`
fn for_each_array(
    up: &mut Upload,
    tile: &JsValue,
    key: &str,
    mut add: impl FnMut(&Upload, &[u8]),
) -> Result<(), JsValue> {
    for array in get_array(tile, key).iter() {
        let array = array.dyn_into::<js_sys::Uint8Array>()?;
        let mut scratch = std::mem::take(up.scratch);

        copy_into(&mut scratch, &array);
        add(up, &scratch);
        *up.scratch = scratch;
    }

    Ok(())
}

/// Copies a typed array's bytes into `scratch`
pub fn copy_into(scratch: &mut Vec<u8>, array: &js_sys::Uint8Array) {
    scratch.resize(array.length() as usize, 0);
    array.copy_to(scratch);
}

/// The bytes of a typed array (its buffer, offset and length) as a byte view
pub fn bytes_of((buffer, offset, length): (js_sys::ArrayBuffer, u32, u32)) -> js_sys::Uint8Array {
    js_sys::Uint8Array::new_with_byte_offset_and_length(&buffer, offset, length)
}

/// A mipmapped texture of a decoded image (no shimmering when the mesh is seen from afar), and its GPU size; the
/// bitmap closed after the submission
fn bitmap_texture(up: &mut Upload, bitmap: web_sys::ImageBitmap) -> (wgpu::Texture, usize) {
    let size = wgpu::Extent3d {
        width: bitmap.width().max(1),
        height: bitmap.height().max(1),
        depth_or_array_layers: 1,
    };
    let texture = up.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("3d tiles image"),
        size,
        mip_level_count: size.max_mips(wgpu::TextureDimension::D2),
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: Mips::FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });

    up.queue.copy_external_image_to_texture(
        &wgpu::CopyExternalImageSourceInfo {
            source: wgpu::ExternalImageSource::ImageBitmap(bitmap.clone()),
            origin: wgpu::Origin2d::ZERO,
            flip_y: false,
        },
        wgpu::CopyExternalImageDestInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
            color_space: wgpu::PredefinedColorSpace::Srgb,
            premultiplied_alpha: false,
        },
        size,
    );
    up.mips.generate(up.device, up.encoder, &texture);
    up.copied.push(bitmap);

    // RGBA8, its mipmaps a third more
    let bytes = (size.width * size.height) as usize * 4 * 4 / 3;

    (texture, bytes)
}

/// The format of a WebGL internal format the KTX2 module transcodes to (`bindings/ktx2`'s `gl_format`: RGBA8, BC1,
/// BC3, BC7, ETC2 RGB, ETC2 RGBA, ASTC 4×4)
const fn block_format_of(gl: u32) -> Option<BlockFormat> {
    Some(match gl {
        0x8058 => BlockFormat::Rgba8,
        0x83f0 => BlockFormat::Bc1,
        0x83f3 => BlockFormat::Bc3,
        0x8e8c => BlockFormat::Bc7,
        0x9274 => BlockFormat::Etc2Rgb,
        0x9278 => BlockFormat::Etc2Rgba,
        0x93b0 => BlockFormat::Astc4x4,
        _ => return None,
    })
}

/// An image a worker transcoded (KTX2) made an image of the GPU's memory, its mip levels as they are, and its bytes
/// there; None (drawn untextured) if the GPU does not read its format or its levels do not make one
pub fn transcoded_image(up: &Upload, texture: &JsValue) -> Result<Option<(Image, usize)>, JsValue> {
    let gl = js_get(texture, "format")
        .as_f64()
        .ok_or("compressed texture without format")? as u32;
    let Some(format) = block_format_of(gl) else {
        return Ok(None);
    };
    let mut levels = Vec::new();

    for info in get_array(texture, "levels").iter() {
        let width = js_get(&info, "width").as_f64().unwrap_or(0.0) as u32;
        let height = js_get(&info, "height").as_f64().unwrap_or(0.0) as u32;
        let data: js_sys::Uint8Array = js_get(&info, "data").dyn_into()?;

        levels.push(((width, height), data.to_vec()));
    }

    let given: Vec<ImageLevel<'_>> = levels
        .iter()
        .map(|(size, data)| ImageLevel { size: *size, data })
        .collect();

    Ok(images::compressed(up.memory, format, &given).ok())
}
