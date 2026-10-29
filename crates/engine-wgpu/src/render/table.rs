//! The tables the shaders read with `textureLoad`, an entry per texel, row after row `TABLE_WIDTH` wide: the styles of
//! the features, their values and visibility, the lines of a line layer. Textures rather than storage buffers: `wgpu`'s
//! WebGL2 fallback has none in the vertex shader

/// Width of the tables: 4096 is supported everywhere WebGL2 is. WGSL: `table_texel(i)` (`WGSL`)
pub const TABLE_WIDTH: u32 = 4096;
const _: () = assert!(TABLE_WIDTH.is_power_of_two());

/// WGSL of the tables: `table_texel(i)`, the texel of entry `i`
pub const WGSL: &str = "fn table_texel(i: u32) -> vec2<i32> { return vec2<i32>(i32(i & 4095u), i32(i >> 12u)); }\n";

/// A table texture of `format` for `entries`: as wide as they are up to `TABLE_WIDTH`, as many rows as they need
///
/// # Errors
///
/// When the rows pass the device's largest texture
pub fn texture(
    device: &wgpu::Device,
    label: &str,
    format: wgpu::TextureFormat,
    entries: usize,
) -> Result<wgpu::Texture, String> {
    let entries = u32::try_from(entries.max(1)).map_err(|_| format!("{label}: {entries} entries"))?;
    let rows = entries.div_ceil(TABLE_WIDTH);
    let most = device.limits().max_texture_dimension_2d;

    if rows > most {
        return Err(format!(
            "{label}: {entries} entries need {rows} rows of a texture, the GPU takes {most}"
        ));
    }

    Ok(device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: entries.min(TABLE_WIDTH),
            height: rows,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    }))
}

/// Writes the first entries of a table (`bytes`, whole entries of `format`; no more than it holds): its whole rows,
/// then what starts the next
pub fn write(queue: &wgpu::Queue, texture: &wgpu::Texture, bytes: &[u8]) {
    let Some(size) = texture.format().block_copy_size(None) else {
        return;
    };
    let width = texture.width();
    let capacity = (width * texture.height()) as usize;
    let n = (bytes.len() / size as usize).min(capacity);
    let row = (width * size) as usize;
    let rows = n / width as usize;
    let at = |y: u32| wgpu::TexelCopyTextureInfo {
        texture,
        mip_level: 0,
        origin: wgpu::Origin3d { x: 0, y, z: 0 },
        aspect: wgpu::TextureAspect::All,
    };

    if rows > 0 {
        queue.write_texture(
            at(0),
            &bytes[..rows * row],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row as u32),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width,
                height: rows as u32,
                depth_or_array_layers: 1,
            },
        );
    }

    let rest = n % width as usize;

    if rest > 0 {
        queue.write_texture(
            at(rows as u32),
            &bytes[rows * row..rows * row + rest * size as usize],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(rest as u32 * size),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: rest as u32,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
    }
}

/// A table texture made with `texture` and written with `write`
///
/// # Errors
///
/// As `texture`
pub fn filled(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    format: wgpu::TextureFormat,
    bytes: &[u8],
) -> Result<wgpu::Texture, String> {
    let size = format.block_copy_size(None).unwrap_or(4) as usize;
    let texture = texture(device, label, format, bytes.len() / size)?;

    write(queue, &texture, bytes);

    Ok(texture)
}

/// The layout entry of a table at `binding`, read by the vertex shader (and the fragment's)
pub const fn layout_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}
