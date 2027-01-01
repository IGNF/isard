//! What a scene keeps on the GPU, said in plain types: buffers (vertices, indices, uniforms) and tables (the textures
//! the shaders read an entry per texel, `TABLE_WIDTH` wide), made and written through a port its backend implements
//! (`Gpu`: `wgpu::Memory`, `metal::Memory`), each by a handle the backend maps to its own object (`Slots`), bound in
//! groups (`Group`). A layer holds handles, never a GPU object: any backend then draws its lists from the same
//! resources.
//!
//! Systems level: it knows no layer, no material and no frame; what a draw binds is said by the renderer.
//!
//! A handle is owned (`Buffer`, `Table`): dropped, it goes back to the backend, which frees its object once the lists
//! that could name it are made again (`Released`), so that a list encoded meanwhile never finds another's object under
//! it. The bytes a layer writes are borrowed for the call, copied by the backend as it uploads them (as
//! `wgpu::Queue::write_*` copies): no copy is added on the way.
//!
//! The handles are not `Send`: a scene and its backend run on one thread (the page's in WebAssembly, the host's main
//! thread natively), the threads of a native host making only bytes (decoded tiles, meshes) that it then gives the
//! scene.

#[cfg(feature = "testing")]
mod numbers;
mod slots;

#[cfg(feature = "testing")]
pub use numbers::Numbers;
pub use slots::Slots;

use std::cell::RefCell;
use std::rc::Rc;

/// Width of the tables: 4096, which every WebGPU device supports (`maxTextureDimension2D`: 8192 at least, 4096 in
/// compatibility mode). WGSL:
/// `table_texel(i)` (`TABLE_WGSL`)
pub const TABLE_WIDTH: u32 = 4096;
const _: () = assert!(TABLE_WIDTH == 1 << 12, "TABLE_WGSL's mask and shift");

/// Bytes of the largest buffer every WebGPU device holds (`maxBufferSize`, 256 MB), and the most the devices are asked
/// for (`wgpu::Limits::downlevel_defaults`): what a file may expand into is bounded by it before it is made
pub const MAX_BUFFER_BYTES: usize = 256 << 20;

/// WGSL of the tables: `table_texel(i)`, the texel of entry `i` (`TABLE_WIDTH` entries a row)
pub const TABLE_WGSL: &str =
    "fn table_texel(i: u32) -> vec2<i32> { return vec2<i32>(i32(i & 4095u), i32(i >> 12u)); }\n";

/// What a buffer holds
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BufferUse {
    /// A mesh's vertices
    Vertices,
    /// A mesh's indices (u32)
    Indices,
    /// A draw's instances (a vector tile's line pieces), written again by the layer (`Gpu::write`) and read back
    /// (`Gpu::read_buffer`: the pieces sorted by their parts over the relief)
    Instances,
    /// Read and written by compute kernels (`compute`), read as vertices or instances too (a tile's splats' order,
    /// projected), written by the layer (`Gpu::write`)
    Storage,
}

/// Bytes between the slots of a buffer of uniforms read at an offset a draw (a tile's, a node's, a sublayer's):
/// WebGPU's alignment of a uniform buffer's offset, every backend's
pub const UNIFORM_SLOT: u32 = 256;

/// What a target holds (`Gpu::target`): what a pass of the frame draws into and a later one reads (the frame
/// graph's resources: the sun's map, the scene's depth)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetFormat {
    /// A depth packed in a color (RGBA8: 24 bits of depth, the alpha 0 where nothing was drawn), as the layers' depth
    /// step writes it
    Packed,
    /// A depth and its stencil, its depth read compared (the sun's map)
    Depth,
    /// A depth alone, 32 bits, not read (a layer's own depth off the frame: `draw::OFFSCREEN`)
    DepthAlone,
    /// A number a pixel, 32 bits unsigned (a fill layer's feature under each pixel over the relief)
    Ids,
    /// Weights summed, half floats (a network's heat map: its lines added, then blurred)
    Heat,
    /// A point of the ground a pixel, two 32-bit integers (a vector layer's ground under each pixel over the relief)
    GroundPoints,
    /// Colors, RGBA8, in the layers of an array (`Gpu::target_layers`: a vector layer's pixels' colors over the
    /// relief, a varied fill sublayer each)
    Colors,
}

