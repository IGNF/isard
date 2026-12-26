//! A memory without a GPU (`Numbers`): each object a new number, nothing written. What the tests of the scenes and of
//! the frame's walk make their targets and buffers in, the same port as a backend's.

use super::{ArrayFormat, Buffer, BufferUse, Gpu, Image, Released, Table, TableFormat, TargetFormat};
use std::cell::Cell;

/// The largest side of an atlas (texels), as devices have one: what refuses a texture in the tests
const MAX_SIDE: u32 = 16_384;

/// A memory without a GPU: each object a new number
#[derive(Default)]
pub struct Numbers {
    next: Cell<u32>,
    released: Released,
}

impl Numbers {
    fn next(&self) -> u32 {
        self.next.set(self.next.get() + 1);
        self.next.get()
    }
}

impl Gpu for Numbers {
    fn buffer(&self, _usage: BufferUse, bytes: &[u8]) -> Buffer {
        Buffer::new(self.next(), bytes.len() as u64, self.released.clone())
    }

    fn uniforms(&self, size: u64) -> Buffer {
        Buffer::new(self.next(), size, self.released.clone())
    }

    fn write(&self, _buffer: &Buffer, _offset: u64, _bytes: &[u8]) {}

    fn table(&self, format: TableFormat, entries: usize) -> Result<Table, String> {
        let size = super::table_size(entries);

        Ok(Table::new(self.next(), format, size, self.released.clone()))
    }

    fn grid(&self, format: TableFormat, size: (u32, u32)) -> Result<Table, String> {
        Ok(Table::new(self.next(), format, size, self.released.clone()))
    }

    fn write_rows(&self, _table: &Table, _row: u32, _bytes: &[u8]) {}

    fn atlas(&self, _format: ArrayFormat, (width, height): (u32, u32), _layers: Option<u32>) -> Result<Image, String> {
        if width.max(height) > MAX_SIDE {
            return Err(format!("a texture of {width} by {height} texels"));
        }

        Ok(Image::new(self.next(), self.released.clone()))
    }

    fn write_region(&self, _atlas: &Image, _layer: u32, _origin: (u32, u32), _size: (u32, u32), _bytes: &[u8]) {}

    fn image(&self, _rgba: &[u8], _size: (u32, u32), _mipmapped: bool) -> Result<Image, String> {
        Ok(Image::new(self.next(), self.released.clone()))
    }

    fn compressed(&self, _format: super::BlockFormat, _levels: &[super::ImageLevel<'_>]) -> Result<Image, String> {
        Ok(Image::new(self.next(), self.released.clone()))
    }

    fn block_formats(&self) -> super::BlockFormats {
        super::BlockFormats::default()
    }

    fn write_array(&self, _array: &Image, _layer: u32, _bytes: &[u8]) {}

    fn target(&self, _format: TargetFormat, _size: (u32, u32)) -> Result<Image, String> {
        Ok(Image::new(self.next(), self.released.clone()))
    }

    fn target_layers(&self, _: TargetFormat, _: (u32, u32), _: u32, _: bool) -> Result<Image, String> {
        Ok(Image::new(self.next(), self.released.clone()))
    }

    fn read(&self, _image: &Image, _region: (u32, u32, u32, u32)) -> super::Read {
        super::Read::new(self.next(), self.released.clone())
    }

    fn read_buffer(&self, _buffer: &Buffer) -> super::Read {
        super::Read::new(self.next(), self.released.clone())
    }

    fn take(&self, _read: &super::Read) -> Option<Result<Vec<u8>, String>> {
        None
    }

    fn release(&self) {}
}
