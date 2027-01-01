//! The GPU's memory port (`memory::Gpu`) on wgpu: the buffers and tables the layers hold by handle,
//! made and written here, looked up when a pass is encoded (`objects`), destroyed once given back and the commands
//! naming them sent (`release`, after a frame). The groups binding them are made here too, kept by the object each holds
//! as its own (`try_group`: an index, no hashing a draw) and dropped with the first object they bind destroyed.
//!
//! Destroyed, not only dropped: in a browser an object dropped keeps its memory until the garbage collector passes, and
//! the collector does not see how much that is.

use super::device::DEPTH;
use super::mips::Mips;
use super::table;
use crate::memory::{
    ArrayFormat, BlockFormat, BlockFormats, Buffer, BufferUse, GROUP_OBJECTS, Gpu, Handle, Image, ImageLevel,
    ImageSource, Object, Read, Released, Slots, Table, TableFormat, TargetFormat, Wrap,
};
use std::cell::{Ref, RefCell};

/// The depth of a layer's targets off the frame (`TargetFormat::DepthAlone`)
pub const OFFSCREEN_DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// The format of a depth packed in a color (`TargetFormat::Packed`: a scene's depth, `view.wgsl`'s `fragment_depth`)
pub const SCENE_DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// Copies a decoded image of the platform, `size` texels, into layer `layer` of `texture` (RGBA8) with its top-left
/// corner at `origin` (texels), as much of it as the texture holds, straight alpha: its pixels written, the browser's
/// image copied by the GPU (`copy_external_image_to_texture`). `Memory::copy_image`'s, and the engine's for its textures made outside the
/// memory
pub fn copy_image(
    queue: &wgpu::Queue,
    image: ImageSource<'_>,
    (width, height): (u32, u32),
    texture: &wgpu::Texture,
    (layer, (x, y)): (u32, (u32, u32)),
) {
    let destination = wgpu::TexelCopyTextureInfo {
        texture,
        mip_level: 0,
        origin: wgpu::Origin3d { x, y, z: layer },
        aspect: wgpu::TextureAspect::All,
    };
    let extent = wgpu::Extent3d {
        width: width.min(texture.width().saturating_sub(x)),
        height: height.min(texture.height().saturating_sub(y)),
        depth_or_array_layers: 1,
    };

    // The browser's image to copy; pixels written at once
    #[cfg_attr(
        not(target_arch = "wasm32"),
        expect(unused_variables, reason = "the browser's images are WebAssembly's alone")
    )]
    let external = match image {
        ImageSource::Rgba(pixels) => {
            queue.write_texture(
                destination,
                pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: Some(height),
                },
                extent,
            );
            return;
        }
        #[cfg(target_arch = "wasm32")]
        ImageSource::Bitmap(bitmap) => wgpu::ExternalImageSource::ImageBitmap(bitmap.clone()),
        #[cfg(target_arch = "wasm32")]
        ImageSource::Video(video) => wgpu::ExternalImageSource::HTMLVideoElement(video.clone()),
        #[cfg(target_arch = "wasm32")]
        ImageSource::Canvas(canvas) => wgpu::ExternalImageSource::HTMLCanvasElement(canvas.clone()),
    };

    #[cfg(target_arch = "wasm32")]
    queue.copy_external_image_to_texture(
        &wgpu::CopyExternalImageSourceInfo {
            source: external,
            origin: wgpu::Origin2d::ZERO,
            flip_y: false,
        },
        wgpu::CopyExternalImageDestInfo {
            texture: destination.texture,
            mip_level: destination.mip_level,
            origin: destination.origin,
            aspect: destination.aspect,
            color_space: wgpu::PredefinedColorSpace::Srgb,
            // Straight alpha, as decoded: the shaders blend it
            premultiplied_alpha: false,
        },
        extent,
    );
}

/// The texture format of a target of `format` drawn into off the frame
#[must_use]
pub const fn target_format(format: TargetFormat) -> wgpu::TextureFormat {
    match format {
        TargetFormat::Packed => SCENE_DEPTH_FORMAT,
        TargetFormat::Depth => DEPTH,
        TargetFormat::DepthAlone => OFFSCREEN_DEPTH,
        TargetFormat::Ids => wgpu::TextureFormat::R32Uint,
        TargetFormat::Heat => wgpu::TextureFormat::Rgba16Float,
        TargetFormat::GroundPoints => wgpu::TextureFormat::Rg32Uint,
        TargetFormat::Colors => wgpu::TextureFormat::Rgba8Unorm,
    }
}

