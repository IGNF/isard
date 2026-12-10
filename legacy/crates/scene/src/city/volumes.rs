//! A volume layer without a GPU: polygons between a floor and a ceiling (airspace, corridors, range rings),
//! translucent, hidden by what stands before them, picked per feature.
//!
//! Each polygon is its prism (`isard_core::mesh::volumes`): ceiling, floor and walls, its rings cut short so that a
//! wall on the relief follows it. The floor's and the ceiling's heights are the features' (`set_heights`, a table read
//! by the vertex shader), each above the ground or the sea, so that a new floor costs no new mesh. The walls and caps
//! are shaded by how they face up, and the floor's and ceiling's edges drawn along the walls in the outline's color and
//! width (the features' second color and first size).

use crate::Frame;
use glam::DVec2;
use isard_core::mesh::volumes::{VolumeMesh, VolumeVertex, volume_mesh};
use isard_graphic_engine::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh, Pass, Passes, Resources};
use isard_graphic_engine::renderer::feature_tables::{FeatureTables, Layout};
use isard_graphic_engine::renderer::overlay::Overlay;
use isard_graphic_engine::scene::shapes::Polygons;
use isard_rhi::memory::{Buffer, BufferUse, Gpu, Table, TableFormat};
use isard_rhi::memory::{Group, Handle};

const _: () = assert!(size_of::<VolumeVertex>() == 24);

/// Mercator margin round the volumes over which the relief is read: their walls stand on their edges
const DRAPE_MARGIN: f64 = 1e-6;

/// A volume layer: its prisms' triangles, the features' styles and heights
pub struct VolumeLayer {
    /// Per-feature style (color, outline's width and color) and visibility
    pub features: FeatureTables,
    overlay: Overlay,
    /// Per feature its floor and ceiling (metres), 1 where each is above the sea (`Rgba32Float`)
    heights: Table,
    vertices: Buffer,
    indices: Buffer,
    count: u32,
    origin: DVec2,
    extent: (DVec2, DVec2),
    list: DrawList,
}

impl VolumeLayer {
    /// The volumes of `polygons` (Mercator), each that of `feature[polygon]`, `feature_count` features, in `gpu`'s
    /// memory
    ///
    /// # Errors
    ///
    /// When the features need a table past the GPU's largest texture
    pub fn new(gpu: &dyn Gpu, polygons: &Polygons, feature: &[u32], feature_count: usize) -> Result<Self, String> {
        let mut layer = Self {
            features: FeatureTables::new(gpu, feature_count, Layout::CIRCLE)?,
            overlay: Overlay::new(gpu),
            heights: gpu.table(TableFormat::Rgba32Float, feature_count.max(1))?,
            vertices: gpu.buffer(BufferUse::Vertices, &[]),
            indices: gpu.buffer(BufferUse::Indices, &[]),
            count: 0,
            origin: DVec2::ZERO,
            extent: (DVec2::ZERO, DVec2::ZERO),
            list: DrawList::default(),
        };

        layer.set_geometry(gpu, polygons, feature);

        Ok(layer)
    }

    /// Replaces the volumes (the styles and heights stay, by feature)
    pub fn set_geometry(&mut self, gpu: &dyn Gpu, polygons: &Polygons, feature: &[u32]) {
        let VolumeMesh {
            vertices,
            indices,
            origin,
            min,
            max,
        } = volume_mesh(polygons, feature);

        self.vertices = gpu.buffer(BufferUse::Vertices, bytemuck::cast_slice(&vertices));
        self.indices = gpu.buffer(BufferUse::Indices, bytemuck::cast_slice(&indices));
        self.count = indices.len() as u32;
        self.origin = origin;
        self.extent = (min, max);
        // The extent changed: a new page table
        self.overlay.invalidate();
    }

    /// The features' floors and ceilings: four numbers each, the floor and the ceiling (metres), 1 where each is
    /// above the sea (else above the ground)
    pub fn set_heights(&self, gpu: &dyn Gpu, heights: &[f32]) {
        gpu.write_table(&self.heights, bytemuck::cast_slice(heights));
    }

    /// Lists this frame's draw (its prisms, drawn in the frame and picked) and writes what it reads; whether it draws
    pub fn prepare(&mut self, frame: &Frame) -> bool {
        let shown = self.count > 0 && self.features.layer.shows(frame.camera.zoom);

        self.list.clear(Passes::NONE);
        if !shown {
            return false;
        }

        let pad = DVec2::splat(DRAPE_MARGIN);

        self.overlay
            .prepare(frame, self.origin, (self.extent.0 - pad, self.extent.1 + pad));
        self.features.prepare(frame.gpu, frame.camera.zoom, frame.pixel_ratio);
        self.list.clear(Material::Volumes.passes());
        self.list
            .push(Material::Volumes, (Handle(0), Handle(0)), &[(0, self.count)]);

        true
    }

    /// This frame's draw (`prepare`)
    #[must_use]
    pub fn list(&self) -> &DrawList {
        &self.list
    }
}

impl isard_map::map::layers::Layer for VolumeLayer {
    fn pickable(&self) -> bool {
        self.list().passes.has(Pass::Pick)
    }
}

/// Its one draw: its prisms, its overlay, its features, its heights
impl Resources for VolumeLayer {
    fn mesh(&self, _: &Draw) -> Option<Mesh<'_>> {
        Some(Mesh {
            vertices: Some(&self.vertices),
            indices: Some(&self.indices),
            instances: None,
            more: None,
            short: false,
        })
    }

    fn bindings(&self, _: &Draw) -> Option<Bindings<'_>> {
        Some(Bindings::Volumes {
            overlay: self.overlay.bindings(),
            features: self.features.bindings(),
            heights: Group::tables(&[Some(self.heights.object())]),
        })
    }
}
