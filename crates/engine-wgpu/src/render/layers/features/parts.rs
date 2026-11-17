//! The parts pieces of lines are drawn in over the relief, told by the GPU (#424): drawn as they came, each piece took
//! the vertices of the most parts (`lines::RELIEF_SEGMENTS`), every one of them working its piece out again, though
//! most lie on ground smooth enough for one. A pass over the relief (`lines.wgsl`'s `vertex_parts`) tells each piece's
//! parts into a texel of a target, read back with the pieces (`PartsReading`): their layer lays them out by bucket
//! (`isard_core::mesh::vector_tiles::BUCKETS`), each bucket drawn with the vertices of its parts alone. Through WebGPU only:
//! the WebGL2 fallback reads back on its main thread (frames of 7 to 17 ms as the tiles come).

use std::cell::Cell;
use std::rc::Rc;

/// Pieces a row of the parts pass's target holds (`lines.wgsl`'s `PARTS_ROW`)
const PARTS_ROW: u32 = 1024;
/// The parts pass's target's format: a piece's parts a texel
const PARTS_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Uint;

const _: () = assert!(super::lines::RELIEF_SEGMENTS == isard_core::mesh::vector_tiles::BUCKETS[3]);
const _: () = assert!(2 * (isard_core::mesh::vector_tiles::BUCKETS[3] + 1) <= super::lines::PARTS_STRIDE);

/// The parts pass's pipeline, and the group 0 it binds (empty: the relief alone is read, group 1)
pub struct PartsPipeline {
    pipeline: wgpu::RenderPipeline,
    empty: wgpu::BindGroup,
}

impl PartsPipeline {
    /// Its pipeline, `vertex_parts` and `fragment_parts` of `module`, the pieces' vertex `buffers`, the relief's group
    /// (`overlay_layout`)
    pub fn new(
        device: &wgpu::Device,
        module: &wgpu::ShaderModule,
        buffers: &[Option<wgpu::VertexBufferLayout>],
        overlay_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let empty_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vector parts"),
            entries: &[],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vector parts"),
            bind_group_layouts: &[Some(&empty_layout), Some(overlay_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vector parts"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some("vertex_parts"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers,
            },
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some("fragment_parts"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(PARTS_FORMAT.into())],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let empty = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vector parts"),
            layout: &empty_layout,
            entries: &[],
        });

        Self { pipeline, empty }
    }
}

/// A reading under way: what it reads for (a serial telling its layer's pieces, the relief's generation), its pieces'
/// count, the parts read back (rows of `PARTS_ROW`) and the pieces copied, mapped once both are
pub struct PartsReading {
    serial: u64,
    generation: u64,
    count: u32,
    parts: wgpu::Buffer,
    pieces: wgpu::Buffer,
    mapped: [Rc<Cell<Option<bool>>>; 2],
}

/// Maps `buffer` to be read, `mapped` set once done (to whether it could be)
fn map_to_read(buffer: &wgpu::Buffer, mapped: &Rc<Cell<Option<bool>>>) {
    let mapped = mapped.clone();

    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| mapped.set(Some(result.is_ok())));
}

impl PartsReading {
    /// Starts reading the parts of the pieces of `pieces_buffer` (`stride` bytes each) over the relief of `overlay`
    /// (group 1, prepared this frame), for `serial` and the relief at `generation`: drawn into a target and read back,
    /// the pieces copied
    pub fn start(
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        pipeline: &PartsPipeline,
        (pieces_buffer, stride, overlay): (&wgpu::Buffer, u64, &wgpu::BindGroup),
        (serial, generation): (u64, u64),
    ) -> Option<Self> {
        let count = (pieces_buffer.size() / stride) as u32;

        if count == 0 {
            return None;
        }

        let rows = count.div_ceil(PARTS_ROW);
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vector parts"),
            size: wgpu::Extent3d {
                width: PARTS_ROW,
                height: rows,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: PARTS_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let row_bytes = PARTS_ROW * 4;
        let readback = |label, size| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            })
        };
        let parts = readback("vector parts read", u64::from(row_bytes * rows));
        let pieces = readback("vector pieces read", pieces_buffer.size());
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("vector parts"),
        });

        {
            let view = target.create_view(&wgpu::TextureViewDescriptor::default());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vector parts"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });

            pass.set_pipeline(&pipeline.pipeline);
            pass.set_bind_group(0, &pipeline.empty, &[]);
            pass.set_bind_group(1, overlay, &[]);
            pass.set_vertex_buffer(0, pieces_buffer.slice(..));
            // The target's rows told by the first vertex
            pass.draw(3 * rows..3 * rows + 3, 0..count);
        }
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &parts,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row_bytes),
                    rows_per_image: None,
                },
            },
            target.size(),
        );
        encoder.copy_buffer_to_buffer(pieces_buffer, 0, &pieces, 0, pieces_buffer.size());
        queue.submit([encoder.finish()]);

        let mapped = [Rc::default(), Rc::default()];

        map_to_read(&parts, &mapped[0]);
        map_to_read(&pieces, &mapped[1]);

        Some(Self {
            serial,
            generation,
            count,
            parts,
            pieces,
            mapped,
        })
    }

    /// The serial and the relief's generation it reads for
    pub fn of(&self) -> (u64, u64) {
        (self.serial, self.generation)
    }

    /// What `take` makes of what is read back once both copies are: each piece's parts and the pieces (`T`), seen in
    /// place where aligned
    pub fn read<T: bytemuck::Pod, R>(&self, take: impl FnOnce(&[u32], &[T]) -> R) -> Read<R> {
        let (Some(parts_mapped), Some(pieces_mapped)) = (self.mapped[0].get(), self.mapped[1].get()) else {
            return Read::Waiting;
        };

        if !(parts_mapped && pieces_mapped) {
            return Read::Failed;
        }

        let (Ok(parts), Ok(pieces)) = (
            self.parts.slice(..).get_mapped_range(),
            self.pieces.slice(..).get_mapped_range(),
        ) else {
            return Read::Failed;
        };

        let parts = seen::<u32>(&parts[..(self.count as usize * 4).min(parts.len())]);

        Read::Done(take(&parts, &seen::<T>(&pieces)))
    }
}

/// What a reading gave (`PartsReading::read`)
pub enum Read<R> {
    /// Not read back yet
    Waiting,
    /// Could not be read
    Failed,
    /// What was made of the parts and the pieces
    Done(R),
}

/// `bytes` seen as `T`s: in place where aligned, else copied out
fn seen<T: bytemuck::Pod>(bytes: &[u8]) -> std::borrow::Cow<'_, [T]> {
    bytemuck::try_cast_slice(bytes).map_or_else(
        |_| std::borrow::Cow::Owned(bytemuck::pod_collect_to_vec(bytes)),
        std::borrow::Cow::Borrowed,
    )
}