/// The objects behind the handles, by number (`memory::Slots`: a number given back is not given again before
/// `release`)
#[derive(Default)]
pub struct Objects {
    buffers: Slots<wgpu::Buffer>,
    tables: Slots<(wgpu::Texture, wgpu::TextureView)>,
    /// The textures behind the images, by number: made here (`Gpu::array`: a raster source's pool), or given
    /// (`Memory::keep_image`)
    images: Slots<(wgpu::Texture, wgpu::TextureView)>,
}

impl Objects {
    /// The buffer behind `buffer`
    #[must_use]
    pub fn buffer(&self, buffer: &Buffer) -> &wgpu::Buffer {
        self.buffers
            .get(Handle(buffer.id()))
            .unwrap_or_else(|| unreachable!("a live handle's buffer is kept"))
    }

    /// The view of a table or an image by its number, none once freed
    #[must_use]
    pub fn view(&self, object: Object) -> Option<&wgpu::TextureView> {
        match object {
            Object::Table(id) => self.tables.get(Handle(id)).map(|(_, view)| view),
            Object::Image(id) => self.images.get(Handle(id)).map(|(_, view)| view),
            Object::Buffer(_) | Object::Read(_) => None,
        }
    }

    /// A view of the whole of a target (`Gpu::target`), as a pass draws into it: its colors, or its depth and stencil;
    /// none for another image or once freed
    #[must_use]
    pub fn attachment(&self, image: &Image) -> Option<wgpu::TextureView> {
        self.layer_attachment(image, 0)
    }

    /// The same of an array's layer `layer` (`Gpu::target_layers`)
    #[must_use]
    pub fn layer_attachment(&self, image: &Image, layer: u32) -> Option<wgpu::TextureView> {
        self.array(image).map(|texture| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                mip_level_count: Some(1),
                base_array_layer: layer,
                array_layer_count: Some(1),
                ..Default::default()
            })
        })
    }

    /// The texture of an image, an array (`Gpu::array`) or another, none once freed: what the engine copies the host's
    /// images into, and the mask cuts
    #[must_use]
    pub fn array(&self, image: &Image) -> Option<&wgpu::Texture> {
        self.images.get(Handle(image.id())).map(|(texture, _)| texture)
    }

    /// The buffer behind `object`, when it is a live buffer's
    #[must_use]
    pub fn buffer_of(&self, object: Object) -> Option<&wgpu::Buffer> {
        match object {
            Object::Buffer(id) => self.buffers.get(Handle(id)),
            Object::Table(_) | Object::Image(_) | Object::Read(_) => None,
        }
    }

    fn texture(&self, table: &Table) -> &(wgpu::Texture, wgpu::TextureView) {
        self.tables
            .get(Handle(table.id()))
            .unwrap_or_else(|| unreachable!("a live handle's table is kept"))
    }
}

/// What a group binds: its layout, its uniforms and the other objects it binds, by number, and what it is kept
/// by: its own uniforms, or its first table when its uniforms are shared, a slot read per draw (a vector layer's
/// sublayers, bound by each of its tiles' groups). An owner keeps a few (`KEPT`: the ground's draws, a slot each of
/// one buffer, bind other pools). It is dropped with the first of its objects freed, and made again on its next use;
/// one binding other objects than those kept is made beside them, the oldest let go past `KEPT`. What else it binds
/// (its layout, a sampler, an empty table of the engine's) lives as long as the engine's `Shared`: never in the key
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupKey {
    /// Its layout's number among those read from the modules (`encode`)
    pub layout: u32,
    /// The number of its uniforms buffer
    pub own: u32,
    /// What it is kept by, an object no other group holds as its own: its uniforms, else its first table or image (a
    /// group without uniforms: the scene's depth the labels read)
    pub owner: Object,
    /// The other objects it binds (`memory::Group`'s)
    pub binds: [Option<Object>; GROUP_OBJECTS],
    /// How its linear sampler reads past its image's edges (`memory::Group`'s)
    pub wrap: [Wrap; 2],
}

/// Groups by the number of what they are kept by, a few each
type Kept = Vec<Vec<(GroupKey, wgpu::BindGroup)>>;

/// The groups an owner keeps at most: those of a frame's few draws that take the same textures in other company. Fewer,
/// and a group is made again at every frame; more, and what it holds is let go later
const KEPT: usize = 4;

/// The memory of a device
pub struct Memory {
    device: wgpu::Device,
    queue: wgpu::Queue,
    objects: RefCell<Objects>,
    released: Released,
    /// By the number of what they are kept by, a buffer's then a table's
    groups: RefCell<[Kept; 3]>,
    /// The mipmaps' pipeline (`Gpu::image`, `make_mips`), made with the first image mipmapped
    mips: std::cell::OnceCell<Mips>,
    /// The textures, and their layer, given their first level since the last frame: their mipmaps still to compute
    /// (`encode_mips`)
    unmipped: RefCell<Vec<(wgpu::Texture, u32)>>,
    /// The reads asked (`Gpu::read`), on their way back (`encode_reads`, `map_reads`)
    reads: RefCell<Slots<Reading>>,
}

