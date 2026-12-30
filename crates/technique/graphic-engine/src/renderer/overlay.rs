//! What the layers drawn over the ground share (group 1 of their pipelines, `overlay.wgsl`'s `Anchor`): their
//! coordinates relative to the camera, exact at any zoom, the horizon of the globe, the depth bias in relief, and the
//! relief under them: a page table over their extent (one texel per tile of a fixed level, `pages::table`) gives the
//! slot and level of the deepest loaded elevation tile at each place, so a vertex finds its altitude with two fetches
//! and a bilinear read, as the ground does. The table is rebuilt only when the pool changes over the extent. A raster
//! layer draped on the layer (`prepare_draped`: the roofs of extrusions, of a vector tile's buildings) is read through
//! a page table of its own over the same extent.
//!
//! A layer's positions are kept in f32 as Mercator offsets from an origin of its own (the center of its extent), the
//! camera's offset from that origin given in two parts (hi + lo, `scene::split`). On the GPU the difference with a
//! vertex is taken first, exact near the camera, and only then scaled to pixels: a layer as wide as France stays still
//! to the pixel at zoom 22, where `origin + offset × world` in f32 jittered by several pixels.
//!
//! Technique level: the camera comes as numbers (`frame::LayerCamera`), the relief and the draped raster as pages of a
//! pool (`pages::SourcePages`); what the tiles hold is the layers'.

use crate::renderer::frame::{LayerCamera, LayerFrame};
use crate::renderer::pages::{self, SourcePages};
use crate::scene::{split, world_shift};
use glam::DVec2;
use isard_rhi::memory::{Buffer, Gpu, Group, Object, Table, TableFormat};

/// A margin (Mercator) around the extent of a page table: what lies on the very edge of a layer's extent (a circle's
/// center, a label's anchor) still falls in a cell of the table
pub const DRAPE_MARGIN: f64 = 1e-6;

/// A layer's anchor, past what the camera says
#[derive(Clone, Copy, Debug, Default)]
pub struct Anchor {
    /// The layer's origin (Mercator)
    pub origin: DVec2,
    /// The viewport, device pixels
    pub viewport: (f64, f64),
    /// Its page table over the relief: the first cell and the level of its cells
    pub page: ((u32, u32), u8),
    /// The relief's vertical exaggeration, 0 when the layer lies on a flat ground
    pub exaggeration: f32,
    /// The first handle of its features in the picking pass
    pub pick_base: u32,
    /// The bottom and top of a vector tile's prisms (metres)
    pub heights: (f64, f64),
    /// Its draped raster's: its first cell's corner from the origin, cells per unit and level + 1; the first cell, on
    /// every face or not; the opacity and the saturation. Zeros without one
    pub raster: [[f32; 4]; 3],
}

/// The anchor's uniforms, as `overlay.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct AnchorUniforms {
    origin: [f32; 2],
    camera_hi: [f32; 2],
    camera_lo: [f32; 2],
    viewport: [f32; 2],
    horizon: [f32; 4],
    page: [f32; 4],
    bias: [f32; 4],
    raster: [f32; 4],
    raster_first: [f32; 4],
    raster_style: [f32; 4],
}

impl AnchorUniforms {
    /// The uniforms of `anchor` seen by `camera`
    #[must_use]
    pub fn new(camera: &LayerCamera, anchor: &Anchor) -> Self {
        let offset = camera_offset(camera.center, anchor.origin);
        let ((xh, xl), (yh, yl)) = (split(offset.x), split(offset.y));
        let ((x, y), level) = anchor.page;
        // A shader's bias is its `DEPTH_BIAS` times this: a fraction of the distance along the view moves a clip depth
        // from 0 to 1 by near × the fraction
        let bias = camera.near;
        let [raster, raster_first, raster_style] = anchor.raster;

        Self {
            origin: [anchor.origin.x as f32, anchor.origin.y as f32],
            camera_hi: [xh, yh],
            camera_lo: [xl, yl],
            viewport: [(anchor.viewport.0 / 2.0) as f32, (anchor.viewport.1 / 2.0) as f32],
            horizon: camera.horizon,
            page: [x as f32, y as f32, f64::from(1u32 << level) as f32, anchor.exaggeration],
            bias: [
                bias as f32,
                anchor.pick_base as f32,
                anchor.heights.0 as f32,
                anchor.heights.1 as f32,
            ],
            raster,
            raster_first,
            raster_style,
        }
    }
}

