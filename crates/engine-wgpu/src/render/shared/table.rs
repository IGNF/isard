//! The tables the shaders read with `textureLoad`, an entry per texel, row after row `TABLE_WIDTH` wide: the styles of
//! the features, their values and visibility, the lines of a line layer. Textures rather than storage buffers: `wgpu`'s
//! WebGL2 fallback has none in the vertex shader

/// Width of the tables, their WGSL (`table_texel(i)`), their size and the cut of their writes: the core's
/// (`isard_core::draw::gpu`), these tables being those not yet on its handles (until #529's steps 3, 4 and 8)
pub use isard_core::draw::gpu::{TABLE_WGSL as WGSL, TABLE_WIDTH};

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

/// Bytes of a table: its texels, every row whole
#[must_use]
pub fn bytes(texture: &wgpu::Texture) -> usize {
    let texel = texture.format().block_copy_size(None).unwrap_or(4);

    (texture.width() * texture.height() * texel) as usize
}

/// Writes the first entries of a table (`bytes`, whole entries of `format`; no more than it holds): its whole rows,
/// then what starts the next (`isard_core::draw::gpu::rows_of`)
#[inline(never)]
pub fn write(queue: &wgpu::Queue, texture: &wgpu::Texture, bytes: &[u8]) {
    let Some(texel) = texture.format().block_copy_size(None) else {
        return;
    };

    for write in isard_core::draw::gpu::rows_of((texture.width(), texture.height()), texel as usize, bytes)
        .into_iter()
        .flatten()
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

/// A table kept from one content to the next: reused while what comes fits, replaced by a larger one (half as large
/// again as needed, room for what follows) otherwise, or by a smaller one when it would stay four times too large.
/// New labels come several times a second while the map moves
pub struct Table {
    pub texture: wgpu::Texture,
    label: &'static str,
    format: wgpu::TextureFormat,
}

impl Table {
    /// A table of `format` with room for `entries`
    ///
    /// # Errors
    ///
    /// As `texture`
    pub fn new(
        device: &wgpu::Device,
        label: &'static str,
        format: wgpu::TextureFormat,
        entries: usize,
    ) -> Result<Self, String> {
        Ok(Self {
            texture: texture(device, label, format, entries)?,
            label,
            format,
        })
    }

    /// Entries it holds
    fn capacity(&self) -> usize {
        (self.texture.width() * self.texture.height()) as usize
    }

    /// A table with room for `entries`, if this one has none or is far too large: half as large again as needed (or
    /// just enough if the GPU takes no more). None: this one fits
    ///
    /// # Errors
    ///
    /// As `texture`
    pub fn grown(&self, device: &wgpu::Device, entries: usize) -> Result<Option<Self>, String> {
        let capacity = self.capacity();

        // A row or less is kept while it fits
        if entries <= capacity && (capacity <= TABLE_WIDTH as usize || entries.saturating_mul(4) >= capacity) {
            return Ok(None);
        }

        let roomy = entries.saturating_add(entries / 2);
        let texture = texture(device, self.label, self.format, roomy)
            .or_else(|_| texture(device, self.label, self.format, entries))?;

        Ok(Some(Self {
            texture,
            label: self.label,
            format: self.format,
        }))
    }

    /// Writes its first entries (`write`)
    pub fn write(&self, queue: &wgpu::Queue, bytes: &[u8]) {
        write(queue, &self.texture, bytes);
    }

    /// The view the groups bind
    pub fn view(&self) -> wgpu::TextureView {
        self.texture.create_view(&wgpu::TextureViewDescriptor::default())
    }
}