/// A read on its way back: asked (the image and its region), copied into a buffer (its rows' bytes, its region's
/// size), the buffer mapped (once the GPU answers), or done
enum Reading {
    Asked(Object, (u32, u32, u32, u32)),
    Copied(wgpu::Buffer, u32, (u32, u32), Mapped),
    Failed,
}

impl Memory {
    /// The queue it writes through, and the frames are sent on: what the engine copies the host's images with
    #[must_use]
    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// Computes the mipmaps of an array's `layers` (`Gpu::target_layers` mipmapped) from their first level, into
    /// `encoder` after the passes that drew them; nothing for an image of a single level
    pub fn make_mips(&self, encoder: &mut wgpu::CommandEncoder, image: &Image, layers: &[u32]) {
        let Some(texture) = self
            .objects()
            .array(image)
            .filter(|texture| texture.mip_level_count() > 1)
            .cloned()
        else {
            return;
        };

        self.generate_mips(encoder, &texture, layers);
    }

    /// Computes the mipmaps of `texture`'s `layers` into `encoder`. Their numbers are given in a buffer whose handle is
    /// dropped here: destroyed by the next `release`, once `encoder` is sent
    fn generate_mips(&self, encoder: &mut wgpu::CommandEncoder, texture: &wgpu::Texture, layers: &[u32]) {
        if layers.is_empty() {
            return;
        }

        let bytes: Vec<u8> = layers.iter().flat_map(|layer| layer.to_le_bytes()).collect();
        let numbers = self.buffer(BufferUse::Storage, &bytes);

        self.mips.get_or_init(|| Mips::new(&self.device)).generate(
            &self.device,
            encoder,
            texture,
            (self.objects().buffer(&numbers), layers.len() as u32),
        );
    }

    /// Computes the mipmaps of the images given since the last frame (`Gpu::image`, `copy_image`) into `encoder`,
    /// before anything it draws reads them: one submission a frame, however many tiles arrived
    pub fn encode_mips(&self, encoder: &mut wgpu::CommandEncoder) {
        for (texture, layer) in self.unmipped.borrow_mut().drain(..) {
            self.generate_mips(encoder, &texture, &[layer]);
        }
    }

    /// The memory of `device`, written through `queue`
    #[must_use]
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        Self {
            device: device.clone(),
            queue: queue.clone(),
            objects: RefCell::default(),
            released: Released::default(),
            groups: RefCell::default(),
            mips: std::cell::OnceCell::new(),
            unmipped: RefCell::default(),
            reads: RefCell::default(),
        }
    }

    /// Records the copies of the reads asked since the last frame into `encoder`, after what it draws: their images'
    /// regions, or their buffers whole, into buffers to map once it is submitted (`map_reads`)
    pub fn encode_reads(&self, encoder: &mut wgpu::CommandEncoder) {
        let objects = self.objects.borrow();

        for reading in self.reads.borrow_mut().values_mut() {
            let &mut Reading::Asked(image, (x, y, width, height)) = reading else {
                continue;
            };
            // A buffer read whole, as one row of its bytes
            if let Some(source) = objects.buffer_of(image) {
                let size = source.size();
                let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("read"),
                    size,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                });

                encoder.copy_buffer_to_buffer(source, 0, &buffer, 0, size);
                *reading = Reading::Copied(buffer, size as u32, (size as u32 / 4, 1), Mapped::default());
                continue;
            }
            let Object::Image(id) = image else {
                *reading = Reading::Failed;
                continue;
            };
            let Some((texture, _)) = objects.images.get(Handle(id)) else {
                *reading = Reading::Failed;
                continue;
            };
            let row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("read"),
                size: u64::from(row) * u64::from(height.max(1)),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });

            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x, y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(row),
                        rows_per_image: None,
                    },
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
            *reading = Reading::Copied(buffer, row, (width, height), Mapped::default());
        }
    }

    /// Maps the buffers of the reads copied, once the encoder that copied them is submitted
    pub fn map_reads(&self) {
        for reading in self.reads.borrow_mut().values_mut() {
            if let Reading::Copied(buffer, _, _, mapped) = reading
                && mapped.get().is_none()
                && !mapped.asked()
            {
                mapped.ask();
                map_to_read(buffer, mapped);
            }
        }
    }

    /// The device the objects are made on: the groups binding them
    #[must_use]
    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    /// The objects behind the handles, while a pass is encoded or a group made
    #[must_use]
    pub fn objects(&self) -> Ref<'_, Objects> {
        self.objects.borrow()
    }

    /// An image of the backend's own format kept by handle: drawn into by a pass, bound by a group, destroyed once its
    /// handle is given back. Also a texture a host was given (an immersive session's layer,
    /// `create_texture_from_webgpu_handle`), drawn into as a target of the memory's: wgpu leaves that one to its owner,
    /// its `destroy` does nothing
    pub fn keep_image(&self, texture: wgpu::Texture) -> Image {
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let Handle(id) = self.objects.borrow_mut().images.insert((texture, view));

        Image::new(id, self.released.clone())
    }

    /// A table's texture kept, its handle given
    fn keep(&self, texture: wgpu::Texture, table_format: TableFormat) -> Table {
        let size = (texture.width(), texture.height());
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let Handle(id) = self.objects.borrow_mut().tables.insert((texture, view));

        Table::new(id, table_format, size, self.released.clone())
    }

    /// The group binding what `key` says, made by `make` the first time; none when `make` cannot make it (an object it
    /// binds gone)
    pub fn try_group(
        &self,
        key: GroupKey,
        make: impl FnOnce(&Objects) -> Option<wgpu::BindGroup>,
    ) -> Option<wgpu::BindGroup> {
        let (kind, at) = match key.owner {
            Object::Buffer(id) => (0, id as usize),
            Object::Table(id) => (1, id as usize),
            Object::Image(id) => (2, id as usize),
            Object::Read(_) => unreachable!("no group is kept by a read"),
        };

        if let Some((_, group)) = self.groups.borrow()[kind]
            .get(at)
            .and_then(|kept| kept.iter().find(|(kept, _)| *kept == key))
        {
            return Some(group.clone());
        }

        let group = make(&self.objects())?;
        let groups = &mut self.groups.borrow_mut()[kind];

        if groups.len() <= at {
            groups.resize_with(at + 1, Vec::new);
        }

        let kept = &mut groups[at];

        if kept.len() == KEPT {
            kept.remove(0);
        }
        kept.push((key, group.clone()));

        Some(group)
    }
}