/// The format of an image given whole, its mip levels with it (`Gpu::compressed`): a 3D tile's KTX2 image transcoded for
/// the GPU (`isard_graphic_engine::formats::ktx2`), an opaque image compressed (`isard_graphic_engine::formats::texture`), as the page's
/// decoding workers make them
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockFormat {
    /// RGBA8, uncompressed (a GPU of none of the others)
    Rgba8,
    /// BC1 (S3TC DXT1)
    Bc1,
    /// BC3 (S3TC DXT5)
    Bc3,
    /// BC7 (BPTC)
    Bc7,
    /// ETC2 RGB (ETC1 read as ETC2)
    Etc2Rgb,
    /// ETC2 RGBA (with EAC alpha)
    Etc2Rgba,
    /// ASTC of 4 × 4 blocks, LDR
    Astc4x4,
}

impl BlockFormat {
    /// Every format, each at the place of its number
    const ALL: [Self; 7] = [
        Self::Rgba8,
        Self::Bc1,
        Self::Bc3,
        Self::Bc7,
        Self::Etc2Rgb,
        Self::Etc2Rgba,
        Self::Astc4x4,
    ];

    /// Its number, as it crosses from a decoding worker to the page's engine
    #[must_use]
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// The format of a `number`, None for one of none
    #[must_use]
    pub fn from_number(number: u32) -> Option<Self> {
        Self::ALL.get(number as usize).copied()
    }

    /// The side of its blocks (texels) and their bytes
    #[must_use]
    pub const fn block(self) -> (u32, usize) {
        match self {
            Self::Rgba8 => (1, 4),
            Self::Bc1 | Self::Etc2Rgb => (4, 8),
            Self::Bc3 | Self::Bc7 | Self::Etc2Rgba | Self::Astc4x4 => (4, 16),
        }
    }

    /// The bytes of a level of `width` × `height` texels; None for a side that is not positive
    #[must_use]
    pub const fn level_bytes(self, (width, height): (u32, u32)) -> Option<usize> {
        if width == 0 || height == 0 {
            return None;
        }

        let (side, bytes) = self.block();

        Some(width.div_ceil(side) as usize * height.div_ceil(side) as usize * bytes)
    }

    /// Whether `levels` make an image's mip chain: each the bytes of its size, its size halved from the one before (as
    /// the GPU takes them), at least one
    #[must_use]
    pub fn fit(self, levels: &[ImageLevel<'_>]) -> bool {
        let Some(first) = levels.first() else {
            return false;
        };

        levels.iter().enumerate().all(|(k, level)| {
            let expected = ((first.size.0 >> k).max(1), (first.size.1 >> k).max(1));

            level.size == expected && self.level_bytes(level.size) == Some(level.data.len())
        })
    }
}

/// A mip level of an image given whole (`Gpu::compressed`): its size (texels) and its blocks, row after row
#[derive(Clone, Copy, Debug)]
pub struct ImageLevel<'a> {
    /// Width and height in texels
    pub size: (u32, u32),
    /// Its blocks
    pub data: &'a [u8],
}

/// The compressed formats a GPU reads (the page's `TextureFormats`): what a 3D tile's images are made in
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the page's `TextureFormats`, a flag per family the GPU reads"
)]
pub struct BlockFormats {
    /// ASTC
    pub astc: bool,
    /// BC7 (BPTC)
    pub bptc: bool,
    /// ETC2
    pub etc: bool,
    /// BC1 to BC3 (S3TC)
    pub s3tc: bool,
}

/// The format of the texels of an array of images (a raster source's pool of tiles), of an atlas (the glyphs', the
/// icons') or of an application's texture (a shader layer's: its names those the page gives)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ArrayFormat {
    /// Four bytes, read as 0 to 1 and filtered (a tile's colors, straight alpha; an icon's, premultiplied)
    Rgba8,
    /// One float, read unfiltered (a tile's altitudes)
    R32Float,
    /// One byte, read as 0 to 1 and filtered (a glyph's signed distances)
    R8,
    /// One byte, read as an integer
    R8Uint,
    /// Two bytes, read as an unsigned integer
    R16Uint,
    /// Two bytes, read as a signed integer
    R16Sint,
    /// Four bytes, read as an integer
    R32Uint,
    /// Two 16-bit integers
    Rg16Uint,
    /// Two floats, read unfiltered
    Rg32Float,
    /// Four bytes, read as integers
    Rgba8Uint,
    /// Four 16-bit integers
    Rgba16Uint,
    /// Four floats, read unfiltered
    Rgba32Float,
}

