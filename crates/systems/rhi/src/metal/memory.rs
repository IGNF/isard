//! The GPU's memory port (`memory::Gpu`) on Metal, as `wgpu::memory` on wgpu: the buffers and tables the layers hold
//! by handle, kept here in slots (`memory::Slots`), looked up when a pass is encoded
//! (`objects`), freed once given back (`release`, at the start of a frame).
//!
//! A buffer made with its bytes is shared with the CPU and never written again; the uniforms and the tables live in the
//! GPU's own memory, written by copies from staging buffers. The copies of a frame go in one command buffer, committed
//! by `flush` before the frame's own: the queue runs them in that order, after the frames already sent, so a frame in
//! flight never sees the next one's writes (what wgpu's `queue.write_buffer` and `write_texture` do). Metal's command
//! buffers keep what they use alive: an object freed here while a frame still reads it lives until that frame ends.

use super::device::Device;
use crate::memory::{
    self, ArrayFormat, BlockFormat, BlockFormats, Buffer, BufferUse, Gpu, Handle, Image, ImageLevel, ImageSource,
    Object, Released, Slots, TABLE_WIDTH, Table, TableFormat, TargetFormat, table_size,
};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::{
    MTLBlitCommandEncoder, MTLBuffer, MTLCommandBuffer, MTLCommandBufferStatus, MTLCommandEncoder, MTLCommandQueue,
    MTLDevice, MTLGPUFamily, MTLOrigin, MTLPixelFormat, MTLResourceOptions, MTLSize, MTLStorageMode, MTLTexture,
    MTLTextureDescriptor, MTLTextureType, MTLTextureUsage,
};
use std::cell::{Ref, RefCell};
use std::ptr::NonNull;

/// A buffer of Metal's
pub type MetalBuffer = Retained<ProtocolObject<dyn MTLBuffer>>;
/// A texture of Metal's
pub type MetalTexture = Retained<ProtocolObject<dyn MTLTexture>>;

/// The side of the largest 2D texture of the Macs and of the Apple GPUs from the A9 on (Metal Feature Set Tables; an
/// A8 takes 8192: a larger one is refused there by Metal itself)
const MAX_SIDE: u32 = 16_384;
/// The layers of the largest texture array of every Apple GPU Metal runs on
const MAX_LAYERS: u32 = 2048;

/// The objects behind the handles, by number
#[derive(Default)]
pub struct Objects {
    buffers: Slots<MetalBuffer>,
    tables: Slots<MetalTexture>,
    /// The textures the backend made itself, kept by handle (`memory::Image`): the arrays of the raster sources' tiles
    images: Slots<MetalTexture>,
    /// The reads asked (`Gpu::read`): the image and its region, then the copy on its way back
    reads: Slots<Reading>,
}

/// A read (`Gpu::read`): asked (the image and its region), copied by the next commands the renderer sends at their end
/// (`Memory::encode_reads`), into a buffer shared with the CPU taken once they are done (`Gpu::take`, without waiting);
/// failed (what it reads is gone, or its commands failed) or taken already
enum Reading {
    Asked(Object, (u32, u32, u32, u32)),
    Copying {
        buffer: MetalBuffer,
        bytes: usize,
        commands: Retained<ProtocolObject<dyn MTLCommandBuffer>>,
    },
    Failed,
}

impl Objects {
    /// The buffer behind `buffer`
    #[must_use]
    pub fn buffer(&self, buffer: &Buffer) -> &ProtocolObject<dyn MTLBuffer> {
        self.buffers
            .get(Handle(buffer.id()))
            .unwrap_or_else(|| unreachable!("a live handle's buffer is kept"))
    }

    /// The buffer of a buffer's number, none once freed or for another object
    #[must_use]
    pub fn buffer_of(&self, object: Object) -> Option<&ProtocolObject<dyn MTLBuffer>> {
        match object {
            Object::Buffer(id) => self.buffers.get(Handle(id)).map(|b| &**b),
            Object::Table(_) | Object::Image(_) | Object::Read(_) => None,
        }
    }

    /// The texture of a table or an image by its number, none once freed
    #[must_use]
    pub fn texture(&self, object: Object) -> Option<&ProtocolObject<dyn MTLTexture>> {
        match object {
            Object::Table(id) => self.tables.get(Handle(id)).map(|t| &**t),
            Object::Image(id) => self.images.get(Handle(id)).map(|t| &**t),
            Object::Buffer(_) | Object::Read(_) => None,
        }
    }

    /// The texture behind `table`
    #[must_use]
    pub fn table(&self, table: &Table) -> &ProtocolObject<dyn MTLTexture> {
        self.tables
            .get(Handle(table.id()))
            .unwrap_or_else(|| unreachable!("a live handle's table is kept"))
    }
}

/// The copies of a frame not yet sent: their command buffer and its encoder
struct Copies {
    commands: Retained<ProtocolObject<dyn MTLCommandBuffer>>,
    encoder: Retained<ProtocolObject<dyn MTLBlitCommandEncoder>>,
}