/// The texture format of a table's entries
const fn format(format: TableFormat) -> wgpu::TextureFormat {
    match format {
        TableFormat::R8 => wgpu::TextureFormat::R8Unorm,
        TableFormat::R32Float => wgpu::TextureFormat::R32Float,
        TableFormat::Rg32Float => wgpu::TextureFormat::Rg32Float,
        TableFormat::Rgba32Float => wgpu::TextureFormat::Rgba32Float,
        TableFormat::Rgba8 => wgpu::TextureFormat::Rgba8Unorm,
        TableFormat::Rgba8Uint => wgpu::TextureFormat::Rgba8Uint,
        TableFormat::Rg32Uint => wgpu::TextureFormat::Rg32Uint,
        TableFormat::Rgba32Uint => wgpu::TextureFormat::Rgba32Uint,
    }
}

impl Memory {
    /// A target of `target_format` at its size, an array of `layers` when given (`Gpu::target_layers`), its view a
    /// group binds whole (an array's as an array)
    fn target_of(
        &self,
        target_format: TargetFormat,
        (width, height): (u32, u32),
        (layers, mipmapped): (Option<u32>, bool),
    ) -> Result<Image, String> {
        let limits = self.device.limits();
        let count = layers.unwrap_or(1);

        if width.max(height) > limits.max_texture_dimension_2d || count > limits.max_texture_array_layers {
            return Err(format!("{count} targets of {width} × {height}, past the GPU's"));
        }
        // `Mips` draws RGBA8 colors only
        if mipmapped && target_format != TargetFormat::Colors {
            return Err(format!("a target of {target_format:?} mipmapped"));
        }

        let (format, usage, aspect) = match target_format {
            // A probe's block copied out (`engine::surface`)
            TargetFormat::Packed => (
                SCENE_DEPTH_FORMAT,
                wgpu::TextureUsages::COPY_SRC,
                wgpu::TextureAspect::All,
            ),
            // Its depth read (compared), its stencil tested and marked by the draws
            TargetFormat::Depth => (DEPTH, wgpu::TextureUsages::empty(), wgpu::TextureAspect::DepthOnly),
            // A layer's own depth off the frame, not read
            TargetFormat::DepthAlone => (
                OFFSCREEN_DEPTH,
                wgpu::TextureUsages::empty(),
                wgpu::TextureAspect::DepthOnly,
            ),
            // A fill layer's feature under each pixel; the parts of line pieces over the relief, read back
            // (`isard_graphic_engine::renderer::parts`)
            TargetFormat::Ids => (
                self::target_format(target_format),
                wgpu::TextureUsages::COPY_SRC,
                wgpu::TextureAspect::All,
            ),
            // A network's heat map, a vector layer's ground under each pixel and its pixels' colors
            TargetFormat::Heat | TargetFormat::GroundPoints | TargetFormat::Colors => (
                self::target_format(target_format),
                wgpu::TextureUsages::empty(),
                wgpu::TextureAspect::All,
            ),
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("target"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: count.max(1),
            },
            // Its mipmaps computed after the passes into its layers (`make_mips`)
            mip_level_count: if mipmapped {
                width.max(height).max(1).ilog2() + 1
            } else {
                1
            },
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: usage
                | wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | if mipmapped {
                    wgpu::TextureUsages::STORAGE_BINDING
                } else {
                    wgpu::TextureUsages::empty()
                },
            view_formats: &[],
        });
        // The view a group binds; a pass draws into the texture's whole (`Objects::attachment`)
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            aspect,
            dimension: layers.map(|_| wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let Handle(id) = self.objects.borrow_mut().images.insert((texture, view));

        Ok(Image::new(id, self.released.clone()))
    }
}