impl ArrayFormat {
    /// The formats an application names (a shader layer's textures), by their names
    pub const NAMED: [(&'static str, Self); 12] = [
        ("r8", Self::R8),
        ("r8ui", Self::R8Uint),
        ("r16ui", Self::R16Uint),
        ("r16i", Self::R16Sint),
        ("r32ui", Self::R32Uint),
        ("r32f", Self::R32Float),
        ("rg16ui", Self::Rg16Uint),
        ("rg32f", Self::Rg32Float),
        ("rgba8", Self::Rgba8),
        ("rgba8ui", Self::Rgba8Uint),
        ("rgba16ui", Self::Rgba16Uint),
        ("rgba32f", Self::Rgba32Float),
    ];

    /// The format of this name (`NAMED`)
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Self::NAMED.iter().find(|(n, _)| *n == name).map(|&(_, format)| format)
    }

    /// Bytes of a texel
    #[must_use]
    pub const fn bytes(self) -> usize {
        match self {
            Self::R8 | Self::R8Uint => 1,
            Self::R16Uint | Self::R16Sint => 2,
            Self::Rgba8 | Self::R32Float | Self::R32Uint | Self::Rg16Uint | Self::Rgba8Uint => 4,
            Self::Rg32Float | Self::Rgba16Uint => 8,
            Self::Rgba32Float => 16,
        }
    }

    /// The WGSL scalar its texels are read as (`texture_2d<…>`)
    #[must_use]
    pub const fn sample(self) -> &'static str {
        match self {
            Self::Rgba8 | Self::R8 | Self::R32Float | Self::Rg32Float | Self::Rgba32Float => "f32",
            Self::R16Sint => "i32",
            Self::R8Uint | Self::R16Uint | Self::R32Uint | Self::Rg16Uint | Self::Rgba8Uint | Self::Rgba16Uint => "u32",
        }
    }

    /// Whether its texels can be filtered (sampled linearly): the normalized bytes alone
    #[must_use]
    pub const fn filterable(self) -> bool {
        matches!(self, Self::Rgba8 | Self::R8)
    }
}

/// The format of a table's entries
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableFormat {
    /// One byte, read as 0 to 1 (a feature's visibility)
    R8,
    /// One float (a feature's value)
    R32Float,
    /// Two floats (a line's feature and length)
    Rg32Float,
    /// Four floats (a feature's style texels, a block's anchors)
    Rgba32Float,
    /// Four bytes, read as 0 to 1 (a ramp's colors)
    Rgba8,
    /// Four bytes, read as integers (a page table's cells: a tile's slot and level)
    Rgba8Uint,
    /// Two u32 (a square's range of triangles)
    Rg32Uint,
    /// Four u32 (a triangle's corners and feature, as bits)
    Rgba32Uint,
}

impl TableFormat {
    /// Bytes of an entry
    #[must_use]
    pub const fn bytes(self) -> usize {
        match self {
            Self::R8 => 1,
            Self::R32Float | Self::Rgba8 | Self::Rgba8Uint => 4,
            Self::Rg32Float | Self::Rg32Uint => 8,
            Self::Rgba32Float | Self::Rgba32Uint => 16,
        }
    }
}

/// The size of a table of `entries` (one at least): as wide as they are up to `TABLE_WIDTH`, as many rows as they need
#[must_use]
pub fn table_size(entries: usize) -> (u32, u32) {
    let entries = u32::try_from(entries.max(1)).unwrap_or(u32::MAX);

    (entries.min(TABLE_WIDTH), entries.div_ceil(TABLE_WIDTH))
}

/// An object of the backend's, by its number: what a handle names, what it gives back when dropped (`Released`),
/// what a backend's group binds
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Object {
    /// A buffer, by its number
    Buffer(u32),
    /// A table, by its number
    Table(u32),
    /// A texture the backend made itself (`Image`), by its number
    Image(u32),
    /// A read back asked of the backend (`Read`), by its number
    Read(u32),
}

/// The objects given back since the backend last freed them, shared by its handles (one thread: see the module)
pub type Released = Rc<RefCell<Vec<Object>>>;

