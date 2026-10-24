//! Data handed to the GPU: matrices and numbers as bytes, the glow context, decoded images uploaded into textures, and
//! the bounds of a region

/// Column-major f32 copy of an f64 matrix, for `uniform_matrix_4_f32_slice`
#[must_use]
pub fn mat4(m: &glam::DMat4) -> [f32; 16] {
    m.as_mat4().to_cols_array()
}

/// Numbers viewed as bytes for an upload (checked at compile time: plain types without padding)
pub fn bytes<T: bytemuck::NoUninit>(data: &[T]) -> &[u8] {
    bytemuck::cast_slice(data)
}

/// The glow context of a WebGL2 context (only in the browser: natively, the pure logic is compiled for its tests)
#[cfg_attr(
    target_arch = "wasm32",
    expect(
        clippy::unnecessary_wraps,
        reason = "the native build, for the tests, has no WebGL and fails"
    )
)]
pub fn context(webgl: web_sys::WebGl2RenderingContext) -> Result<glow::Context, String> {
    #[cfg(target_arch = "wasm32")]
    return Ok(glow::Context::from_webgl2_context(webgl));

    #[cfg(not(target_arch = "wasm32"))]
    {
        drop(webgl);

        Err("WebGL2 is only available in the browser".to_owned())
    }
}

/// Uploads a decoded image into layer `layer` of the bound `TEXTURE_2D_ARRAY` (`size` × `size`, RGBA8)
pub fn upload_bitmap_layer(gl: &glow::Context, layer: i32, size: i32, bitmap: &web_sys::ImageBitmap) {
    // SAFETY: upload into the bound texture array, inside its storage (checked by the caller)
    #[cfg(target_arch = "wasm32")]
    unsafe {
        gl.tex_sub_image_3d_with_image_bitmap(
            glow::TEXTURE_2D_ARRAY,
            0,
            0,
            0,
            layer,
            size,
            size,
            1,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            bitmap,
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    let _ = (gl, layer, size, bitmap);
}

/// Allocates and fills level 0 of the bound `TEXTURE_2D` from a decoded image (RGBA8): the textures of the 3D Tiles
#[cfg(feature = "tiles3d")]
pub fn image_bitmap_2d(gl: &glow::Context, bitmap: &web_sys::ImageBitmap) {
    // SAFETY: (re)allocation of the bound texture from the image
    #[cfg(target_arch = "wasm32")]
    unsafe {
        gl.tex_image_2d_with_image_bitmap(
            glow::TEXTURE_2D,
            0,
            glow::RGBA8 as i32,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            bitmap,
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    let _ = (gl, bitmap);
}

/// Texels of a `width` × `height` region, None if a side is negative or the count overflows
#[must_use]
pub fn area(width: i32, height: i32) -> Option<usize> {
    usize::try_from(width).ok()?.checked_mul(usize::try_from(height).ok()?)
}

/// Whether the region `x`, `y`, `width` × `height` lies within a texture of `size` (no overflow)
#[must_use]
pub fn region_fits(x: i32, y: i32, width: i32, height: i32, size: (i32, i32)) -> bool {
    let fits =
        |at: i32, len: i32, total: i32| at >= 0 && len >= 0 && i64::from(at) + i64::from(len) <= i64::from(total);

    fits(x, width, size.0) && fits(y, height, size.1)
}