impl Gpu for Memory {
    fn read(&self, image: &Image, region: (u32, u32, u32, u32)) -> Read {
        let Handle(id) = self.reads.borrow_mut().insert(Reading::Asked(image.object(), region));

        Read::new(id, self.released.clone())
    }

    fn read_buffer(&self, buffer: &Buffer) -> Read {
        let Handle(id) = self
            .reads
            .borrow_mut()
            .insert(Reading::Asked(buffer.object(), (0, 0, 0, 0)));

        Read::new(id, self.released.clone())
    }

    /// Once its buffer is mapped (the frame that copied it submitted, the GPU's answer polled): its rows unpadded
    fn take(&self, read: &Read) -> Option<Result<Vec<u8>, String>> {
        let mut reads = self.reads.borrow_mut();
        let reading = reads.get_mut(Handle(read.id()))?;

        match reading {
            Reading::Asked(..) => None,
            Reading::Failed => Some(Err("a read that could not be made, or was taken already".to_owned())),
            Reading::Copied(buffer, row, (width, height), mapped) => match mapped.get() {
                None => None,
                Some(false) => {
                    buffer.destroy();
                    *reading = Reading::Failed;

                    Some(Err("a read's buffer not mapped".to_owned()))
                }
                Some(true) => {
                    let line = *width as usize * 4;
                    let bytes: Option<Vec<u8>> = buffer.slice(..).get_mapped_range().ok().map(|view| {
                        view.chunks(*row as usize)
                            .take(*height as usize)
                            .flat_map(|chunk| &chunk[..line])
                            .copied()
                            .collect()
                    });

                    buffer.unmap();
                    buffer.destroy();
                    *reading = Reading::Failed;

                    Some(bytes.ok_or_else(|| "a read's range not mapped".to_owned()))
                }
            },
        }
    }

    fn buffer(&self, usage: BufferUse, bytes: &[u8]) -> Buffer {
        let label = match usage {
            BufferUse::Vertices => "vertices",
            BufferUse::Indices => "indices",
            BufferUse::Instances => "instances",
            BufferUse::Storage => "storage",
        };
        let usage = match usage {
            BufferUse::Vertices => wgpu::BufferUsages::VERTEX,
            BufferUse::Indices => wgpu::BufferUsages::INDEX,
            BufferUse::Instances => {
                wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST
            }
            BufferUse::Storage => {
                wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST
            }
        };
        let buffer = buffer(&self.device, (label, usage), bytes);
        let size = buffer.size();
        let Handle(id) = self.objects.borrow_mut().buffers.insert(buffer);

        Buffer::new(id, size, self.released.clone())
    }

    fn uniforms(&self, size: u64) -> Buffer {
        let size = size.max(16).next_multiple_of(16);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let Handle(id) = self.objects.borrow_mut().buffers.insert(buffer);

        Buffer::new(id, size, self.released.clone())
    }

    fn write(&self, buffer: &Buffer, offset: u64, bytes: &[u8]) {
        self.queue.write_buffer(self.objects().buffer(buffer), offset, bytes);
    }

    fn table(&self, table_format: TableFormat, entries: usize) -> Result<Table, String> {
        let texture = table::texture(&self.device, "table", format(table_format), entries)?;

        Ok(self.keep(texture, table_format))
    }