/// The camera center's offset from a layer's origin, on the copy of the world nearest to the center (Mercator)
#[must_use]
pub fn camera_offset(center: DVec2, origin: DVec2) -> DVec2 {
    center - DVec2::new(origin.x + world_shift(origin, center), origin.y)
}

/// A raster layer draped on a 3D layer
#[derive(Clone, Copy)]
pub struct DrapeStyle {
    /// The raster layer's id
    pub raster: u32,
    /// On all the faces, not only those looking up (the roofs)
    pub all_faces: bool,
    /// 0 to 1, times the raster layer's
    pub opacity: f32,
}

impl DrapeStyle {
    /// Its opacity (times the raster layer's and the 3D layer's `opacity`) and its saturation, as `draped_color`
    /// takes them
    #[must_use]
    pub fn strength(self, source: SourcePages, opacity: f32) -> [f32; 2] {
        let [own, saturation] = source.strength;

        [self.opacity * opacity * own, saturation]
    }
}

/// The page table of a pool over an extent: the relief's under a layer, a raster's draped on a 3D Tiles tile
pub struct Drape {
    texture: Option<Table>,
    /// The pool the table was built from, by its texture array: a raster cut by a mask is read from another
    pool: Option<Object>,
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
            pool: None,
            generation: 0,
            extent: (DVec2::ZERO, DVec2::ZERO),
            first: (0, 0),
            level: 0,
        }
    }
}

impl Drape {
    /// The table, once an `update` built it
    #[must_use]
    pub fn texture(&self) -> Option<&Table> {
        self.texture.as_ref()
    }

    /// The pool's generation the table was built from (0: never)
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The first cell (tile x and y at its level) and the level of the table, once an `update` built it
    #[must_use]
    pub fn table(&self) -> Option<((u32, u32), u8)> {
        self.texture.as_ref().map(|_| (self.first, self.level))
    }

    /// Position in cells of the table from its first cell, of a Mercator point (worked out in f64: a layer adds its
    /// vertices' offsets in f32, small numbers)
    #[must_use]
    pub fn cells(&self, m: DVec2) -> DVec2 {
        m * f64::from(1u32 << self.level) - DVec2::new(f64::from(self.first.0), f64::from(self.first.1))
    }

    /// Rebuilds the table of the extent `min`..`max` if the pool changed there since (a tile in or out over it), or
    /// the extent or the pool is another. Not on every change of the pool, which would rebuild
    /// every draped layer's table at each elevation tile loaded, frame after frame while the relief streams in
    pub fn update(&mut self, gpu: &dyn Gpu, (min, max): (DVec2, DVec2), source: SourcePages) {
        let generation = source.pool.generation();
        let pool = Some(source.pool.image().object());

        let unmoved = self.pool == pool && self.extent == (min, max);

        if generation == self.generation && unmoved {
            return;
        }

        let same = self.texture.is_some() && self.generation != 0 && unmoved;
        let elsewhere = same && source.pool.changed_outside(self.generation, (min, max)) == Some(true);

        self.generation = generation;
        if elsewhere {
            return;
        }
        self.pool = pool;
        self.extent = (min, max);

        let table = pages::table(min, max, source.max_z, source.pool.loaded());
        self.first = table.first;
        self.level = table.level;
        // Of the same size (its extent's): written over, not made again. A device refuses none: a table is at most
        // `pages::MAX_SIDE` a side
        if self.texture.as_ref().is_none_or(|texture| texture.size() != table.size) {
            self.texture = gpu.grid(TableFormat::Rgba8Uint, table.size).ok();
        }
        if let Some(texture) = &self.texture {
            gpu.write_table(texture, table.cells.as_flattened());
        }
    }
}

