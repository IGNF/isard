//! The tables the shaders read with `textureLoad`, an entry per texel, row after row `TABLE_WIDTH` wide: the styles of
//! the features, their values and visibility, the lines of a line layer. Textures rather than storage buffers: `wgpu`'s
//! WebGL2 fallback has none in the vertex shader. Their width, WGSL, size and the cut of their writes are the core's
//! (`isard_core::draw::gpu`); these are the tables not yet on its handles (the layers still drawn by wgpu alone)

/// A table texture of `format` for `entries`: as wide as they are up to `TABLE_WIDTH`, as many rows as they need
///
/// # Errors
///
/// When the rows pass the device's largest texture
#[inline(never)]
pub fn texture(
    device: &wgpu::Device,
    label: &str,
    format: wgpu::TextureFormat,
    entries: usize,
) -> Result<wgpu::Texture, String> {
    let (width, rows) = isard_core::draw::gpu::table_size(entries);
    let most = device.limits().max_texture_dimension_2d;

    if rows > most {
        return Err(format!(
            "{label}: {entries} entries need {rows} rows of a texture, the GPU takes {most}"
        ));
    }

    Ok(device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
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
/// then what starts the next (`isard_core::draw::gpu::rows_of`): the 3D Tiles' page tables
#[cfg(target_arch = "wasm32")]
pub fn write(queue: &wgpu::Queue, texture: &wgpu::Texture, bytes: &[u8]) {
    write_from(queue, texture, 0, bytes);
}

/// The same from the start of row `row` on
#[inline(never)]
pub fn write_from(queue: &wgpu::Queue, texture: &wgpu::Texture, row: u32, bytes: &[u8]) {
    let Some(texel) = texture.format().block_copy_size(None) else {
        return;
    };
    let size = (texture.width(), texture.height().saturating_sub(row));

    for write in isard_core::draw::gpu::rows_of(size, texel as usize, bytes)
        .into_iter()
        .flatten()
        .map(|write| isard_core::draw::gpu::TableWrite {
            row: write.row + row,
            ..write
        })
    {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: write.row,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            write.bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(write.width * texel),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: write.width,
                height: write.rows,
                depth_or_array_layers: 1,
            },
        );
    }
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
