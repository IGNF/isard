//! A tile's line pieces sorted by the parts they are drawn in over the relief (#424): drawn as they come, each piece
//! took the vertices of the most parts (`RELIEF_SEGMENTS`), every one of them working its piece out again, though most
//! lie on ground smooth enough for one. A pass over the relief (`lines.wgsl`'s `vertex_parts`) tells each piece's parts
//! into a texel of a target, read back with the pieces; each sublayer's pieces are then laid out by bucket (up to 1, 2,
//! 4, 8 parts), each bucket drawn with the vertices of its parts alone (`VectorLayer::record_lines`). A tile is sorted
//! again as the relief under it changes, one at a time.

use super::Tile;
use geo::mesh::vector_tiles::TilePiece;
use std::cell::Cell;
use std::rc::Rc;
use wgpu::util::DeviceExt as _;

/// Vertices a bucket is drawn past per part it allows (`lines.wgsl`'s `PARTS_STRIDE`)
pub(super) const PARTS_STRIDE: u32 = 32;
/// Pieces a row of the parts pass's target holds (`lines.wgsl`'s `PARTS_ROW`)
const PARTS_ROW: u32 = 1024;
/// The parts pass's target's format: a piece's parts a texel
const PARTS_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Uint;

const _: () = assert!(super::super::features::lines::RELIEF_SEGMENTS == BUCKETS[3]);
const _: () = assert!(2 * (BUCKETS[3] + 1) <= PARTS_STRIDE);

/// A serial for a new tile (`Tile::serial`)
pub(super) fn next_serial() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

pub(super) use geo::mesh::vector_tiles::{BUCKETS, Buckets, sorted_by_parts};

/// The parts pass's pipeline, and the group 0 it binds (empty: the relief alone is read, group 1)
pub(super) struct PartsPipeline {
    pipeline: wgpu::RenderPipeline,
    empty: wgpu::BindGroup,
}

impl PartsPipeline {
    /// Its pipeline, `vertex_parts` and `fragment_parts` of `module`, the pieces' vertex `buffers`, the relief's group
    /// (`overlay_layout`)
    pub(super) fn new(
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

/// A tile's sorting under way: the tile (its key, its serial), the relief's generation it was read at, its pieces'
/// count, the parts read back (rows of `PARTS_ROW`) and the pieces copied, mapped once both are
pub(super) struct Sorting {
    key: u32,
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

impl Sorting {
    /// Starts sorting tile `key` (its overlay prepared this frame), the relief at `generation`: its pieces' parts drawn
    /// into a target and read back, its pieces copied
    pub(super) fn start(
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        pipeline: &PartsPipeline,
        (key, tile): (u32, &Tile),
        generation: u64,
    ) -> Option<Self> {
        let count = (tile.pieces.size() / size_of::<TilePiece>() as u64) as u32;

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
        let pieces = readback("vector pieces read", tile.pieces.size());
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
            pass.set_bind_group(1, tile.overlay.group(), &[]);
            pass.set_vertex_buffer(0, tile.pieces.slice(..));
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
        encoder.copy_buffer_to_buffer(&tile.pieces, 0, &pieces, 0, tile.pieces.size());
        queue.submit([encoder.finish()]);

        let mapped = [Rc::default(), Rc::default()];

        map_to_read(&parts, &mapped[0]);
        map_to_read(&pieces, &mapped[1]);

        Some(Self {
            key,
            serial: tile.serial,
            generation,
            count,
            parts,
            pieces,
            mapped,
        })
    }

    /// The tile it sorts
    pub(super) fn key(&self) -> u32 {
        self.key
    }

    /// Once both copies are read back: the tile's pieces sorted (`sorted`), uploaded in the place of its pieces if it
    /// is still the one sorted (not cut again meanwhile); whether it is done (failed too)
    pub(super) fn finish(&self, device: &wgpu::Device, tile: Option<&mut Tile>) -> bool {
        let states = [self.mapped[0].get(), self.mapped[1].get()];

        if states.iter().any(Option::is_none) {
            return false;
        }

        let Some(tile) = tile.filter(|t| t.serial == self.serial) else {
            return true;
        };

        if states != [Some(true), Some(true)] {
            return true;
        }

        let (Ok(parts), Ok(pieces)) = (
            self.parts.slice(..).get_mapped_range(),
            self.pieces.slice(..).get_mapped_range(),
        ) else {
            return true;
        };
        let parts: Vec<u32> = bytemuck::pod_collect_to_vec(&parts[..(self.count as usize * 4).min(parts.len())]);
        let pieces: Vec<TilePiece> = bytemuck::pod_collect_to_vec(&pieces[..]);
        let (pieces, buckets) = sorted_by_parts(&pieces, &parts, &tile.line_ranges);

        tile.pieces = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("vector pieces"),
            contents: bytemuck::cast_slice(&pieces),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_SRC,
        });
        tile.sorted = Some((self.generation, buckets));

        true
    }
}
