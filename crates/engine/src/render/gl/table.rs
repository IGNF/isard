//! The tables read with `texelFetch`: their rows, their textures (kept from one content to the next) and their
//! uploads

use super::TABLE_WIDTH;
use glow::HasContext;

/// A table texture kept from one content to the next (`table_texture`): reused while what comes fits, replaced by a
/// larger one (half as large again as needed, room for what follows) otherwise, or by a smaller one when it would
/// stay four times too large. A new texture is made before the old one is deleted: if it cannot be, nothing changes
pub struct Table {
    /// The texture (`TABLE_WIDTH` wide, as many rows as its capacity needs), bound by `prepare` when kept
    pub texture: glow::Texture,
    format: u32,
    /// Texels it holds
    capacity: usize,
}

impl Table {
    /// A table of `format` (`RGBA32F`, `RGBA8`…) with room for `texels`, rounded up to whole rows of `TABLE_WIDTH`
    pub fn new(gl: &glow::Context, format: u32, texels: usize) -> Result<Self, String> {
        Ok(Self {
            texture: table_texture(gl, format, texels)?,
            format,
            capacity: table_rows(texels) * TABLE_WIDTH,
        })
    }

    /// A texture with room for `texels` if this one has not (or is far too large), for `replace`: half as large again
    /// as needed, or just enough if the GPU takes no more. Without one, this table's texture is left bound
    pub fn prepare(&self, gl: &glow::Context, texels: usize) -> Result<Option<(glow::Texture, usize)>, String> {
        let rows = table_rows(texels);

        if keeps(self.capacity / TABLE_WIDTH, rows) {
            // SAFETY: binding a texture owned by this table
            unsafe { gl.bind_texture(glow::TEXTURE_2D, Some(self.texture)) };

            return Ok(None);
        }

        let roomy = rows.saturating_add(rows / 2).saturating_mul(TABLE_WIDTH);
        let made = table_texture(gl, self.format, roomy)
            .map(|t| (t, roomy))
            .or_else(|_| table_texture(gl, self.format, texels).map(|t| (t, rows * TABLE_WIDTH)))?;

        Ok(Some(made))
    }

    /// Takes the texture `prepare` made (if any), the old one deleted
    pub fn replace(&mut self, gl: &glow::Context, made: Option<(glow::Texture, usize)>) {
        if let Some((texture, capacity)) = made {
            // SAFETY: the old texture, replaced, is not used afterwards
            unsafe { gl.delete_texture(self.texture) };
            (self.texture, self.capacity) = (texture, capacity);
        }
    }

    /// Uploads `texels` texels of `data` into the table from its first texel (`upload_into`, the table's format)
    pub fn upload(&self, gl: &glow::Context, data: &[u8], texels: usize) {
        upload_into(gl, self.texture, self.format, data, texels);
    }

    /// Deletes the texture; the table is not used afterwards
    pub fn delete(&self, gl: &glow::Context) {
        // SAFETY: texture owned by this table, not used afterwards
        unsafe { gl.delete_texture(self.texture) };
    }
}

/// Whether a table of `have` rows is kept for `rows`: they fit, and it is not four times too large
fn keeps(have: usize, rows: usize) -> bool {
    rows <= have && rows.saturating_mul(4) >= have
}

/// Rows of a table of `texels` texels (at least one)
#[must_use]
pub fn table_rows(texels: usize) -> usize {
    texels.div_ceil(TABLE_WIDTH).max(1)
}

/// Rows of a table of `texels` texels if the GPU takes them (`max`: its `MAX_TEXTURE_SIZE`), else an error saying how
/// many entries fit: past it the texture would be missing and the layer drawn black, without a word
pub fn table_rows_within(texels: usize, max: i32) -> Result<i32, String> {
    let rows = table_rows(texels);

    match i32::try_from(rows) {
        Ok(rows) if rows <= max => Ok(rows),
        _ => Err(format!(
            "{texels} table entries: more than this GPU takes ({} at most)",
            usize::try_from(max).unwrap_or(0) * TABLE_WIDTH
        )),
    }
}

/// A table texture of `texels` texels in `format`, `TABLE_WIDTH` wide, nearest filtering, left bound; an error if the
/// GPU cannot hold that many (`table_rows_within`)
pub fn table_texture(gl: &glow::Context, format: u32, texels: usize) -> Result<glow::Texture, String> {
    // SAFETY: creation and storage on a live context
    unsafe {
        let rows = table_rows_within(texels, gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE))?;
        let texture = gl.create_texture()?;

        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        gl.tex_storage_2d(glow::TEXTURE_2D, 1, format, TABLE_WIDTH as i32, rows);
        for (key, value) in [
            (glow::TEXTURE_MIN_FILTER, glow::NEAREST),
            (glow::TEXTURE_MAG_FILTER, glow::NEAREST),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, key, value as i32);
        }

        Ok(texture)
    }
}

