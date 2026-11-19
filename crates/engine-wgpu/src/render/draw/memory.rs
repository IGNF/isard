//! The GPU's memory port (`isard_core::draw::gpu::Gpu`) on wgpu: the buffers and tables the layers hold by handle,
//! made and written here, looked up when a pass is encoded (`objects`), freed once given back and the lists made again
//! (`release`, at the start of a frame). The groups binding them are made here too, kept by the handles they bind
//! (`group`) and dropped with the first of them freed.

use isard_core::draw::gpu::{self, Buffer, BufferUse, Freed, Gpu, Released, Table, TableFormat};
use std::cell::{Ref, RefCell};
use std::collections::HashMap;

/// The objects behind the handles, by number
#[derive(Default)]
pub struct Objects {
    buffers: Vec<Option<wgpu::Buffer>>,
    tables: Vec<Option<(wgpu::Texture, wgpu::TextureView)>>,
    free_buffers: Vec<u32>,
    free_tables: Vec<u32>,
}

impl Objects {
    /// The buffer behind `buffer`
    ///
    /// # Panics
    ///
    /// Never: a handle alive names an object kept until it is given back
    #[must_use]
    pub fn buffer(&self, buffer: &Buffer) -> &wgpu::Buffer {
        self.buffers[buffer.id() as usize]
            .as_ref()
            .unwrap_or_else(|| unreachable!("a live handle's buffer is kept"))
    }

    /// The view of the table behind `table`
    #[must_use]
    pub fn table(&self, table: &Table) -> &wgpu::TextureView {
        &self.texture(table).1
    }

    fn texture(&self, table: &Table) -> &(wgpu::Texture, wgpu::TextureView) {
        self.tables[table.id() as usize]
            .as_ref()
            .unwrap_or_else(|| unreachable!("a live handle's table is kept"))
    }

    /// A slot for an object, a free one first
    fn slot<T>(items: &mut Vec<Option<T>>, free: &mut Vec<u32>, item: T) -> u32 {
        if let Some(id) = free.pop() {
            items[id as usize] = Some(item);
            id
        } else {
            items.push(Some(item));
            items.len() as u32 - 1
        }
    }
}

/// What a group binds, by handle: it is made again once one of them is freed
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GroupKey {
    /// Whose group it is (its layout's)
    pub kind: &'static str,
    /// The handles it binds
    pub binds: [Option<Freed>; 4],
}

/// The memory of a device
pub struct Memory {
    device: wgpu::Device,
    queue: wgpu::Queue,
    objects: RefCell<Objects>,
    released: Released,
    groups: RefCell<HashMap<GroupKey, wgpu::BindGroup>>,
}

impl Memory {
    /// The memory of `device`, written through `queue`
    #[must_use]
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        Self {
            device: device.clone(),
            queue: queue.clone(),
            objects: RefCell::default(),
            released: Released::default(),
            groups: RefCell::default(),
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

    /// The group binding what `key` says, made by `make` the first time
    pub fn group(&self, key: GroupKey, make: impl FnOnce(&Objects) -> wgpu::BindGroup) -> wgpu::BindGroup {
        if let Some(group) = self.groups.borrow().get(&key) {
            return group.clone();
        }

        let group = make(&self.objects());

        self.groups.borrow_mut().insert(key, group.clone());

        group
    }
}

/// The texture format of a table's entries
const fn format(format: TableFormat) -> wgpu::TextureFormat {
    match format {
        TableFormat::R8 => wgpu::TextureFormat::R8Unorm,
        TableFormat::R32Float => wgpu::TextureFormat::R32Float,
        TableFormat::Rgba32Float => wgpu::TextureFormat::Rgba32Float,
        TableFormat::Rgba8 => wgpu::TextureFormat::Rgba8Unorm,
    }
}

impl Gpu for Memory {
    fn buffer(&self, usage: BufferUse, bytes: &[u8]) -> Buffer {
        let usage = match usage {
            BufferUse::Vertices => wgpu::BufferUsages::VERTEX,
            BufferUse::Indices => wgpu::BufferUsages::INDEX,
            BufferUse::Uniforms => wgpu::BufferUsages::UNIFORM,
        };
        // Never empty: a zero-sized buffer cannot be bound. One usage each: WebGL2 binds a buffer as vertices or as
        // indices, never both
        let buffer = wgpu::util::DeviceExt::create_buffer_init(
            &self.device,
            &wgpu::util::BufferInitDescriptor {
                label: None,
                contents: if bytes.len() < 4 { &[0; 4] } else { bytes },
                usage: usage | wgpu::BufferUsages::COPY_DST,
            },
        );
        let size = buffer.size();
        let objects = &mut *self.objects.borrow_mut();
        let id = Objects::slot(&mut objects.buffers, &mut objects.free_buffers, buffer);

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
        let objects = &mut *self.objects.borrow_mut();
        let id = Objects::slot(&mut objects.buffers, &mut objects.free_buffers, buffer);

        Buffer::new(id, size, self.released.clone())
    }

    fn write(&self, buffer: &Buffer, offset: u64, bytes: &[u8]) {
        self.queue.write_buffer(self.objects().buffer(buffer), offset, bytes);
    }

    fn table(&self, table_format: TableFormat, entries: usize) -> Result<Table, String> {
        let (width, rows) = gpu::table_size(entries);
        let most = self.device.limits().max_texture_dimension_2d;

        if rows > most {
            return Err(format!(
                "{entries} entries need {rows} rows of a texture, the GPU takes {most}"
            ));
        }

        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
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
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let objects = &mut *self.objects.borrow_mut();
        let id = Objects::slot(&mut objects.tables, &mut objects.free_tables, (texture, view));

        Ok(Table::new(id, table_format, (width, rows), self.released.clone()))
    }

    fn write_table(&self, table: &Table, bytes: &[u8]) {
        let objects = self.objects();
        let texture = &objects.texture(table).0;
        let texel = table.format().bytes() as u32;

        for write in gpu::table_writes(table, bytes).into_iter().flatten() {
            self.queue.write_texture(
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

    fn release(&self) {
        let freed = std::mem::take(&mut *self.released.borrow_mut());

        if freed.is_empty() {
            return;
        }

        let objects = &mut *self.objects.borrow_mut();

        for &item in &freed {
            match item {
                Freed::Buffer(id) => {
                    objects.buffers[id as usize] = None;
                    objects.free_buffers.push(id);
                }
                Freed::Table(id) => {
                    objects.tables[id as usize] = None;
                    objects.free_tables.push(id);
                }
            }
        }
        self.groups
            .borrow_mut()
            .retain(|key, _| !key.binds.iter().flatten().any(|bound| freed.contains(bound)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slot_freed_is_taken_again() {
        let (mut items, mut free) = (Vec::new(), Vec::new());

        assert_eq!(Objects::slot(&mut items, &mut free, 'a'), 0);
        assert_eq!(Objects::slot(&mut items, &mut free, 'b'), 1);
        items[0] = None;
        free.push(0);
        assert_eq!(Objects::slot(&mut items, &mut free, 'c'), 0);
        assert_eq!(items, [Some('c'), Some('b')]);
    }
}
