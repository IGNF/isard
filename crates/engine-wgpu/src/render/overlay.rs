//! What the layers drawn over the ground share (group 1 of their pipelines, `overlay.wgsl`): their coordinates relative
//! to the camera (exact at any zoom, `geo::view::anchor`), the horizon of the globe, the depth bias in relief, and the
//! relief under them: a page table over their extent (one texel per tile of a fixed level) gives the slot and level of
//! the deepest loaded elevation tile at each place, so a vertex finds its altitude with two fetches and a bilinear read,
//! as the ground does. The table is rebuilt only when the pool changes over the extent.

use crate::layer::Frame;
use crate::render::raster::RasterSource;
use geo::mesh::pieces::Look;
use geo::view::anchor;
use geo::view::camera::View;
use glam::DVec2;

/// WGSL of the overlays, after `view.wgsl`: `anchor`, `plane_of`, `plane_of_parts`, `behind_globe`, `altitude`, `HIDDEN`
pub const WGSL: &str = include_str!("overlay.wgsl");

/// A margin (Mercator) around the extent of a page table: what lies on the very edge of a layer's extent (a circle's
/// center, a label's anchor) still falls in a cell of the table
pub const DRAPE_MARGIN: f64 = 1e-6;

/// The anchor's uniforms, as `overlay.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct AnchorUniforms {
    origin: [f32; 2],
    camera_hi: [f32; 2],
    camera_lo: [f32; 2],
    viewport: [f32; 2],
    horizon: [f32; 4],
    page: [f32; 4],
    bias: [f32; 4],
}

/// The layout of the overlays' group (1): the anchor, the page table, the relief's pool
pub fn bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let texture = |binding, sample_type, view_dimension| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension,
            multisampled: false,
        },
        count: None,
    };

    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("overlay"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            texture(1, wgpu::TextureSampleType::Uint, wgpu::TextureViewDimension::D2),
            texture(
                2,
                wgpu::TextureSampleType::Float { filterable: false },
                wgpu::TextureViewDimension::D2Array,
            ),
        ],
    })
}

/// How a layer at `origin` looks for its squares in view (`geo::mesh::pieces::Look`): the heights it may stand at, the
/// copy of the world it is drawn on, `margin` (Mercator) around what its squares hold, squares past the far plane left
/// out
#[must_use]
pub fn look(origin: DVec2, view: &View, exaggeration: Option<f32>, margin: f64) -> Look {
    (
        anchor::heights(view, exaggeration),
        anchor::shift(origin, view),
        margin,
        true,
    )
}

/// The page table of a pool over an extent: the relief's under a layer, a raster's draped on a 3D Tiles tile
pub struct Drape {
    texture: Option<wgpu::Texture>,
    /// Pool generation the table was built from (0: never), and its extent
    generation: u64,
    extent: (DVec2, DVec2),
    /// First cell and level of the table
    first: (u32, u32),
    level: u8,
}

impl Default for Drape {
    fn default() -> Self {
        Self {
            texture: None,
            generation: 0,
            extent: (DVec2::ZERO, DVec2::ZERO),
            first: (0, 0),
            level: 0,
        }
    }
}

impl Drape {
    /// The table, once an `update` built it
    pub fn texture(&self) -> Option<&wgpu::Texture> {
        self.texture.as_ref()
    }

    /// The pool's generation the table was built from (0: never)
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The first cell (tile x and y at its level) and the level of the table, once an `update` built it
    pub fn table(&self) -> Option<((u32, u32), u8)> {
        self.texture.as_ref().map(|_| (self.first, self.level))
    }

    /// Position in cells of the table from its first cell, of a Mercator point (worked out in f64: a layer adds its
    /// vertices' offsets in f32, small numbers)
    pub fn cells(&self, m: DVec2) -> DVec2 {
        m * f64::from(1u32 << self.level) - DVec2::new(f64::from(self.first.0), f64::from(self.first.1))
    }

    /// Rebuilds the table of the extent `min`..`max` if the pool changed there since (a tile in or out over it), or
    /// the extent changed. Not on every change of the pool: each elevation tile arriving anywhere rebuilt every draped
    /// layer's table, frame after frame while the relief streamed in
    pub fn update(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        (min, max): (DVec2, DVec2),
        source: &RasterSource,
    ) {
        if source.generation() == self.generation {
            return;
        }

        let same = self.texture.is_some() && self.generation != 0 && self.extent == (min, max);
        let elsewhere = same
            && source.changed_since(self.generation).is_some_and(|mut tiles| {
                tiles.all(|tile| {
                    let (a, b) = tile.bounds();

                    a.x > max.x || a.y > max.y || b.x < min.x || b.y < min.y
                })
            });

        self.generation = source.generation();
        if elsewhere {
            return;
        }
        self.extent = (min, max);

        let t = geo::view::page::table(min, max, source.options.max_z, source.loaded());
        let size = wgpu::Extent3d {
            width: t.size.0,
            height: t.size.1,
            depth_or_array_layers: 1,
        };

        self.first = t.first;
        self.level = t.level;
        // Of the same size (its extent's): written over, not made again
        if self.texture.as_ref().is_none_or(|texture| texture.size() != size) {
            self.texture = Some(device.create_texture(&wgpu::TextureDescriptor {
                label: Some("drape"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Uint,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            }));
        }
        if let Some(texture) = &self.texture {
            queue.write_texture(
                texture.as_image_copy(),
                t.cells.as_flattened(),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(t.size.0 * 4),
                    rows_per_image: None,
                },
                size,
            );
        }
    }
}