/// How the texels of a table's format (`table_texture`) are given: their format, their type, their size in bytes
fn pixels_of(format: u32) -> (u32, u32, usize) {
    match format {
        glow::RGBA32F => (glow::RGBA, glow::FLOAT, 16),
        glow::RG32F => (glow::RG, glow::FLOAT, 8),
        glow::R32F => (glow::RED, glow::FLOAT, 4),
        glow::RG32UI => (glow::RG_INTEGER, glow::UNSIGNED_INT, 8),
        glow::RGBA8 => (glow::RGBA, glow::UNSIGNED_BYTE, 4),
        glow::R8 => (glow::RED, glow::UNSIGNED_BYTE, 1),
        _ => unreachable!("not a table format: {format:#x}"),
    }
}

/// Uploads `texels` texels of `data` into `texture`, a table of `format` (`RGBA32F`, `R32F`…, as `table_texture` made
/// it) from its first texel; the table left bound
pub fn upload_into(gl: &glow::Context, texture: glow::Texture, format: u32, data: &[u8], texels: usize) {
    let (pixels, kind, size) = pixels_of(format);

    // SAFETY: binding a table texture, for the upload inside its storage
    unsafe { gl.bind_texture(glow::TEXTURE_2D, Some(texture)) };
    upload_table(gl, data, texels, pixels, kind, size);
}

/// Uploads `texels` texels of `data` (`size` bytes each) into the bound table texture from its first texel: the full
/// rows in one call, the rest of the last row in another. Rows of 1-byte texels need `UNPACK_ALIGNMENT` 1 only for
/// the rest, which this sets and resets
fn upload_table(gl: &glow::Context, data: &[u8], texels: usize, format: u32, kind: u32, size: usize) {
    let texels = texels.min(data.len() / size.max(1));
    let (full, rest) = (texels / TABLE_WIDTH, texels % TABLE_WIDTH);

    // SAFETY: the caller bound a table texture with room for `texels` texels; the slices are within `data`
    unsafe {
        if full > 0 {
            gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                0,
                0,
                TABLE_WIDTH as i32,
                full as i32,
                format,
                kind,
                glow::PixelUnpackData::Slice(Some(&data[..full * TABLE_WIDTH * size])),
            );
        }

        if rest > 0 {
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                0,
                full as i32,
                rest as i32,
                1,
                format,
                kind,
                glow::PixelUnpackData::Slice(Some(&data[full * TABLE_WIDTH * size..texels * size])),
            );
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::gl::shader::common;
    use crate::render::gl::{area, region_fits};

    #[test]
    fn areas_and_regions_never_overflow() {
        assert_eq!(area(4096, 4096), Some(1 << 24));
        assert_eq!(area(-1, 10), None);
        assert_eq!(area(i32::MAX, i32::MAX), Some(i32::MAX as usize * i32::MAX as usize));
        assert!(region_fits(0, 0, 10, 10, (10, 10)));
        assert!(!region_fits(1, 0, 10, 10, (10, 10)));
        assert!(!region_fits(i32::MAX, 0, 10, 1, (10, 10)));
        assert!(!region_fits(-1, 0, 1, 1, (10, 10)));
    }

    #[test]
    fn tables_have_at_least_a_row() {
        assert_eq!(table_rows(0), 1);
        assert_eq!(table_rows(TABLE_WIDTH), 1);
        assert_eq!(table_rows(TABLE_WIDTH + 1), 2);
    }

    #[test]
    fn tables_are_kept_while_they_fit() {
        assert!(keeps(1, 1) && keeps(6, 4) && keeps(4, 1));
        // Too small, or four times too large: replaced
        assert!(!keeps(4, 5) && !keeps(5, 1));

        let shader = common();

        assert!(shader.contains("i & 4095u") && shader.contains("i >> 12u"), "{shader}");
        assert!(shader.contains("* 255.0 + 0.5) / 256.0"), "{shader}");
    }

    #[test]
    fn tables_past_the_gpu_are_errors() {
        // 2.1 M features of 8 texels on a GPU of 4096: past it
        assert_eq!(table_rows_within(4096 * 4096, 4096), Ok(4096));
        assert!(table_rows_within(4096 * 4096 + 1, 4096).is_err());
        assert!(
            table_rows_within(2_100_000 * 8, 4096)
                .unwrap_err()
                .contains("16777216 at most")
        );
        assert!(table_rows_within(usize::MAX, 16_384).is_err());
        assert!(table_rows_within(10, 0).is_err());
    }
}