/// What an overlay's group binds past its uniforms: the relief's page table and pool, the draped raster's (None: the
/// empty ones)
type Binds = [Option<Object>; 4];

/// The group (1) of a layer drawn over the ground: its anchor's uniforms, its drape over the relief and the page table
/// of the raster draped on it
pub struct Overlay {
    uniforms: Buffer,
    drape: Drape,
    raster: Drape,
    binds: Binds,
    /// The bottom and top of a vector tile's prisms (metres), written with the anchor
    pub heights: (f64, f64),
    /// The first handle of its features in the picking pass (the features of a layer's batches or tiles before)
    pub pick_base: u32,
}

impl Overlay {
    /// An overlay, its anchor's uniforms made in `gpu`; no page table until it prepares over the relief
    #[must_use]
    pub fn new(gpu: &dyn Gpu) -> Self {
        let uniforms = gpu.uniforms(size_of::<AnchorUniforms>() as u64);

        Self {
            uniforms,
            drape: Drape::default(),
            raster: Drape::default(),
            binds: [None; 4],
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
    pub fn prepare<View, Altitudes: ?Sized>(
        &mut self,
        frame: &LayerFrame<View, Altitudes>,
        origin: DVec2,
        extent: (DVec2, DVec2),
    ) {
        self.prepare_draped(frame, origin, extent, None);
    }

    /// The same, with a raster layer draped on the layer (`drape`: its tiles and its style), read over `extent` too
    pub fn prepare_draped<View, Altitudes: ?Sized>(
        &mut self,
        frame: &LayerFrame<View, Altitudes>,
        origin: DVec2,
        extent: (DVec2, DVec2),
        drape: Option<(SourcePages, DrapeStyle)>,
    ) {
        let memory = frame.gpu;

        if let Some(relief) = frame.relief {
            self.drape.update(memory, extent, relief.pages);
        }
        match drape {
            Some((source, _)) => self.raster.update(memory, extent, source),
            None => self.raster = Drape::default(),
        }

        let relief = frame.relief.filter(|_| self.drape.texture.is_some());
        let raster = drape.filter(|_| self.raster.texture.is_some());
        let page = |drape: &Drape| drape.texture.as_ref().map(Table::object);

        self.binds = [
            relief.and(page(&self.drape)),
            relief.map(|relief| relief.pages.pool.image().object()),
            raster.and(page(&self.raster)),
            raster.map(|(source, _)| source.pool.image().object()),
        ];

        let (width, height) = frame.camera.size;
        let anchor = Anchor {
            origin,
            viewport: (width * frame.pixel_ratio, height * frame.pixel_ratio),
            page: (self.drape.first, self.drape.level),
            exaggeration: relief.map_or(0.0, |relief| relief.exaggeration),
            pick_base: self.pick_base,
            heights: self.heights,
            raster: raster_uniforms(&self.raster, origin, raster),
        };

        memory.write(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&AnchorUniforms::new(&frame.camera, &anchor)),
        );
    }

    /// Writes the anchor of a layer drawn into a page of the ground (`ground_pages::LayerPages`) in `gpu`'s memory: its
    /// `origin`, the page's `side` (texels) its viewport; flat, no relief under it and no raster on it, off the globe
    pub fn prepare_page(&mut self, gpu: &dyn Gpu, camera: &LayerCamera, origin: DVec2, side: u32) {
        let side = f64::from(side);
        let anchor = Anchor {
            origin,
            viewport: (side, side),
            page: ((0, 0), 0),
            exaggeration: 0.0,
            pick_base: self.pick_base,
            heights: (0.0, 0.0),
            raster: [[0.0; 4]; 3],
        };
        let flat = LayerCamera {
            horizon: [0.0, 0.0, 0.0, -1.0],
            ..*camera
        };

        self.binds = [None; 4];
        gpu.write(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&AnchorUniforms::new(&flat, &anchor)),
        );
    }