/// Metal aborts the program when an encoder is let go while still open: a panic (a test's) would lose its message
impl Drop for Copies {
    fn drop(&mut self) {
        self.encoder.endEncoding();
    }
}

/// The memory of a Metal device
pub struct Memory {
    device: Retained<ProtocolObject<dyn MTLDevice>>,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    objects: RefCell<Objects>,
    released: Released,
    copies: RefCell<Option<Copies>>,
}

impl Memory {
    /// The memory of `device`, written through `queue` (the one the frames are sent on)
    #[must_use]
    pub fn new(device: &Device, queue: &Retained<ProtocolObject<dyn MTLCommandQueue>>) -> Self {
        Self {
            device: device.metal().clone(),
            queue: queue.clone(),
            objects: RefCell::default(),
            released: Released::default(),
            copies: RefCell::default(),
        }
    }

    /// A texture of the renderer's kept by handle, as a group binds it (the frame's resolved colors an effect reads)
    #[must_use]
    pub fn keep(&self, texture: MetalTexture) -> Image {
        let Handle(id) = self.objects.borrow_mut().images.insert(texture);

        Image::new(id, self.released.clone())
    }

    /// The objects behind the handles, while a pass is encoded
    #[must_use]
    pub fn objects(&self) -> Ref<'_, Objects> {
        self.objects.borrow()
    }

    /// The reads asked so far (`Gpu::read`) copied at the end of `commands` (the frame's, after all it draws): taken
    /// once they are done (`Gpu::take`)
    pub fn encode_reads(&self, commands: &ProtocolObject<dyn MTLCommandBuffer>) {
        let asked: Vec<Handle> = self
            .objects
            .borrow()
            .reads
            .iter()
            .filter(|(_, reading)| matches!(reading, Reading::Asked(..)))
            .map(|(handle, _)| handle)
            .collect();

        for id in asked {
            self.copy_read(commands, id);
        }
    }

    /// The read `id`, if it was only asked so far, copied by `commands` into a buffer shared with the CPU; failed when
    /// what it reads is gone or Metal makes no buffer
    fn copy_read(&self, commands: &ProtocolObject<dyn MTLCommandBuffer>, id: Handle) {
        let objects = &mut *self.objects.borrow_mut();
        let Some(&Reading::Asked(object, region)) = objects.reads.get(id) else {
            return;
        };
        let copied = self.copied(objects, commands, (object, region));

        if let Some(reading) = objects.reads.get_mut(id) {
            *reading = copied.map_or(Reading::Failed, |(buffer, bytes)| Reading::Copying {
                buffer,
                bytes,
                commands: Retained::from(commands),
            });
        }
    }

    /// `object` (a buffer whole, or an image's region) copied by `commands` into a new buffer shared with the CPU, and
    /// its bytes; None when it is gone, or Metal makes no buffer or no encoder
    fn copied(
        &self,
        objects: &Objects,
        commands: &ProtocolObject<dyn MTLCommandBuffer>,
        (object, (x, y, width, height)): (Object, (u32, u32, u32, u32)),
    ) -> Option<(MetalBuffer, usize)> {
        let shared = |bytes: usize| {
            self.device
                .newBufferWithLength_options(bytes.max(1), MTLResourceOptions::StorageModeShared)
        };

        if let Some(source) = objects.buffer_of(object) {
            let bytes = source.length();
            let buffer = shared(bytes)?;
            let blit = commands.blitCommandEncoder()?;

            // SAFETY: the whole of the source, into a buffer as large
            unsafe {
                blit.copyFromBuffer_sourceOffset_toBuffer_destinationOffset_size(source, 0, &buffer, 0, bytes);
            }
            blit.endEncoding();

            return Some((buffer, bytes));
        }

        let texture = objects.texture(object)?;
        let row = width as usize * 4;
        let bytes = row * height as usize;
        let buffer = shared(bytes)?;
        let blit = commands.blitCommandEncoder()?;

        // SAFETY: the region within the image (the backend's caller asked it of a target of its size), into a buffer
        // as large
        unsafe {
            blit.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage(
                texture,
                0,
                0,
                MTLOrigin {
                    x: x as usize,
                    y: y as usize,
                    z: 0,
                },
                MTLSize {
                    width: width as usize,
                    height: height as usize,
                    depth: 1,
                },
                &buffer,
                0,
                row,
                bytes,
            );
        }
        blit.endEncoding();

        Some((buffer, bytes))
    }

    /// Sends the copies written since the last time: before a frame's commands are committed
    pub fn flush(&self) {
        if let Some(copies) = self.copies.borrow_mut().take() {
            let commands = copies.commands.clone();

            // Ends its encoder, which the commands wait for
            drop(copies);
            commands.commit();
        }
    }

    /// A buffer shared with the CPU holding `bytes` (at least 4 bytes: Metal makes no empty buffer)
    fn shared(&self, bytes: &[u8]) -> MetalBuffer {
        let padded;
        let bytes = if bytes.len() < 4 {
            padded = [bytes, &[0; 4][bytes.len()..]].concat();
            &padded[..]
        } else {
            bytes
        };
        let pointer = NonNull::from(bytes).cast();

        // SAFETY: `pointer` points at `bytes.len()` readable bytes, copied by Metal before it returns
        unsafe {
            self.device
                .newBufferWithBytes_length_options(pointer, bytes.len(), MTLResourceOptions::StorageModeShared)
        }
        .unwrap_or_else(|| panic!("a buffer of {} bytes", bytes.len()))
    }

    /// An RGBA8 texture of `width` × `height` (within `MAX_SIDE`) the GPU reads, its levels down to 1 × 1 when
    /// `mipmapped`, its content written after by copies
    fn rgba_texture(&self, (width, height): (u32, u32), mipmapped: bool) -> Result<MetalTexture, String> {
        let levels = if mipmapped { width.max(height).bit_width() } else { 1 };
        let descriptor = MTLTextureDescriptor::new();

        descriptor.setTextureType(MTLTextureType::Type2D);
        descriptor.setPixelFormat(MTLPixelFormat::RGBA8Unorm);
        // SAFETY: a size within the largest 2D texture of the GPUs Metal runs on, its levels down to 1 × 1
        unsafe {
            descriptor.setWidth(width as usize);
            descriptor.setHeight(height as usize);
            descriptor.setMipmapLevelCount(levels as usize);
        }
        descriptor.setStorageMode(MTLStorageMode::Private);
        descriptor.setUsage(MTLTextureUsage::ShaderRead);

        self.device
            .newTextureWithDescriptor(&descriptor)
            .ok_or_else(|| format!("an image of {width} × {height}"))
    }

    /// Copies `bytes` into what `copy` writes, through a staging buffer, in the frame's copies
    fn copy(
        &self,
        bytes: &[u8],
        copy: impl FnOnce(&ProtocolObject<dyn MTLBlitCommandEncoder>, &ProtocolObject<dyn MTLBuffer>),
    ) {
        let staging = self.shared(bytes);
        let mut copies = self.copies.borrow_mut();
        let copies = copies.get_or_insert_with(|| {
            let commands = self.queue.commandBuffer().expect("a command buffer");
            let encoder = commands.blitCommandEncoder().expect("a blit encoder");

            Copies { commands, encoder }
        });

        copy(&copies.encoder, &staging);
    }
}