    fn grid(&self, table_format: TableFormat, (width, rows): (u32, u32)) -> Result<Table, String> {
        let most = self.device.limits().max_texture_dimension_2d;

        if width > most || rows > most {
            return Err(format!("a grid of {width} × {rows}, the GPU takes {most}"));
        }

        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("grid"),
            size: wgpu::Extent3d {
                width,
                height: rows,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: format(table_format),
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        Ok(self.keep(texture, table_format))
    }

    fn write_rows(&self, table: &Table, row: u32, bytes: &[u8]) {
        table::write_from(&self.queue, &self.objects().texture(table).0, row, bytes);
    }

    fn atlas(
        &self,
        array_format: ArrayFormat,
        (width, height): (u32, u32),
        layers: Option<u32>,
    ) -> Result<Image, String> {
        let limits = self.device.limits();
        let count = layers.unwrap_or(1);

        if width.max(height) > limits.max_texture_dimension_2d || count > limits.max_texture_array_layers {
            return Err(format!("{count} images of {width} × {height}, past the GPU's"));
        }

        // Colors filtered, and drawn into by the mask (`renderer::pages::slots`) and the host's image copies (a render
        // attachment, as the browser's copies ask); altitudes read with `textureLoad` (R32Float cannot be filtered
        // everywhere); a glyph's distances filtered
        let format = texture_format(array_format);
        let usage = if array_format == ArrayFormat::Rgba8 {
            wgpu::TextureUsages::RENDER_ATTACHMENT
        } else {
            wgpu::TextureUsages::empty()
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("atlas"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: count.max(1),
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: usage | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(if layers.is_some() {
                wgpu::TextureViewDimension::D2Array
            } else {
                wgpu::TextureViewDimension::D2
            }),
            ..Default::default()
        });
        let Handle(id) = self.objects.borrow_mut().images.insert((texture, view));

        Ok(Image::new(id, self.released.clone()))
    }

    fn target(&self, target_format: TargetFormat, size: (u32, u32)) -> Result<Image, String> {
        self.target_of(target_format, size, (None, false))
    }

    fn target_layers(
        &self,
        target_format: TargetFormat,
        size: (u32, u32),
        layers: u32,
        mipmapped: bool,
    ) -> Result<Image, String> {
        self.target_of(target_format, size, (Some(layers), mipmapped))
    }

    fn write_region(&self, atlas: &Image, layer: u32, (x, y): (u32, u32), (width, height): (u32, u32), bytes: &[u8]) {
        let objects = self.objects();
        let Some(texture) = objects.array(atlas) else {
            return;
        };
        let texel = texture.format().block_copy_size(None).unwrap_or(4);

        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: layer },
                aspect: wgpu::TextureAspect::All,
            },
            bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * texel),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
    }

    fn image(&self, rgba: &[u8], (width, height): (u32, u32), mipmapped: bool) -> Result<Image, String> {
        let most = self.device.limits().max_texture_dimension_2d;

        if width.max(height) > most || width == 0 || height == 0 {
            return Err(format!("an image of {width} × {height}, past the GPU's"));
        }
        if rgba.len() < (width * height) as usize * 4 {
            return Err(format!("an image of {width} × {height}: {} bytes", rgba.len()));
        }

        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("image"),
            size,
            mip_level_count: if mipmapped {
                size.max_mips(wgpu::TextureDimension::D2)
            } else {
                1
            },
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: Mips::FORMAT,
            // Written by the compute pass of its mipmaps, each level from the one above it
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::STORAGE_BINDING,
            view_formats: &[],
        });

        self.queue.write_texture(
            texture.as_image_copy(),
            &rgba[..(width * height) as usize * 4],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: None,
            },
            size,
        );
        if mipmapped {
            self.unmipped.borrow_mut().push((texture.clone(), 0));
        }

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let Handle(id) = self.objects.borrow_mut().images.insert((texture, view));

        Ok(Image::new(id, self.released.clone()))
    }

    fn compressed(&self, format: BlockFormat, levels: &[ImageLevel<'_>]) -> Result<Image, String> {
        let texture_format = block_format(format);

        if !self.device.features().contains(texture_format.required_features()) {
            return Err(format!("{format:?} images: not read by this GPU"));
        }
        if !format.fit(levels) {
            return Err(format!("{format:?} image: its levels do not make a mip chain"));
        }

        let (width, height) = levels[0].size;

        let (block_side, block) = format.block();

        if !width.is_multiple_of(block_side) || !height.is_multiple_of(block_side) {
            return Err(format!(
                "{format:?} image of {width} × {height}: its sides are not multiples of {block_side}, as WebGPU asks"
            ));
        }

        let most = self.device.limits().max_texture_dimension_2d;

        if width.max(height) > most {
            return Err(format!("an image of {width} × {height}, past the GPU's"));
        }

        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("compressed image"),
            size,
            mip_level_count: levels.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: texture_format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        for (level, data) in levels.iter().enumerate() {
            let extent = size
                .mip_level_size(level as u32, wgpu::TextureDimension::D2)
                .physical_size(texture_format);

            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                data.data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(extent.width / block_side * block as u32),
                    rows_per_image: Some(extent.height / block_side),
                },
                extent,
            );
        }

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let Handle(id) = self.objects.borrow_mut().images.insert((texture, view));

        Ok(Image::new(id, self.released.clone()))
    }

    fn block_formats(&self) -> BlockFormats {
        let features = self.device.features();

        BlockFormats {
            astc: features.contains(wgpu::Features::TEXTURE_COMPRESSION_ASTC),
            bptc: features.contains(wgpu::Features::TEXTURE_COMPRESSION_BC),
            etc: features.contains(wgpu::Features::TEXTURE_COMPRESSION_ETC2),
            s3tc: features.contains(wgpu::Features::TEXTURE_COMPRESSION_BC),
        }
    }

    fn write_array(&self, array: &Image, layer: u32, bytes: &[u8]) {
        let objects = self.objects();
        let Some(texture) = objects.array(array) else {
            return;
        };
        let side = texture.width();

        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: 0, y: 0, z: layer },
                aspect: wgpu::TextureAspect::All,
            },
            bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes.len() as u32 / side.max(1)),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: side,
                height: side,
                depth_or_array_layers: 1,
            },
        );
    }

    fn copy_image(&self, image: ImageSource<'_>, array: &Image, layer: u32) -> Result<(), String> {
        let objects = self.objects();

        if let Some(texture) = objects.array(array) {
            let size = image.size().unwrap_or((texture.width(), texture.height()));

            copy_image(&self.queue, image, size, texture, (layer, (0, 0)));
            // A picture's mipmaps (`picture`), each level from the one above it
            if texture.mip_level_count() > 1 {
                self.unmipped.borrow_mut().push((texture.clone(), layer));
            }
        }

        Ok(())
    }

    fn copy_image_at(
        &self,
        image: ImageSource<'_>,
        size: (u32, u32),
        picture: &Image,
        origin: (u32, u32),
    ) -> Result<(), String> {
        if let Some(texture) = self.objects().array(picture) {
            copy_image(&self.queue, image, size, texture, (0, origin));
        }

        Ok(())
    }

    fn picture(&self, (width, height): (u32, u32), mipmapped: bool) -> Result<Image, String> {
        if width.max(height) > self.device.limits().max_texture_dimension_2d || width == 0 || height == 0 {
            return Err(format!("a picture of {width} × {height}, past the GPU's"));
        }

        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("picture"),
            size,
            mip_level_count: if mipmapped {
                size.max_mips(wgpu::TextureDimension::D2)
            } else {
                1
            },
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: Mips::FORMAT,
            // Copied into from the browser's images (a render attachment, as their copies ask), its mipmaps computed
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::STORAGE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let Handle(id) = self.objects.borrow_mut().images.insert((texture, view));

        Ok(Image::new(id, self.released.clone()))
    }

    fn release(&self) {
        let freed = std::mem::take(&mut *self.released.borrow_mut());
        let objects = &mut *self.objects.borrow_mut();

        for &object in &freed {
            match object {
                Object::Buffer(id) => {
                    if let Some(buffer) = objects.buffers.remove(Handle(id)) {
                        buffer.destroy();
                    }
                }
                Object::Table(id) => {
                    if let Some((texture, _)) = objects.tables.remove(Handle(id)) {
                        texture.destroy();
                    }
                }
                Object::Image(id) => {
                    if let Some((texture, _)) = objects.images.remove(Handle(id)) {
                        // Given since the last commands, its mipmaps still wait (no frame drawn: the canvas is hidden)
                        self.unmipped.borrow_mut().retain(|(waiting, _)| *waiting != texture);
                        texture.destroy();
                    }
                }
                Object::Read(id) => {
                    if let Some(Reading::Copied(buffer, ..)) = self.reads.borrow_mut().remove(Handle(id)) {
                        buffer.destroy();
                    }
                }
            }
        }
        // Their numbers given again from now on: the groups binding them dropped first
        if !freed.is_empty() {
            for kept in self.groups.borrow_mut().iter_mut().flatten() {
                kept.retain(|(key, _)| !key.binds_any(&freed));
            }
        }
        objects.buffers.release();
        objects.tables.release();
        objects.images.release();
        self.reads.borrow_mut().release();
    }
}