/// A buffer of the backend's, by its number; given back when dropped
#[derive(Debug)]
pub struct Buffer {
    id: u32,
    size: u64,
    released: Released,
}

impl Buffer {
    /// The backend's handle (`id`) of a buffer of `size` bytes, given back into `released` when dropped. For a backend
    /// only, as its `Gpu::buffer` makes one: `id` names a live object of its own, no other handle naming it
    #[must_use]
    pub fn new(id: u32, size: u64, released: Released) -> Self {
        Self { id, size, released }
    }

    /// Its number in the backend
    #[must_use]
    pub fn id(&self) -> u32 {
        self.id
    }

    /// The object it names
    #[must_use]
    pub fn object(&self) -> Object {
        Object::Buffer(self.id)
    }

    /// Its bytes
    #[must_use]
    pub fn size(&self) -> u64 {
        self.size
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        self.released.borrow_mut().push(Object::Buffer(self.id));
    }
}

/// An image of the backend's (`Gpu::image`, `Gpu::array`, `Gpu::target`…), by its number; given back when dropped. A
/// group binds it, a pass draws into it when it is a target
#[derive(Debug)]
pub struct Image {
    id: u32,
    released: Released,
}

impl Image {
    /// The backend's handle (`id`) of an image, given back into `released` when dropped. For a backend only: `id` names a
    /// live object of its own, no other handle naming it
    #[must_use]
    pub fn new(id: u32, released: Released) -> Self {
        Self { id, released }
    }

    /// Its number in the backend
    #[must_use]
    pub fn id(&self) -> u32 {
        self.id
    }

    /// The object it names
    #[must_use]
    pub fn object(&self) -> Object {
        Object::Image(self.id)
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        self.released.borrow_mut().push(Object::Image(self.id));
    }
}

/// A read back asked of the backend (`Gpu::read`): an image's region's bytes, row after row packed, once the GPU has
/// drawn what the frame it was asked in drew there (`Gpu::take`); given back when dropped (taken or not)
#[derive(Debug)]
pub struct Read {
    id: u32,
    released: Released,
}

impl Read {
    /// The backend's handle (`id`) of a read, given back into `released` when dropped. For a backend only
    #[must_use]
    pub const fn new(id: u32, released: Released) -> Self {
        Self { id, released }
    }

    /// Its number in the backend's reads
    #[must_use]
    pub const fn id(&self) -> u32 {
        self.id
    }
}

impl Drop for Read {
    fn drop(&mut self) {
        self.released.borrow_mut().push(Object::Read(self.id));
    }
}

/// A table of the backend's, by its number; given back when dropped
#[derive(Debug)]
pub struct Table {
    id: u32,
    format: TableFormat,
    size: (u32, u32),
    released: Released,
}

impl Table {
    /// The backend's handle (`id`) of a table of `format` and `size` (width, rows), given back into `released` when
    /// dropped. For a backend only, as its `Gpu::table` makes one: `id` names a live object of its own, no other handle
    /// naming it
    #[must_use]
    pub fn new(id: u32, format: TableFormat, size: (u32, u32), released: Released) -> Self {
        Self {
            id,
            format,
            size,
            released,
        }
    }

    /// Its number in the backend
    #[must_use]
    pub fn id(&self) -> u32 {
        self.id
    }

    /// The object it names
    #[must_use]
    pub fn object(&self) -> Object {
        Object::Table(self.id)
    }

    /// Its entries' format
    #[must_use]
    pub fn format(&self) -> TableFormat {
        self.format
    }

    /// Its width and rows
    #[must_use]
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The entries it holds
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.size.0 as usize * self.size.1 as usize
    }

    /// Its bytes on the GPU: every row whole
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.capacity() * self.format.bytes()
    }
}

impl Drop for Table {
    fn drop(&mut self) {
        self.released.borrow_mut().push(Object::Table(self.id));
    }
}

/// A copy into a table: `rows` rows from `row`, `width` entries each, from `bytes`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableWrite<'a> {
    /// The first row written
    pub row: u32,
    /// How many rows
    pub rows: u32,
    /// Entries per row
    pub width: u32,
    /// Their bytes, row after row
    pub bytes: &'a [u8],
}