/// Whether a GPU of `formats` reads `format`
const fn readable(formats: BlockFormats, format: BlockFormat) -> bool {
    match format {
        BlockFormat::Rgba8 => true,
        BlockFormat::Bc1 | BlockFormat::Bc3 => formats.s3tc,
        BlockFormat::Bc7 => formats.bptc,
        BlockFormat::Etc2Rgb | BlockFormat::Etc2Rgba => formats.etc,
        BlockFormat::Astc4x4 => formats.astc,
    }
}

/// The pixel format of an image given whole (wgpu's of the same format)
const fn block_pixel_format(format: BlockFormat) -> MTLPixelFormat {
    match format {
        BlockFormat::Rgba8 => MTLPixelFormat::RGBA8Unorm,
        BlockFormat::Bc1 => MTLPixelFormat::BC1_RGBA,
        BlockFormat::Bc3 => MTLPixelFormat::BC3_RGBA,
        BlockFormat::Bc7 => MTLPixelFormat::BC7_RGBAUnorm,
        BlockFormat::Etc2Rgb => MTLPixelFormat::ETC2_RGB8,
        BlockFormat::Etc2Rgba => MTLPixelFormat::EAC_RGBA8,
        BlockFormat::Astc4x4 => MTLPixelFormat::ASTC_4x4_LDR,
    }
}

/// The pixel format of a table's entries
const fn format(format: TableFormat) -> MTLPixelFormat {
    match format {
        TableFormat::R8 => MTLPixelFormat::R8Unorm,
        TableFormat::R32Float => MTLPixelFormat::R32Float,
        TableFormat::Rg32Float => MTLPixelFormat::RG32Float,
        TableFormat::Rgba32Float => MTLPixelFormat::RGBA32Float,
        TableFormat::Rgba8 => MTLPixelFormat::RGBA8Unorm,
        TableFormat::Rgba8Uint => MTLPixelFormat::RGBA8Uint,
        TableFormat::Rg32Uint => MTLPixelFormat::RG32Uint,
        TableFormat::Rgba32Uint => MTLPixelFormat::RGBA32Uint,
    }
}

impl Gpu for Memory {
    fn buffer(&self, _usage: BufferUse, bytes: &[u8]) -> Buffer {
        // Metal's buffers have no usage: vertices, indices and instances alike
        let buffer = self.shared(bytes);
        let size = buffer.length() as u64;
        let Handle(id) = self.objects.borrow_mut().buffers.insert(buffer);

        Buffer::new(id, size, self.released.clone())
    }