impl GroupKey {
    /// Whether it binds one of `objects`
    fn binds_any(&self, objects: &[Object]) -> bool {
        objects.contains(&Object::Buffer(self.own)) || self.binds.iter().flatten().any(|bound| objects.contains(bound))
    }
}

/// The texture format of an image given whole
const fn block_format(format: BlockFormat) -> wgpu::TextureFormat {
    use wgpu::TextureFormat as F;

    match format {
        BlockFormat::Rgba8 => F::Rgba8Unorm,
        BlockFormat::Bc1 => F::Bc1RgbaUnorm,
        BlockFormat::Bc3 => F::Bc3RgbaUnorm,
        BlockFormat::Bc7 => F::Bc7RgbaUnorm,
        BlockFormat::Etc2Rgb => F::Etc2Rgb8Unorm,
        BlockFormat::Etc2Rgba => F::Etc2Rgba8Unorm,
        BlockFormat::Astc4x4 => F::Astc {
            block: wgpu::AstcBlock::B4x4,
            channel: wgpu::AstcChannel::Unorm,
        },
    }
}

/// wgpu's format of an array's texels (`memory::ArrayFormat`: the page's names and checks are its)
#[must_use]
pub const fn texture_format(format: ArrayFormat) -> wgpu::TextureFormat {
    match format {
        ArrayFormat::Rgba8 => wgpu::TextureFormat::Rgba8Unorm,
        ArrayFormat::R32Float => wgpu::TextureFormat::R32Float,
        ArrayFormat::R8 => wgpu::TextureFormat::R8Unorm,
        ArrayFormat::R8Uint => wgpu::TextureFormat::R8Uint,
        ArrayFormat::R16Uint => wgpu::TextureFormat::R16Uint,
        ArrayFormat::R16Sint => wgpu::TextureFormat::R16Sint,
        ArrayFormat::R32Uint => wgpu::TextureFormat::R32Uint,
        ArrayFormat::Rg16Uint => wgpu::TextureFormat::Rg16Uint,
        ArrayFormat::Rg32Float => wgpu::TextureFormat::Rg32Float,
        ArrayFormat::Rgba8Uint => wgpu::TextureFormat::Rgba8Uint,
        ArrayFormat::Rgba16Uint => wgpu::TextureFormat::Rgba16Uint,
        ArrayFormat::Rgba32Float => wgpu::TextureFormat::Rgba32Float,
    }
}

