//! What the layers drawn over the ground share (group 1 of their pipelines, `overlay.wgsl`): their coordinates relative
//! to the camera (exact at any zoom, `isard_core::view::anchor`), the horizon of the globe, the depth bias in relief, and the
//! relief under them: a page table over their extent (one texel per tile of a fixed level) gives the slot and level of
//! the deepest loaded elevation tile at each place, so a vertex finds its altitude with two fetches and a bilinear read,
//! as the ground does. The table is rebuilt only when the pool changes over the extent. A raster layer draped on the
//! layer (`prepare_draped`: the roofs of extrusions, of a vector tile's buildings) is read through a page table of
//! its own over the same extent.

use crate::layer::Frame;
use crate::render::draw::memory::Memory;
use crate::render::layers::raster::RasterSource;
use crate::render::shared::draped::DrapeStyle;
use glam::DVec2;
use isard_core::draw::gpu::{Buffer, Gpu, Table, TableFormat};
use isard_core::draw::overlay::{Anchor, AnchorUniforms};
use isard_core::mesh::pieces::Look;
use isard_core::view::anchor;
use isard_core::view::camera::View;

/// A margin (Mercator) around the extent of a page table: what lies on the very edge of a layer's extent (a circle's
/// center, a label's anchor) still falls in a cell of the table
pub const DRAPE_MARGIN: f64 = 1e-6;

/// The layout of the overlays' group (1): the anchor, the page table, the relief's pool; the draped raster's page
/// table, its pool and its sampler
pub fn bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let texture = |binding, visibility, sample_type, view_dimension| wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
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
            texture(
                1,
                wgpu::ShaderStages::VERTEX,
                wgpu::TextureSampleType::Uint,
                wgpu::TextureViewDimension::D2,
            ),
            texture(
                2,
                wgpu::ShaderStages::VERTEX,
                wgpu::TextureSampleType::Float { filterable: false },
                wgpu::TextureViewDimension::D2Array,
            ),
            texture(
                3,
                wgpu::ShaderStages::FRAGMENT,
                wgpu::TextureSampleType::Uint,
                wgpu::TextureViewDimension::D2,
            ),
            texture(
                4,
                wgpu::ShaderStages::FRAGMENT,
                wgpu::TextureSampleType::Float { filterable: true },
                wgpu::TextureViewDimension::D2Array,
            ),
            wgpu::BindGroupLayoutEntry {
                binding: 5,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

/// How a layer at `origin` looks for its squares in view (`isard_core::mesh::pieces::Look`): the heights it may stand at, the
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
    texture: Option<Table>,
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
    #[cfg(target_arch = "wasm32")]
    pub fn texture(&self) -> Option<&Table> {
        self.texture.as_ref()
    }

    /// The pool's generation the table was built from (0: never)
    #[cfg(target_arch = "wasm32")]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The first cell (tile x and y at its level) and the level of the table, once an `update` built it
    pub fn table(&self) -> Option<((u32, u32), u8)> {
        self.texture.as_ref().map(|_| (self.first, self.level))
    }

    /// Position in cells of the table from its first cell, of a Mercator point (worked out in f64: a layer adds its
    /// vertices' offsets in f32, small numbers)
    #[cfg(target_arch = "wasm32")]
    pub fn cells(&self, m: DVec2) -> DVec2 {
        m * f64::from(1u32 << self.level) - DVec2::new(f64::from(self.first.0), f64::from(self.first.1))
    }

    /// Rebuilds the table of the extent `min`..`max` if the pool changed there since (a tile in or out over it), or
    /// the extent changed. Not on every change of the pool: each elevation tile arriving anywhere rebuilt every draped
    /// layer's table, frame after frame while the relief streamed in
    pub fn update(&mut self, gpu: &dyn Gpu, (min, max): (DVec2, DVec2), source: &RasterSource) {
        if source.generation() == self.generation {
            return;
        }

        let same = self.texture.is_some() && self.generation != 0 && self.extent == (min, max);
        let elsewhere = same
            && source.changed_since(self.generation).is_some_and(|mut tiles| {
                tiles.all(|tile| {
                    let (tile_min, tile_max) = tile.bounds();

                    tile_min.x > max.x || tile_min.y > max.y || tile_max.x < min.x || tile_max.y < min.y
                })
            });

        self.generation = source.generation();
        if elsewhere {
            return;
        }
        self.extent = (min, max);

        let table = isard_core::raster::page::table(min, max, source.options.max_z, source.loaded());
        self.first = table.first;
        self.level = table.level;
        // Of the same size (its extent's): written over, not made again
        if self.texture.as_ref().is_none_or(|texture| texture.size() != table.size) {
            self.texture = gpu.grid(TableFormat::Rgba8Uint, table.size).ok();
        }
        if let Some(texture) = &self.texture {
            gpu.write_table(texture, table.cells.as_flattened());
        }
    }
}

/// What an overlay's group binds: the relief's page table and pool, the draped raster's (None: the empty ones)
#[derive(Default, PartialEq)]
struct Bound {
    relief: (Option<u32>, Option<wgpu::TextureView>),
    raster: (Option<u32>, Option<wgpu::TextureView>),
}