    fn uniforms(&self, size: u64) -> Buffer {
        let size = size.max(16).next_multiple_of(16);
        let buffer = self
            .device
            .newBufferWithLength_options(size as usize, MTLResourceOptions::StorageModePrivate)
            .unwrap_or_else(|| panic!("uniforms of {size} bytes"));
        let Handle(id) = self.objects.borrow_mut().buffers.insert(buffer);

        Buffer::new(id, size, self.released.clone())
    }

    fn write(&self, buffer: &Buffer, offset: u64, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }

        let objects = self.objects();
        let target = objects.buffer(buffer);

        self.copy(bytes, |encoder, staging| {
            // SAFETY: the staging buffer holds `bytes`, and the handle's buffer is at least `offset + bytes.len()`
            // long (the layer writes within what it made); Metal's command buffer keeps both alive
            unsafe {
                encoder.copyFromBuffer_sourceOffset_toBuffer_destinationOffset_size(
                    staging,
                    0,
                    target,
                    offset as usize,
                    bytes.len(),
                );
            }
        });
    }

    fn table(&self, table_format: TableFormat, entries: usize) -> Result<Table, String> {
        let (width, rows) = table_size(entries);

        if rows > MAX_SIDE {
            return Err(format!(
                "a table of {entries} entries: {rows} rows of {TABLE_WIDTH}, past {MAX_SIDE}"
            ));
        }

        self.grid(table_format, (width, rows))
    }

    fn grid(&self, table_format: TableFormat, (width, rows): (u32, u32)) -> Result<Table, String> {
        if width > MAX_SIDE || rows > MAX_SIDE {
            return Err(format!("a grid of {width} × {rows}, past {MAX_SIDE}"));
        }

        // SAFETY: a width and rows within the largest 2D texture of the GPUs Metal runs on
        let descriptor = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                format(table_format),
                width as usize,
                rows as usize,
                false,
            )
        };

        descriptor.setStorageMode(MTLStorageMode::Private);
        descriptor.setUsage(MTLTextureUsage::ShaderRead);

        let texture = self
            .device
            .newTextureWithDescriptor(&descriptor)
            .ok_or_else(|| format!("a table of {width} × {rows}"))?;
        let Handle(id) = self.objects.borrow_mut().tables.insert(texture);

        Ok(Table::new(id, table_format, (width, rows), self.released.clone()))
    }

    fn write_rows(&self, table: &Table, row: u32, bytes: &[u8]) {
        let texel = table.format().bytes();
        let objects = self.objects();
        let texture = objects.table(table);

        for write in memory::table_writes_from(table, row, bytes).into_iter().flatten() {
            self.copy(write.bytes, |encoder, staging| {
                // SAFETY: the staging buffer holds `rows` rows of `width` entries, within the table (`table_writes`
                // cuts them to its size); Metal's command buffer keeps both alive
                unsafe {
                    encoder.copyFromBuffer_sourceOffset_sourceBytesPerRow_sourceBytesPerImage_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                        staging,
                        0,
                        write.width as usize * texel,
                        write.bytes.len(),
                        MTLSize {
                            width: write.width as usize,
                            height: write.rows as usize,
                            depth: 1,
                        },
                        texture,
                        0,
                        0,
                        MTLOrigin {
                            x: 0,
                            y: write.row as usize,
                            z: 0,
                        },
                    );
                }
            });
        }
    }

    fn atlas(
        &self,
        array_format: ArrayFormat,
        (width, height): (u32, u32),
        layers: Option<u32>,
    ) -> Result<Image, String> {
        let count = layers.unwrap_or(1);

        if width.max(height) > MAX_SIDE || count > MAX_LAYERS {
            return Err(format!(
                "{count} images of {width} × {height}, past {MAX_SIDE} or {MAX_LAYERS}"
            ));
        }

        let descriptor = MTLTextureDescriptor::new();

        descriptor.setTextureType(if layers.is_some() {
            MTLTextureType::Type2DArray
        } else {
            MTLTextureType::Type2D
        });
        descriptor.setPixelFormat(match array_format {
            ArrayFormat::Rgba8 => MTLPixelFormat::RGBA8Unorm,
            ArrayFormat::R32Float => MTLPixelFormat::R32Float,
            ArrayFormat::R8 => MTLPixelFormat::R8Unorm,
            ArrayFormat::R8Uint => MTLPixelFormat::R8Uint,
            ArrayFormat::R16Uint => MTLPixelFormat::R16Uint,
            ArrayFormat::R16Sint => MTLPixelFormat::R16Sint,
            ArrayFormat::R32Uint => MTLPixelFormat::R32Uint,
            ArrayFormat::Rg16Uint => MTLPixelFormat::RG16Uint,
            ArrayFormat::Rg32Float => MTLPixelFormat::RG32Float,
            ArrayFormat::Rgba8Uint => MTLPixelFormat::RGBA8Uint,
            ArrayFormat::Rgba16Uint => MTLPixelFormat::RGBA16Uint,
            ArrayFormat::Rgba32Float => MTLPixelFormat::RGBA32Float,
        });
        // SAFETY: a size within the largest 2D texture, layers within the largest array, of the GPUs Metal runs on
        unsafe {
            descriptor.setWidth(width as usize);
            descriptor.setHeight(height as usize);
            descriptor.setArrayLength(count.max(1) as usize);
        }
        descriptor.setStorageMode(MTLStorageMode::Private);
        descriptor.setUsage(MTLTextureUsage::ShaderRead);

        let texture = self
            .device
            .newTextureWithDescriptor(&descriptor)
            .ok_or_else(|| format!("{count} images of {width} × {height}"))?;
        let Handle(id) = self.objects.borrow_mut().images.insert(texture);

        Ok(Image::new(id, self.released.clone()))
    }

    fn target(&self, format: TargetFormat, (width, height): (u32, u32)) -> Result<Image, String> {
        if width > MAX_SIDE || height > MAX_SIDE {
            return Err(format!("a target of {width} × {height}, past {MAX_SIDE}"));
        }

        let descriptor = MTLTextureDescriptor::new();

        descriptor.setTextureType(MTLTextureType::Type2D);
        descriptor.setPixelFormat(pixel_format(format));
        // SAFETY: a size within the largest 2D texture of the GPUs Metal runs on (checked above)
        unsafe {
            descriptor.setWidth(width.max(1) as usize);
            descriptor.setHeight(height.max(1) as usize);
        }
        descriptor.setStorageMode(MTLStorageMode::Private);
        descriptor.setUsage(MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead);

        let texture = self
            .device
            .newTextureWithDescriptor(&descriptor)
            .ok_or_else(|| format!("a target of {width} × {height}"))?;
        let Handle(id) = self.objects.borrow_mut().images.insert(texture);

        Ok(Image::new(id, self.released.clone()))
    }

    fn target_layers(
        &self,
        format: TargetFormat,
        (width, height): (u32, u32),
        layers: u32,
        mipmapped: bool,
    ) -> Result<Image, String> {
        if width > MAX_SIDE || height > MAX_SIDE {
            return Err(format!("a target of {width} × {height}, past {MAX_SIDE}"));
        }
        // Its mipmaps made by the blit encoder (`MetalCommands::pass`), colors only as on wgpu
        if mipmapped && format != TargetFormat::Colors {
            return Err(format!("a target of {format:?} mipmapped"));
        }

        let descriptor = MTLTextureDescriptor::new();

        descriptor.setTextureType(MTLTextureType::Type2DArray);
        descriptor.setPixelFormat(pixel_format(format));
        // SAFETY: a size within the largest 2D texture of the GPUs Metal runs on (checked above)
        unsafe {
            descriptor.setWidth(width.max(1) as usize);
            descriptor.setHeight(height.max(1) as usize);
            descriptor.setArrayLength(layers.max(1) as usize);
            if mipmapped {
                descriptor.setMipmapLevelCount(width.max(height).max(1).bit_width() as usize);
            }
        }
        descriptor.setStorageMode(MTLStorageMode::Private);
        descriptor.setUsage(MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead);

        let texture = self
            .device
            .newTextureWithDescriptor(&descriptor)
            .ok_or_else(|| format!("a target of {width} × {height}"))?;
        let Handle(id) = self.objects.borrow_mut().images.insert(texture);

        Ok(Image::new(id, self.released.clone()))
    }

    fn write_region(&self, atlas: &Image, layer: u32, (x, y): (u32, u32), (width, height): (u32, u32), bytes: &[u8]) {
        let objects = self.objects();
        let Some(texture) = objects.texture(atlas.object()) else {
            return;
        };
        let row = bytes.len() / (height as usize).max(1);

        self.copy(bytes, |encoder, staging| {
            // SAFETY: the staging buffer holds the region's `height` rows of `row` bytes, the region within the layer
            // (the page checks it against the atlas's size); Metal's command buffer keeps both alive
            unsafe {
                encoder.copyFromBuffer_sourceOffset_sourceBytesPerRow_sourceBytesPerImage_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                    staging,
                    0,
                    row,
                    bytes.len(),
                    MTLSize {
                        width: width as usize,
                        height: height as usize,
                        depth: 1,
                    },
                    texture,
                    layer as usize,
                    0,
                    MTLOrigin {
                        x: x as usize,
                        y: y as usize,
                        z: 0,
                    },
                );
            }
        });
    }

    fn image(&self, rgba: &[u8], (width, height): (u32, u32), mipmapped: bool) -> Result<Image, String> {
        if width.max(height) > MAX_SIDE || width == 0 || height == 0 {
            return Err(format!("an image of {width} × {height}, past {MAX_SIDE}"));
        }

        let bytes = (width * height) as usize * 4;

        if rgba.len() < bytes {
            return Err(format!("an image of {width} × {height}: {} bytes", rgba.len()));
        }

        let texture = self.rgba_texture((width, height), mipmapped)?;

        self.copy(&rgba[..bytes], |encoder, staging| {
            // SAFETY: the staging buffer holds the image's `height` rows of `width` texels, its level 0 as large;
            // Metal's command buffer keeps both alive
            unsafe {
                encoder.copyFromBuffer_sourceOffset_sourceBytesPerRow_sourceBytesPerImage_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                    staging,
                    0,
                    width as usize * 4,
                    bytes,
                    MTLSize {
                        width: width as usize,
                        height: height as usize,
                        depth: 1,
                    },
                    &texture,
                    0,
                    0,
                    MTLOrigin { x: 0, y: 0, z: 0 },
                );
            }
            if mipmapped {
                encoder.generateMipmapsForTexture(&texture);
            }
        });

        let Handle(id) = self.objects.borrow_mut().images.insert(texture);

        Ok(Image::new(id, self.released.clone()))
    }

    fn compressed(&self, format: BlockFormat, levels: &[ImageLevel<'_>]) -> Result<Image, String> {
        if !readable(self.block_formats(), format) {
            return Err(format!("{format:?} images: not read by this GPU"));
        }
        if !format.fit(levels) {
            return Err(format!("{format:?} image: its levels do not make a mip chain"));
        }

        let (width, height) = levels[0].size;

        if width.max(height) > MAX_SIDE {
            return Err(format!("an image of {width} × {height}, past {MAX_SIDE}"));
        }

        let descriptor = MTLTextureDescriptor::new();

        descriptor.setTextureType(MTLTextureType::Type2D);
        descriptor.setPixelFormat(block_pixel_format(format));
        // SAFETY: a size within the largest 2D texture of the GPUs Metal runs on, as many levels as given (a mip chain)
        unsafe {
            descriptor.setWidth(width as usize);
            descriptor.setHeight(height as usize);
            descriptor.setMipmapLevelCount(levels.len());
        }
        descriptor.setStorageMode(MTLStorageMode::Private);
        descriptor.setUsage(MTLTextureUsage::ShaderRead);

        let texture = self
            .device
            .newTextureWithDescriptor(&descriptor)
            .ok_or_else(|| format!("an image of {width} × {height}"))?;
        let (side, block) = format.block();

        for (level, data) in levels.iter().enumerate() {
            let (w, h) = data.size;
            let row = w.div_ceil(side) as usize * block;

            self.copy(data.data, |encoder, staging| {
                // SAFETY: the staging buffer holds the level's rows of blocks (`fit`), the level within the texture's
                // chain; Metal's command buffer keeps both alive
                unsafe {
                    encoder.copyFromBuffer_sourceOffset_sourceBytesPerRow_sourceBytesPerImage_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                        staging,
                        0,
                        row,
                        data.data.len(),
                        MTLSize {
                            width: w as usize,
                            height: h as usize,
                            depth: 1,
                        },
                        &texture,
                        0,
                        level,
                        MTLOrigin { x: 0, y: 0, z: 0 },
                    );
                }
            });
        }

        let Handle(id) = self.objects.borrow_mut().images.insert(texture);

        Ok(Image::new(id, self.released.clone()))
    }

    fn block_formats(&self) -> BlockFormats {
        let device = &self.device;
        let bc = device.supportsBCTextureCompression();

        BlockFormats {
            astc: device.supportsFamily(MTLGPUFamily::Apple2),
            bptc: bc,
            etc: device.supportsFamily(MTLGPUFamily::Apple1),
            s3tc: bc,
        }
    }

    fn write_array(&self, array: &Image, layer: u32, bytes: &[u8]) {
        let objects = self.objects();
        let Some(texture) = objects.texture(array.object()) else {
            return;
        };
        let side = texture.width();
        let row = bytes.len() / side.max(1);

        self.copy(bytes, |encoder, staging| {
            // SAFETY: the staging buffer holds the layer's `side` rows of `row` bytes, the layer within the array (the
            // scene writes the slots it made it with); Metal's command buffer keeps both alive
            unsafe {
                encoder.copyFromBuffer_sourceOffset_sourceBytesPerRow_sourceBytesPerImage_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                    staging,
                    0,
                    row,
                    bytes.len(),
                    MTLSize {
                        width: side,
                        height: side,
                        depth: 1,
                    },
                    texture,
                    layer as usize,
                    0,
                    MTLOrigin { x: 0, y: 0, z: 0 },
                );
            }
        });
    }

    fn copy_image(&self, image: ImageSource<'_>, array: &Image, layer: u32) -> Result<(), String> {
        let ImageSource::Rgba(pixels) = image;
        let objects = self.objects();
        let Some(texture) = objects.texture(array.object()) else {
            return Ok(());
        };
        // The image as wide as the layer, as many of its rows as the layer holds
        let width = texture.width();
        let height = (pixels.len() / (width * 4).max(1)).min(texture.height());
        let bytes = width * height * 4;

        self.copy(&pixels[..bytes], |encoder, staging| {
            // SAFETY: the staging buffer holds `height` rows of `width` texels, within the layer; Metal's command buffer
            // keeps both alive
            unsafe {
                encoder.copyFromBuffer_sourceOffset_sourceBytesPerRow_sourceBytesPerImage_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                    staging,
                    0,
                    width * 4,
                    bytes,
                    MTLSize {
                        width,
                        height,
                        depth: 1,
                    },
                    texture,
                    layer as usize,
                    0,
                    MTLOrigin { x: 0, y: 0, z: 0 },
                );
            }
            // A still picture's mipmaps (`picture`), made again from the image copied
            if texture.mipmapLevelCount() > 1 {
                encoder.generateMipmapsForTexture(texture);
            }
        });

        Ok(())
    }

    fn picture(&self, (width, height): (u32, u32), mipmapped: bool) -> Result<Image, String> {
        if width.max(height) > MAX_SIDE || width == 0 || height == 0 {
            return Err(format!("a picture of {width} × {height}, past {MAX_SIDE}"));
        }

        let texture = self.rgba_texture((width, height), mipmapped)?;
        let Handle(id) = self.objects.borrow_mut().images.insert(texture);

        Ok(Image::new(id, self.released.clone()))
    }

    fn read(&self, image: &Image, region: (u32, u32, u32, u32)) -> memory::Read {
        let Handle(id) = self
            .objects
            .borrow_mut()
            .reads
            .insert(Reading::Asked(image.object(), region));

        memory::Read::new(id, self.released.clone())
    }

    fn read_buffer(&self, buffer: &Buffer) -> memory::Read {
        let Handle(id) = self
            .objects
            .borrow_mut()
            .reads
            .insert(Reading::Asked(buffer.object(), (0, 0, 0, 0)));

        memory::Read::new(id, self.released.clone())
    }

    /// Once the commands that copied it are done (`encode_reads`), its bytes, once; None before, without waiting. A read
    /// no commands have copied yet is copied by commands of its own, sent now: taken once they are done
    fn take(&self, read: &memory::Read) -> Option<Result<Vec<u8>, String>> {
        let id = Handle(read.id());
        let asked = matches!(self.objects.borrow().reads.get(id)?, Reading::Asked(..));

        if asked {
            let commands = self.queue.commandBuffer()?;

            self.copy_read(&commands, id);
            // What was written before the read is what it reads
            self.flush();
            commands.commit();
        }

        let objects = &mut *self.objects.borrow_mut();
        let reading = objects.reads.get_mut(id)?;
        let taken = match reading {
            Reading::Asked(..) => return None,
            Reading::Failed => Err("a read that could not be made".to_owned()),
            Reading::Copying {
                buffer,
                bytes,
                commands,
            } => match commands.status() {
                // SAFETY: the buffer holds `bytes` bytes, shared with the CPU, the GPU done with it
                MTLCommandBufferStatus::Completed => {
                    // SAFETY: the buffer was made shared, of `bytes` bytes at least, and the command writing it is
                    // completed: nothing writes it while it is read
                    Ok(unsafe { std::slice::from_raw_parts(buffer.contents().cast::<u8>().as_ptr(), *bytes) }.to_vec())
                }
                MTLCommandBufferStatus::Error => Err("a read's commands failed".to_owned()),
                _ => return None,
            },
        };

        *reading = Reading::Failed;

        Some(taken)
    }

    fn release(&self) {
        let freed = std::mem::take(&mut *self.released.borrow_mut());
        let objects = &mut *self.objects.borrow_mut();

        for object in freed {
            match object {
                Object::Buffer(id) => drop(objects.buffers.remove(Handle(id))),
                Object::Table(id) => drop(objects.tables.remove(Handle(id))),
                Object::Image(id) => drop(objects.images.remove(Handle(id))),
                Object::Read(id) => drop(objects.reads.remove(Handle(id))),
            }
        }
        objects.buffers.release();
        objects.tables.release();
        objects.images.release();
        objects.reads.release();
    }
}