    /// Its group (1), described: its anchor's uniforms, then the relief's page table and pool, the draped raster's
    #[must_use]
    pub fn bindings(&self) -> Group<'_> {
        Group::new(&self.uniforms, &self.binds)
    }
}

/// The draped raster's uniforms (`Anchor::raster`, `raster_first`, `raster_style`) from its page `table`, once built:
/// its first cell's corner from the layer's `origin` (small, exact in f32), cells per Mercator unit and its level + 1;
/// the first cell, on every face or not; the opacity and the saturation. Zeros without a drape
fn raster_uniforms(table: &Drape, origin: DVec2, drape: Option<(SourcePages, DrapeStyle)>) -> [[f32; 4]; 3] {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::renderer::pages::Pool;
    use isard_rhi::memory::{ArrayFormat, Numbers};

    #[test]
    fn the_uniforms_are_as_overlay_wgsl_lays_them() {
        // Four vec2, six vec4
        assert_eq!(size_of::<AnchorUniforms>(), (4 * 2 + 6 * 4) * 4);
    }

    #[test]
    fn camera_relative_offsets_stay_exact_far_from_the_origin() {
        // A layer as wide as France, its origin in the middle; the camera at zoom 22 over Lille
        let mercator = |lon: f64, lat: f64| {
            let y = (std::f64::consts::FRAC_PI_4 + lat.to_radians() / 2.0).tan().ln();

            DVec2::new(0.5 + lon / 360.0, 0.5 - y / std::f64::consts::TAU)
        };
        let world = 512.0 * 2f64.powi(22);
        let origin = mercator(2.5, 46.5);
        let center = mercator(3.06, 50.63);
        let point = mercator(3.060_01, 50.630_01);
        let offset = (point - origin).as_vec2();
        let camera = camera_offset(center, origin);
        let ((xh, xl), (yh, yl)) = (split(camera.x), split(camera.y));
        // The shader's arithmetic, in f32
        let plane = |o: f32, h: f32, l: f32| ((o - h) - l) * world as f32;
        let gpu = DVec2::new(f64::from(plane(offset.x, xh, xl)), f64::from(plane(offset.y, yh, yl)));
        let exact = (point - center) * world;

        // Within a pixel; the old `origin_px + offset * world` was off by several
        assert!((gpu - exact).length() < 1.0, "{gpu} {exact}");

        let old = (origin - center).as_vec2() * world as f32 + offset * world as f32;

        assert!((old.as_dvec2() - exact).length() > 1.0);
    }

    #[test]
    fn a_layer_given_another_pool_reads_its_tiles() {
        let gpu = Numbers::default();
        let pool = |tile| {
            let mut pool = Pool::new(&gpu, ArrayFormat::Rgba8, 4, 2).expect("a pool");

            pool.take(tile, 0.0);

            pool
        };
        // A raster's own tiles, then its pages cut by a mask, made after them, and back; a table's level is its
        // source's deepest, which tells here the one it was built from
        let (own, cut) = (pool((3, 0, 0)), pool((5, 0, 0)));
        let extent = (DVec2::ZERO, DVec2::splat(0.01));
        let mut drape = Drape::default();
        let mut level = |pool, max_z| {
            let strength = [1.0; 2];

            drape.update(&gpu, extent, SourcePages { pool, max_z, strength });

            drape.table().map(|(_, level)| level)
        };

        assert_eq!(
            [level(&own, 3), level(&cut, 5), level(&own, 3)],
            [Some(3), Some(5), Some(3)]
        );
    }
}