/// The group (1) of a layer drawn over the ground: its anchor's uniforms, its drape over the relief and the page table
/// of the raster draped on it
pub struct Overlay {
    uniforms: Buffer,
    drape: Drape,
    raster: Drape,
    group: wgpu::BindGroup,
    bound: Bound,
    /// The bottom and top of a vector tile's prisms (metres), written with the anchor
    pub heights: (f64, f64),
    /// The first handle of its features in the picking pass (the features of a layer's batches or tiles before)
    pub pick_base: u32,
}

impl Overlay {
    pub fn new(shared: &crate::render::Shared) -> Self {
        let uniforms = shared.memory.uniforms(size_of::<AnchorUniforms>() as u64);
        let bound = Bound::default();
        let group = group(shared, &uniforms, &bound, (None, None));

        Self {
            uniforms,
            drape: Drape::default(),
            raster: Drape::default(),
            group,
            bound,
            heights: (0.0, 0.0),
            pick_base: 0,
        }
    }

    /// The layer's extent changed: new page tables
    pub fn invalidate(&mut self) {
        self.drape = Drape::default();
        self.raster = Drape::default();
    }

    /// Writes the frame's anchor: the layer's `origin`, its `extent` (Mercator) over which the relief is read
    pub fn prepare(&mut self, frame: &Frame, origin: DVec2, extent: (DVec2, DVec2)) {
        self.prepare_draped(frame, origin, extent, None);
    }

    /// The same, with a raster layer draped on the layer (`drape`: its tiles and its style), read over `extent` too
    pub fn prepare_draped(
        &mut self,
        frame: &Frame,
        origin: DVec2,
        extent: (DVec2, DVec2),
        drape: Option<(&RasterSource, DrapeStyle)>,
    ) {
        let view = frame.view;

        let memory = &frame.shared.memory;

        if let Some((source, _)) = frame.relief {
            self.drape.update(memory, extent, source);
        }
        match drape {
            Some((source, _)) => self.raster.update(memory, extent, source),
            None => self.raster = Drape::default(),
        }

        let relief = frame.relief.filter(|_| self.drape.texture.is_some());
        let raster = drape.filter(|_| self.raster.texture.is_some());
        let bound = Bound {
            relief: (
                relief.and(self.drape.texture.as_ref().map(Table::id)),
                relief.map(|(source, _)| source.pool().clone()),
            ),
            raster: (
                raster.and(self.raster.texture.as_ref().map(Table::id)),
                raster.map(|(source, _)| source.pool().clone()),
            ),
        };

        if bound != self.bound {
            let pages = (
                relief.and(self.drape.texture.as_ref()),
                raster.and(self.raster.texture.as_ref()),
            );

            self.group = group(frame.shared, &self.uniforms, &bound, pages);
            self.bound = bound;
        }

        let anchor = Anchor {
            origin,
            viewport: (
                frame.camera.width * frame.pixel_ratio,
                frame.camera.height * frame.pixel_ratio,
            ),
            page: (self.drape.first, self.drape.level),
            exaggeration: relief.map_or(0.0, |(_, exaggeration)| exaggeration),
            pick_base: self.pick_base,
            heights: self.heights,
            raster: raster_uniforms(&self.raster, origin, raster),
        };

        memory.write(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&AnchorUniforms::new(view, &anchor)),
        );
    }

    /// The group (1) the layer's pipelines read
    pub fn group(&self) -> &wgpu::BindGroup {
        &self.group
    }
}

/// The draped raster's uniforms (`Anchor::raster`, `raster_first`, `raster_style`) from its page `table`, once built:
/// its first cell's corner from the layer's `origin` (small, exact in f32), cells per Mercator unit and its level + 1;
/// the first cell, on every face or not; the opacity and the saturation. Zeros without a drape
fn raster_uniforms(table: &Drape, origin: DVec2, drape: Option<(&RasterSource, DrapeStyle)>) -> [[f32; 4]; 3] {
    match (drape, table.table()) {
        (Some((source, style)), Some(((x, y), level))) => {
            let cells = f64::from(1u32 << level);
            let first = DVec2::new(f64::from(x), f64::from(y)) / cells - origin;
            let [opacity, saturation] = style.strength(source, 1.0);

            [
                [first.x as f32, first.y as f32, cells as f32, f32::from(level) + 1.0],
                [x as f32, y as f32, f32::from(u8::from(style.all_faces)), 0.0],
                [opacity, saturation, 0.0, 0.0],
            ]
        }
        _ => [[0.0; 4]; 3],
    }
}

/// The overlay's group: its uniforms, the relief's page table and pool, the draped raster's, else the empty ones. A
/// page table given back is freed at a frame's start only: the group made again before, when the table changes
fn group(
    shared: &crate::render::Shared,
    uniforms: &Buffer,
    bound: &Bound,
    (relief_page, raster_page): (Option<&Table>, Option<&Table>),
) -> wgpu::BindGroup {
    let memory: &Memory = &shared.memory;
    let objects = memory.objects();
    let page = |table: Option<&Table>| table.map_or(&shared.empty_page, |t| objects.table(t));

    memory.device().create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("overlay"),
        layout: &shared.overlay_layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: objects.buffer(uniforms).as_entire_binding(),
            },
            view(1, page(relief_page)),
            view(2, bound.relief.1.as_ref().unwrap_or(&shared.empty_heights)),
            view(3, page(raster_page)),
            view(4, bound.raster.1.as_ref().unwrap_or(&shared.empty_pool)),
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::Sampler(&shared.linear),
            },
        ],
    })
}

/// A texture of the overlay's group
fn view(binding: u32, view: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::TextureView(view),
    }
}