/// The pixel format of a target of `format`
#[must_use]
pub const fn pixel_format(format: TargetFormat) -> MTLPixelFormat {
    match format {
        TargetFormat::Packed | TargetFormat::Colors => MTLPixelFormat::RGBA8Unorm,
        // A layer's own depth off the frame: the pipelines' one depth format (its stencil unused)
        TargetFormat::Depth | TargetFormat::DepthAlone => MTLPixelFormat::Depth32Float_Stencil8,
        TargetFormat::Ids => MTLPixelFormat::R32Uint,
        TargetFormat::Heat => MTLPixelFormat::RGBA16Float,
        TargetFormat::GroundPoints => MTLPixelFormat::RG32Uint,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `size` bytes read back from what `copy` copies into a shared buffer, once the queue has run everything sent
    fn read_back(
        memory: &Memory,
        size: usize,
        copy: impl FnOnce(&ProtocolObject<dyn MTLBlitCommandEncoder>, &ProtocolObject<dyn MTLBuffer>),
    ) -> Vec<u8> {
        let target = memory.shared(&vec![0; size]);
        let commands = memory.queue.commandBuffer().expect("a command buffer");
        let encoder = commands.blitCommandEncoder().expect("a blit encoder");

        copy(&encoder, &target);
        encoder.endEncoding();
        commands.commit();
        commands.waitUntilCompleted();

        // SAFETY: the buffer holds `size` bytes, shared with the CPU, the GPU done with it
        unsafe { std::slice::from_raw_parts(target.contents().cast::<u8>().as_ptr(), size) }.to_vec()
    }

    fn memory() -> Option<Memory> {
        let Some(device) = Device::new() else {
            eprintln!("skipped: no Metal device");

            return None;
        };
        let queue = device.queue();

        Some(Memory::new(&device, &queue))
    }

    #[test]
    fn uniforms_written_are_read_by_the_gpu() {
        let Some(memory) = memory() else { return };
        let uniforms = memory.uniforms(32);

        memory.write(&uniforms, 0, &[1; 16]);
        memory.write(&uniforms, 16, &[2; 16]);
        memory.flush();

        let bytes = read_back(&memory, 32, |encoder, target| {
            // SAFETY: two buffers of 32 bytes
            unsafe {
                encoder.copyFromBuffer_sourceOffset_toBuffer_destinationOffset_size(
                    memory.objects().buffer(&uniforms),
                    0,
                    target,
                    0,
                    32,
                );
            }
        });

        assert_eq!(bytes, [[1; 16], [2; 16]].concat());
    }

    #[test]
    fn a_table_is_written_in_its_rows() {
        let Some(memory) = memory() else { return };
        // Two whole rows and three entries of the third
        let entries = 2 * TABLE_WIDTH as usize + 3;
        let table = memory.table(TableFormat::R32Float, entries).expect("a table");
        let values: Vec<u8> = (0..entries).flat_map(|i| (i as f32).to_ne_bytes()).collect();

        memory.write_table(&table, &values);
        memory.flush();

        let (width, rows) = table.size();
        let row = width as usize * 4;
        let bytes = read_back(&memory, row * rows as usize, |encoder, target| {
            // SAFETY: the whole table into a buffer as large
            unsafe {
                encoder.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage(
                    memory.objects().table(&table),
                    0,
                    0,
                    MTLOrigin { x: 0, y: 0, z: 0 },
                    MTLSize {
                        width: width as usize,
                        height: rows as usize,
                        depth: 1,
                    },
                    target,
                    0,
                    row,
                    row * rows as usize,
                );
            }
        });

        assert_eq!(&bytes[..values.len()], &values[..]);
    }

    #[test]
    fn what_is_given_back_is_freed_at_the_next_release() {
        let Some(memory) = memory() else { return };
        let buffer = memory.buffer(BufferUse::Vertices, &[0; 64]);
        let id = buffer.id();

        drop(buffer);
        assert!(
            memory.objects().buffers.get(Handle(id)).is_some(),
            "kept until the frame starts"
        );
        memory.release();
        assert!(memory.objects().buffers.get(Handle(id)).is_none());
    }

    #[test]
    fn a_buffer_is_read_back_whole() {
        let Some(memory) = memory() else { return };
        let bytes: Vec<u8> = (0..=255).collect();
        let buffer = memory.buffer(BufferUse::Instances, &bytes);
        let read = memory.read_buffer(&buffer);
        // Copied by commands of its own at the first take, then taken once they are done
        let taken = (0..1000).find_map(|_| {
            let taken = memory.take(&read);

            if taken.is_none() {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            taken
        });

        assert_eq!(taken, Some(Ok(bytes)));
    }

    #[test]
    fn a_read_of_an_image_gone_is_an_error() {
        let Some(memory) = memory() else { return };
        let image = memory.target(TargetFormat::Packed, (4, 4)).expect("a target");
        let read = memory.read(&image, (0, 0, 4, 4));

        drop(image);
        memory.release();

        assert!(memory.take(&read).expect("answered").is_err());
    }

    #[test]
    fn a_read_gives_its_bytes_once() {
        let Some(memory) = memory() else { return };
        let buffer = memory.buffer(BufferUse::Instances, &[7; 4]);
        let read = memory.read_buffer(&buffer);

        assert_eq!(memory.take(&read), None);

        let commands = memory.queue.commandBuffer().expect("a command buffer");

        // Sent after the read's: done once it is
        commands.commit();
        commands.waitUntilCompleted();
        assert_eq!(memory.take(&read), Some(Ok(vec![7; 4])));
        assert!(memory.take(&read).expect("answered").is_err());
    }
}