/// The group (1) of a layer drawn over the ground: its anchor's uniforms and its drape over the relief
pub struct Overlay {
    uniforms: wgpu::Buffer,
    drape: Drape,
    group: wgpu::BindGroup,
    /// What the group binds: the page table and the relief's pool (None: the empty ones)
    bound: (Option<wgpu::Texture>, Option<wgpu::TextureView>),
    /// The bottom and top of a vector tile's prisms (metres), written with the anchor
    pub heights: (f64, f64),
    /// The first handle of its features in the picking pass (the features of a layer's batches or tiles before)
    pub pick_base: u32,
}

impl Overlay {
    pub fn new(device: &wgpu::Device, shared: &crate::render::Shared) -> Self {
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("anchor"),
            size: size_of::<AnchorUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = group(device, shared, &uniforms, None, None);

        Self {
            uniforms,
            drape: Drape::default(),
            group,
            bound: (None, None),
            heights: (0.0, 0.0),
            pick_base: 0,
        }
    }

    /// The layer's extent changed: a new page table
    pub fn invalidate(&mut self) {
        self.drape.texture = None;
        self.drape.generation = 0;
    }

    /// Writes the frame's anchor: the layer's `origin`, its `extent` (Mercator) over which the relief is read
    pub fn prepare(&mut self, frame: &Frame, origin: DVec2, extent: (DVec2, DVec2)) {
        let view = frame.view;

        if let Some((source, _)) = frame.relief {
            self.drape.update(frame.device, frame.queue, extent, source);
        }

        let relief = frame.relief.filter(|_| self.drape.texture.is_some());
        let bound = (
            relief.and(self.drape.texture.clone()),
            relief.map(|(source, _)| source.pool().clone()),
        );

        if bound != self.bound {
            self.group = group(
                frame.device,
                frame.shared,
                &self.uniforms,
                bound.0.as_ref(),
                bound.1.as_ref(),
            );
            self.bound = bound;
        }

        let camera = anchor::camera_offset(view, origin);
        let ((xh, xl), (yh, yl)) = (anchor::split(camera.x), anchor::split(camera.y));
        let viewport = (
            frame.camera.width * frame.pixel_ratio,
            frame.camera.height * frame.pixel_ratio,
        );
        let n = f64::from(1u32 << self.drape.level);
        // A shader's bias is its `DEPTH_BIAS` times this: WebGL's 2 × near × fraction, in WebGPU's clip depth (half as
        // deep)
        let bias = view.near;

        frame.queue.write_buffer(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&AnchorUniforms {
                origin: [origin.x as f32, origin.y as f32],
                camera_hi: [xh, yh],
                camera_lo: [xl, yl],
                viewport: [(viewport.0 / 2.0) as f32, (viewport.1 / 2.0) as f32],
                horizon: anchor::horizon(view),
                page: [
                    self.drape.first.0 as f32,
                    self.drape.first.1 as f32,
                    n as f32,
                    relief.map_or(0.0, |(_, e)| e),
                ],
                bias: [
                    bias as f32,
                    self.pick_base as f32,
                    self.heights.0 as f32,
                    self.heights.1 as f32,
                ],
            }),
        );
    }

    /// The group (1) the layer's pipelines read
    pub fn group(&self) -> &wgpu::BindGroup {
        &self.group
    }
}

/// The overlay's group: its uniforms, the page table and the relief's pool, else the empty ones
fn group(
    device: &wgpu::Device,
    shared: &crate::render::Shared,
    uniforms: &wgpu::Buffer,
    page: Option<&wgpu::Texture>,
    heights: Option<&wgpu::TextureView>,
) -> wgpu::BindGroup {
    let page = page.map_or_else(
        || shared.empty_page.clone(),
        |t| t.create_view(&wgpu::TextureViewDescriptor::default()),
    );

    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("overlay"),
        layout: &shared.overlay_layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&page),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(heights.unwrap_or(&shared.empty_heights)),
            },
        ],
    })
}