/// The writes of a table's entries from row `row` on (`bytes`, whole entries, no more than the rows after it hold): its
/// whole rows, then what starts the next: what a backend copies into its texture
#[must_use]
pub fn table_writes_from<'a>(table: &Table, row: u32, bytes: &'a [u8]) -> [Option<TableWrite<'a>>; 2] {
    let (width, height) = table.size;

    rows_of((width, height.saturating_sub(row)), table.format.bytes(), bytes)
        .map(|write| write.map(|w| TableWrite { row: w.row + row, ..w }))
}

/// The same for a table of `size` (width, rows) of entries of `texel` bytes: the one cut of a table's writes, for a
/// backend holding the texture alone too (`wgpu::table`)
#[must_use]
pub fn rows_of((width, height): (u32, u32), texel: usize, bytes: &[u8]) -> [Option<TableWrite<'_>>; 2] {
    let width = width as usize;
    let entries = (bytes.len() / texel.max(1)).min(width * height as usize);
    let (rows, rest) = (entries / width.max(1), entries % width.max(1));
    let row = width * texel;
    let whole = (rows > 0).then(|| TableWrite {
        row: 0,
        rows: rows as u32,
        width: width as u32,
        bytes: &bytes[..rows * row],
    });
    let part = (rest > 0).then(|| TableWrite {
        row: rows as u32,
        rows: 1,
        width: rest as u32,
        bytes: &bytes[rows * row..rows * row + rest * texel],
    });

    [whole, part]
}