/// A buffer of `usage`, named `label` in the GPU's captures, holding `bytes`, zeros after them up to 4 bytes (a buffer
/// is never empty)
#[inline(never)]
fn buffer(device: &wgpu::Device, (label, usage): (&str, wgpu::BufferUsages), bytes: &[u8]) -> wgpu::Buffer {
    use wgpu::util::DeviceExt as _;

    let mut contents = std::borrow::Cow::Borrowed(bytes);

    if bytes.len() < 4 {
        contents.to_mut().resize(4, 0);
    }

    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: &contents,
        usage,
    })
}

/// Whether a buffer mapped to be read is (`map_to_read`): None until the GPU answers, then whether it could be. Shared
/// with the callback of the mapping, which a native backend may call from another thread
#[derive(Clone, Default)]
pub struct Mapped(std::sync::Arc<std::sync::atomic::AtomicU8>);

impl Mapped {
    /// Not mapped yet, mapped, or failed; and asked to be mapped, not answered yet
    const STATES: [Option<bool>; 3] = [None, Some(true), Some(false)];
    const ASKED: u8 = 3;

    /// Whether it was asked to be mapped and the GPU has not answered
    #[must_use]
    pub fn asked(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::Acquire) == Self::ASKED
    }

    /// Marks it asked to be mapped
    pub fn ask(&self) {
        self.0.store(Self::ASKED, std::sync::atomic::Ordering::Release);
    }

    /// None until the GPU answers, then whether the buffer could be mapped
    #[must_use]
    pub fn get(&self) -> Option<bool> {
        Self::STATES
            .get(usize::from(self.0.load(std::sync::atomic::Ordering::Acquire)))
            .copied()
            .flatten()
    }

    /// Sets the answer (None: not mapped yet)
    pub fn set(&self, mapped: Option<bool>) {
        let state = Self::STATES.iter().position(|&s| s == mapped).unwrap_or(0);

        self.0.store(state as u8, std::sync::atomic::Ordering::Release);
    }
}

/// Maps `buffer` to be read, `mapped` set once done (to whether it could be)
pub fn map_to_read(buffer: &wgpu::Buffer, mapped: &Mapped) {
    let mapped = mapped.clone();

    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| mapped.set(Some(result.is_ok())));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_goes_with_the_first_object_it_binds_freed() {
        let key = GroupKey {
            layout: 0,
            own: 1,
            owner: Object::Buffer(1),
            binds: {
                let mut binds = [None; GROUP_OBJECTS];

                binds[..2].copy_from_slice(&[Some(Object::Table(1)), Some(Object::Table(2))]);
                binds
            },
            wrap: [Wrap::Clamp; 2],
        };

        assert!(key.binds_any(&[Object::Table(2)]));
        assert!(key.binds_any(&[Object::Buffer(1)]));
        // A buffer and a table are numbered apart
        assert!(!key.binds_any(&[Object::Buffer(2), Object::Table(3)]));
        assert!(!key.binds_any(&[]));
    }
}
