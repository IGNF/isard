//! isard's scene without a GPU (#529): the layers' state and what they prepare each frame, their draws said in the
//! core's draw lists (`isard_core::draw`) and what they keep on the GPU held by handle through its memory port
//! (`draw::gpu`). A backend draws them: `isard-wgpu` on WebGPU and its WebGL2 fallback, `isard-metal` on Metal, another
//! one (Vulkan, DirectX 12, a host's engine) from the same lists and the same descriptions. Nothing here names an API.
//!
//! Cut as the core is, by trade (`scripts/lint/trades.json`): its layers in their trade's folder, the extrusions
//! (`city::extrusions`), the models (`city::models`, their meshes `city::meshes`), the network (`networks::network`), the flows (`weather::flow`), the labels (`cartography::symbols`), the vector tiles (`cartography::vectors`), the circles, lines and fills
//! (`data::circles`, `data::lines`, `data::fills`), the volumes (`city::volumes`), the point clouds' points (`lidar::points`); at the root the base, which no trade's layer is
//! without: the backdrop (`backdrop`: space, the plane's sky, the globe's sphere), the sun's shadows and the night (`shadows`), the page's effects over the frame (`effects`), a raster source's tiles (`raster`), the ground's draws of raster stacks and relief (`ground`), what the layers over the ground share (their
//! anchor and page tables, `overlay`; their feature tables, `features`; the tables of their fills over the relief,
//! `fills`), a frame's state (`frame`), the frame walked from its graph into its targets (`graph`). The other layers join it as their steps of #529 move them out of `isard-wgpu`.

pub mod backdrop;
pub mod cartography;
pub mod city;
pub mod custom;
pub mod data;
pub mod depth_copy;
pub mod effects;
pub mod features;
pub mod fills;
pub mod frame;
pub mod graph;
pub mod ground;
pub mod lidar;
pub mod networks;
pub mod overlay;
pub mod raster;
pub mod shadows;
pub mod weather;

pub use frame::{Frame, Images};

/// What the scene's tests share: a memory without a GPU (`Numbers`)
#[cfg(test)]
pub(crate) mod testing {
    use isard_core::draw::gpu::{
        ArrayFormat, Buffer, BufferUse, Gpu, Image, Released, Table, TableFormat, TargetFormat,
    };
    use std::cell::Cell;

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
            let size = isard_core::draw::gpu::table_size(entries);

            Ok(Table::new(self.next(), format, size, self.released.clone()))
        }

        fn grid(&self, format: TableFormat, size: (u32, u32)) -> Result<Table, String> {
            Ok(Table::new(self.next(), format, size, self.released.clone()))
        }

        fn write_rows(&self, _table: &Table, _row: u32, _bytes: &[u8]) {}

        fn atlas(&self, _format: ArrayFormat, _size: (u32, u32), _layers: Option<u32>) -> Result<Image, String> {
            Ok(Image::new(self.next(), self.released.clone()))
        }

        fn write_region(&self, _atlas: &Image, _layer: u32, _origin: (u32, u32), _size: (u32, u32), _bytes: &[u8]) {}

        fn image(&self, _rgba: &[u8], _size: (u32, u32), _mipmapped: bool) -> Result<Image, String> {
            Ok(Image::new(self.next(), self.released.clone()))
        }

        fn compressed(
            &self,
            _format: isard_core::draw::gpu::BlockFormat,
            _levels: &[isard_core::draw::gpu::ImageLevel<'_>],
        ) -> Result<Image, String> {
            Ok(Image::new(self.next(), self.released.clone()))
        }

        fn block_formats(&self) -> isard_core::draw::gpu::BlockFormats {
            isard_core::draw::gpu::BlockFormats::default()
        }

        fn write_array(&self, _array: &Image, _layer: u32, _bytes: &[u8]) {}

        fn target(&self, _format: TargetFormat, _size: (u32, u32)) -> Result<Image, String> {
            Ok(Image::new(self.next(), self.released.clone()))
        }

        fn target_layers(&self, _format: TargetFormat, _size: (u32, u32), _layers: u32) -> Result<Image, String> {
            Ok(Image::new(self.next(), self.released.clone()))
        }

        fn read(&self, _image: &Image, _region: (u32, u32, u32, u32)) -> isard_core::draw::gpu::Read {
            isard_core::draw::gpu::Read::new(self.next(), self.released.clone())
        }

        fn take(&self, _read: &isard_core::draw::gpu::Read) -> Option<Result<Vec<u8>, String>> {
            None
        }

        fn release(&self) {}
    }
}