/// A decoded image of the platform, copied into a layer of an array (`Gpu::copy_image`): a raster tile, a panorama's
/// image, a video's frame thrown onto the scene
#[derive(Clone, Copy)]
pub enum ImageSource<'a> {
    /// RGBA8 pixels, straight alpha, its rows from the north (a native decoder's)
    Rgba(&'a [u8]),
    /// The browser's decoded image (`createImageBitmap`), outside the module's memory
    #[cfg(all(target_arch = "wasm32", feature = "wgpu"))]
    Bitmap(&'a web_sys::ImageBitmap),
    /// A video's current frame in the browser
    #[cfg(all(target_arch = "wasm32", feature = "wgpu"))]
    Video(&'a web_sys::HtmlVideoElement),
    /// A canvas of the browser holding a video's frame, where the GPU copies no video (Firefox's WebGPU)
    #[cfg(all(target_arch = "wasm32", feature = "wgpu"))]
    Canvas(&'a web_sys::HtmlCanvasElement),
}

impl ImageSource<'_> {
    /// The size of the browser's image (width, height); None for pixels, whose size their caller knows
    #[must_use]
    pub fn size(&self) -> Option<(u32, u32)> {
        match self {
            Self::Rgba(_) => None,
            #[cfg(all(target_arch = "wasm32", feature = "wgpu"))]
            Self::Bitmap(bitmap) => Some((bitmap.width(), bitmap.height())),
            #[cfg(all(target_arch = "wasm32", feature = "wgpu"))]
            Self::Video(video) => Some((video.video_width(), video.video_height())),
            #[cfg(all(target_arch = "wasm32", feature = "wgpu"))]
            Self::Canvas(canvas) => Some((canvas.width(), canvas.height())),
        }
    }

    /// Whether it is a video's frame (copied again at each new one), not a still image
    #[must_use]
    pub fn is_video_frame(&self) -> bool {
        match self {
            Self::Rgba(_) => false,
            #[cfg(all(target_arch = "wasm32", feature = "wgpu"))]
            Self::Bitmap(_) => false,
            #[cfg(all(target_arch = "wasm32", feature = "wgpu"))]
            Self::Video(_) | Self::Canvas(_) => true,
        }
    }
}

/// The port of the GPU's memory a backend implements: buffers and tables made, written, and freed once given back.
/// Its methods take `&self`, as a frame's layers prepare through a shared frame: the backend keeps its objects inside.
/// Nothing is made while a pass is encoded (the backend reads its objects then); the layers make and write in
/// `prepare` and between frames
pub trait Gpu {
    /// A buffer of `usage` holding `bytes`
    fn buffer(&self, usage: BufferUse, bytes: &[u8]) -> Buffer;

    /// A buffer of uniforms of `size` bytes, written later (`write`)
    fn uniforms(&self, size: u64) -> Buffer;

    /// Writes `bytes` into `buffer` from `offset`
    fn write(&self, buffer: &Buffer, offset: u64, bytes: &[u8]);

    /// A table of `format` for `entries`, its content undefined until written
    ///
    /// # Errors
    ///
    /// When its rows pass the device's largest texture
    fn table(&self, format: TableFormat, entries: usize) -> Result<Table, String>;

    /// A table of `format` of `size` (width, rows): a grid over an extent (a page table), written whole
    /// (`write_table`, its rows as wide as it is)
    ///
    /// # Errors
    ///
    /// When it passes the device's largest texture
    fn grid(&self, format: TableFormat, size: (u32, u32)) -> Result<Table, String>;

    /// Writes a table's first entries (`table_writes_from`)
    fn write_table(&self, table: &Table, bytes: &[u8]) {
        self.write_rows(table, 0, bytes);
    }

    /// Writes a table's entries from the start of row `row` (`table_writes_from`)
    fn write_rows(&self, table: &Table, row: u32, bytes: &[u8]);

    /// An array of `layers` square images of `side` texels, of `format`, their content undefined until written (a
    /// raster source's pool of tiles: a layer a slot)
    ///
    /// # Errors
    ///
    /// When it passes the device's largest texture or array
    fn array(&self, format: ArrayFormat, side: u32, layers: u32) -> Result<Image, String> {
        self.atlas(format, (side, side), Some(layers))
    }

    /// An image of `size` texels (width, height) of `format`, or an array of `layers` such images, their content
    /// undefined until written by regions (`write_region`): the glyphs' atlas (its pages an array), the icons'
    ///
    /// # Errors
    ///
    /// When it passes the device's largest texture or array
    fn atlas(&self, format: ArrayFormat, size: (u32, u32), layers: Option<u32>) -> Result<Image, String>;

    /// Writes a region of an atlas's layer `layer` (0 for an image alone): `size` texels at `origin`, its rows from
    /// the north
    fn write_region(&self, atlas: &Image, layer: u32, origin: (u32, u32), size: (u32, u32), bytes: &[u8]);

    /// An image of `size` texels from `rgba` (RGBA8, its rows from the north), read filtered, its mipmaps made by the
    /// backend when `mipmapped` (a model's texture, seen from afar without shimmering)
    ///
    /// # Errors
    ///
    /// When it passes the device's largest texture, or `rgba` holds fewer texels
    fn image(&self, rgba: &[u8], size: (u32, u32), mipmapped: bool) -> Result<Image, String>;

    /// An image of `format` given whole, its mip levels with it (`levels`: from the largest, `BlockFormat::fit`), read
    /// filtered
    ///
    /// # Errors
    ///
    /// When the GPU does not read `format`, the levels do not fit it, or the image passes the device's largest texture
    fn compressed(&self, format: BlockFormat, levels: &[ImageLevel<'_>]) -> Result<Image, String>;

    /// The compressed formats the GPU reads
    fn block_formats(&self) -> BlockFormats;

    /// Writes layer `layer` of an array (`array`) whole: its rows from the north, `side` texels each
    fn write_array(&self, array: &Image, layer: u32, bytes: &[u8]);

    /// Copies a decoded image of the platform into layer `layer` of an array (`array`) of RGBA8, the image as large as
    /// the layer, straight alpha: its pixels written (`write_array`), the browser's image copied by the GPU where the
    /// backend overrides this (wgpu's `copy_external_image_to_texture`). The image stays its caller's, which closes it
    ///
    /// # Errors
    ///
    /// A browser's image given to a backend that copies none: the layer is left as it was
    fn copy_image(&self, image: ImageSource<'_>, array: &Image, layer: u32) -> Result<(), String> {
        match image {
            ImageSource::Rgba(pixels) => {
                self.write_array(array, layer, pixels);
                Ok(())
            }
            #[cfg(all(target_arch = "wasm32", feature = "wgpu"))]
            ImageSource::Bitmap(_) | ImageSource::Video(_) | ImageSource::Canvas(_) => {
                Err("this GPU backend copies no browser image".to_owned())
            }
        }
    }
    /// Copies a decoded image of `size` texels into layer 0 of `picture` (`picture`) with its top-left corner at
    /// `origin` (texels), all of it within the picture: a source tile laid into the mosaic a tile of another grid
    /// is drawn from (`isard_layers::xyz::reprojection::Plan`)
    ///
    /// # Errors
    ///
    /// A browser's image given to a backend that copies none: the picture is left as it was
    fn copy_image_at(
        &self,
        image: ImageSource<'_>,
        size: (u32, u32),
        picture: &Image,
        origin: (u32, u32),
    ) -> Result<(), String> {
        match image {
            ImageSource::Rgba(pixels) => {
                self.write_region(picture, 0, origin, size, pixels);
                Ok(())
            }
            #[cfg(all(target_arch = "wasm32", feature = "wgpu"))]
            ImageSource::Bitmap(_) | ImageSource::Video(_) | ImageSource::Canvas(_) => {
                Err("this GPU backend copies no browser image".to_owned())
            }
        }
    }

    /// An image of `size` texels of RGBA8, read filtered, that the page's pictures are copied into (`copy_image`, its
    /// layer 0): a video's frames, a photo thrown onto the scene. When `mipmapped` (a still photo, seen from afar
    /// without shimmering), the backend makes its mipmaps again at each copy where it can; by default, none
    ///
    /// # Errors
    ///
    /// When it passes the device's largest texture
    fn picture(&self, size: (u32, u32), mipmapped: bool) -> Result<Image, String> {
        let _ = mipmapped;

        self.atlas(ArrayFormat::Rgba8, size, None)
    }

    /// A target a pass draws into and a later one reads, `size` texels, single sampled (`TargetFormat`)
    ///
    /// # Errors
    ///
    /// When it passes the device's largest texture
    fn target(&self, format: TargetFormat, size: (u32, u32)) -> Result<Image, String>;

    /// An array of `layers` targets of `format` at `size`, as one image (its layers drawn into one at a time:
    /// `graph::Target::layer`, read whole as an array). When `mipmapped` (`TargetFormat::Colors` only: a composed
    /// page, seen from afar without shimmering), it has a mip chain, which the backend draws from the layer's first
    /// level after each pass that asks for it (`PassInto::mips`)
    ///
    /// # Errors
    ///
    /// When it passes the device's largest texture, or another format than colors is mipmapped
    fn target_layers(
        &self,
        format: TargetFormat,
        size: (u32, u32),
        layers: u32,
        mipmapped: bool,
    ) -> Result<Image, String>;

    /// Asks for the bytes of `image`'s region (`x`, `y`, width, height, texels), read once the GPU has drawn what
    /// this frame draws there: the picking's pixels, a probe's
    fn read(&self, image: &Image, region: (u32, u32, u32, u32)) -> Read;

    /// Asks for the bytes of `buffer`, whole, read once the GPU has run what this frame does: what a layer wrote into
    /// it and the GPU may have changed since (a line layer's pieces, sorted in place by their parts)
    fn read_buffer(&self, buffer: &Buffer) -> Read;

    /// The bytes `read` asked for, its rows packed (4 bytes a texel of a target in colors), once they arrived; None
    /// while on their way, an error if they cannot be read (what they were asked of is gone) or were taken already.
    /// Called once the frame that asked for them is submitted: before, a backend may read what the last frame left
    fn take(&self, read: &Read) -> Option<Result<Vec<u8>, String>>;

    /// Frees what was given back: called once per frame, at its start, by every way the frame is drawn (the page's, an
    /// immersive session's), before the layers make their lists again
    fn release(&self);
}

/// What a layer holds on the GPU for a draw (a mesh's buffers, a draw's bindings), by a number the layer gives
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Handle(pub u32);

/// How a linear sampler reads an image past its edges, along one axis
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wrap {
    /// Its last texel
    #[default]
    Clamp,
    /// The image again
    Repeat,
    /// The image again, every other time mirrored
    Mirror,
}

impl Wrap {
    /// Every wrap, each at the place of its number
    pub const ALL: [Self; 3] = [Self::Clamp, Self::Repeat, Self::Mirror];

    /// Its number, as it crosses from a decoding worker to the page's engine
    #[must_use]
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// The wrap of a `number`, None for one of none
    #[must_use]
    pub fn from_number(number: u32) -> Option<Self> {
        Self::ALL.get(number as usize).copied()
    }
}

/// A group of a draw's bindings, as a backend makes it: its own uniforms and the objects of its other slots (the
/// pipeline's layout says what each slot holds). An empty slot binds the backend's empty object of its kind.
/// No API's type: a backend (wgpu, Metal, a host's engine) makes its own group from it, and keeps it while what it
/// binds lives
#[derive(Clone, Copy, Debug)]
pub struct Group<'a> {
    /// Its uniforms (binding 0); none for a group of tables alone, binding 0 unused (a volume layer's heights)
    pub uniforms: Option<&'a Buffer>,
    /// Where the draw reads its uniforms (bytes), when they hold a slot per part of the layer (a vector layer's
    /// sublayers) and the material's layout binds one slot: the same group for every part, the slot chosen per draw.
    /// None: the uniforms whole
    pub offset: Option<u32>,
    /// Its textures and tables by binding: the object of binding `i + 1` at `i`. A sampler's binding is left empty
    /// (samplers are the backend's), and so is one the material does not bind: a module declaring some of the group's
    /// bindings only reads the objects of those
    pub objects: [Option<Object>; GROUP_OBJECTS],
    /// How its linear sampler reads past its image's edges, along u and v
    pub wrap: [Wrap; 2],
}

/// The bindings a group holds besides its uniforms, at most: a custom material's (its own uniforms and the page's eight
/// textures, the limit of the shader layers' API) sets it; a 3D tile's splats' projection (its
/// group 2, bindings 7 and 8, past the tile's and the sort's) takes one fewer
pub const GROUP_OBJECTS: usize = 9;

impl<'a> Group<'a> {
    /// A group binding `uniforms` whole and `objects`, the slots past them empty
    #[must_use]
    pub fn new(uniforms: &'a Buffer, objects: &[Option<Object>]) -> Self {
        Self {
            uniforms: Some(uniforms),
            ..Self::tables(objects)
        }
    }

    /// A group of `objects` alone, no uniforms at binding 0
    #[must_use]
    pub fn tables(objects: &[Option<Object>]) -> Self {
        let mut all = [None; GROUP_OBJECTS];

        all[..objects.len()].copy_from_slice(objects);

        Self {
            uniforms: None,
            offset: None,
            objects: all,
            wrap: [Wrap::Clamp; 2],
        }
    }

    /// The same, its linear sampler reading past its image's edges as `wrap` says
    #[must_use]
    pub fn wrapped(self, wrap: [Wrap; 2]) -> Self {
        Self { wrap, ..self }
    }

    /// The same, reading its uniforms' slot at `offset` (bytes)
    #[must_use]
    pub fn at(self, offset: u32) -> Self {
        Self {
            offset: Some(offset),
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_is_as_wide_as_its_entries_up_to_its_width() {
        assert_eq!(table_size(0), (1, 1));
        assert_eq!(table_size(100), (100, 1));
        assert_eq!(table_size(4096), (4096, 1));
        assert_eq!(table_size(4097), (4096, 2));
    }

    #[test]
    fn a_table_is_written_in_whole_rows_then_the_rest() {
        let released = Released::default();
        let table = Table::new(0, TableFormat::R8, table_size(5000), released.clone());
        let bytes = vec![7u8; 4100];
        let [whole, part] = table_writes_from(&table, 0, &bytes);

        let of = |w: TableWrite| (w.row, w.rows, w.width, w.bytes.len());

        assert_eq!(whole.map(of), Some((0, 1, 4096, 4096)));
        assert_eq!(part.map(of), Some((1, 1, 4, 4)));
        // No more than it holds, whole entries only
        let floats = Table::new(1, TableFormat::Rgba32Float, table_size(2), released.clone());

        assert_eq!(
            table_writes_from(&floats, 0, &[0; 16 * 3 + 5])[0].map(|w| w.bytes.len()),
            Some(32)
        );
        assert!(table_writes_from(&floats, 0, &[0; 15]).iter().all(Option::is_none));
    }

    #[test]
    fn a_handle_dropped_is_given_back() {
        let released = Released::default();
        let buffer = Buffer::new(3, 48, released.clone());
        let table = Table::new(4, TableFormat::Rgba8, table_size(256), released.clone());

        assert_eq!((buffer.id(), buffer.size(), table.bytes()), (3, 48, 1024));
        drop(buffer);
        drop(table);
        assert_eq!(*released.borrow(), [Object::Buffer(3), Object::Table(4)]);
    }

    #[test]
    fn a_block_format_comes_back_from_its_number() {
        for format in BlockFormat::ALL {
            assert_eq!(BlockFormat::from_number(format.number()), Some(format));
        }
        assert_eq!(BlockFormat::from_number(BlockFormat::ALL.len() as u32), None);
    }
}
