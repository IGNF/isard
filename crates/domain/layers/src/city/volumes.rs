//! A volume layer: polygons between a floor and a ceiling (airspace, corridors, range rings), translucent, hidden by what
//! stands before them, picked per feature. What it keeps on the GPU is by handle (`isard_rhi::memory`).
//!
//! Each polygon is its prism (`mesh`): ceiling, floor and walls, its rings cut short so that a
//! wall on the relief follows it. The floor's and the ceiling's heights are the features' (`set_heights`, a table read
//! by the vertex shader), each above the ground, the sea or the ellipsoid, so that a new floor costs no new mesh. The walls and caps
//! are shaded by how they face up, and the floor's and ceiling's edges drawn along the walls in the outline's color and
//! width (the features' second color and first size).

#[cfg(isard_api)]
pub mod api;
mod mesh;
pub mod shapes;

use crate::Frame;
use glam::DVec2;
use isard_graphic_engine::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh, Pass, Passes, Resources};
use isard_graphic_engine::renderer::feature_tables::{FeatureTables, Layout};
use isard_graphic_engine::renderer::graph::Layering;
use isard_graphic_engine::renderer::graph::Listed;
use isard_graphic_engine::renderer::material::VOLUME_BYTES;
use isard_graphic_engine::renderer::overlay::{DRAPE_MARGIN, Overlay};
use isard_graphic_engine::scene::shapes::Polygons;
use isard_map::map::layer::FrameScene;
use isard_rhi::memory::{Buffer, BufferUse, Gpu, Table, TableFormat};
use isard_rhi::memory::{Group, Handle};
use mesh::{VolumeMesh, VolumeVertex, volume_mesh};
use shapes::Shapes;

const _: () = assert!(size_of::<VolumeVertex>() == VOLUME_BYTES as usize);

/// A volume layer: its prisms' triangles, the features' styles and heights
pub struct VolumeLayer {
    /// Per-feature style (color, outline's width and color) and visibility
    pub features: FeatureTables,
    overlay: Overlay,
    /// Per feature its floor and ceiling (metres) and what each is above, as `set_heights` takes them (`Rgba32Float`)
    heights: Table,
    /// The prisms; their vertices written again when the relief comes to be raised by the geoid, or no longer is
    mesh: VolumeMesh,
    /// Whether the vertices on the GPU hold the geoid's height
    raised: bool,
    vertices: Buffer,
    indices: Buffer,
    list: DrawList,
    /// The polygons in longitudes and latitudes the page's features made (`set_shapes`), tested by `at`
    shapes: Shapes,
    /// The heights last set, four numbers a feature (`set_heights`), tested by `at`
    floors_and_ceilings: Vec<f32>,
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
            mesh: VolumeMesh::default(),
            raised: false,
            list: DrawList::default(),
            shapes: Shapes::default(),
            floors_and_ceilings: Vec::new(),
        };

        layer.set_geometry(gpu, polygons, feature);

        Ok(layer)
    }

    /// Replaces the volumes (the styles and heights stay, by feature)
    pub fn set_geometry(&mut self, gpu: &dyn Gpu, polygons: &Polygons, feature: &[u32]) {
        self.mesh = volume_mesh(polygons, feature);
        self.raised = false;
        self.vertices = gpu.buffer(BufferUse::Vertices, bytemuck::cast_slice(&self.mesh.vertices));
        self.indices = gpu.buffer(BufferUse::Indices, bytemuck::cast_slice(&self.mesh.indices));
        // The extent changed: a new page table
        self.overlay.invalidate();
    }

    /// Replaces the volumes by the polygons of the page's features (`Shapes::of`), kept to test points against
    pub fn set_shapes(&mut self, gpu: &dyn Gpu, shapes: Shapes) {
        let (points, ring_start, polygon_start) = shapes.mercator();
        let polygons = Polygons {
            points: &points,
            ring_start: &ring_start,
            polygon_start: &polygon_start,
        };

        self.set_geometry(gpu, &polygons, &shapes.feature);
        self.shapes = shapes;
    }

    /// The features' floors and ceilings: four numbers each, the floor and the ceiling (metres), then what each is above:
    /// the ground (0), the sea (1) or the ellipsoid (2)
    pub fn set_heights(&mut self, gpu: &dyn Gpu, heights: &[f32]) {
        gpu.write_table(&self.heights, bytemuck::cast_slice(heights));
        self.floors_and_ceilings = heights.to_vec();
    }

    /// The features whose volumes hold a point (longitude, latitude) at `altitude` metres above the sea, `ground` the
    /// relief's altitude there, above the sea too, `sea` the sea level's height above the ellipsoid, each once in their
    /// order
    #[must_use]
    pub fn at(&self, lon_lat: DVec2, altitude: f64, ground: f64, sea: f64) -> Vec<u32> {
        let mut found = self.shapes.holding(lon_lat);

        found.retain(|&feature| between(&self.floors_and_ceilings, feature, altitude, (ground, sea)));
        found
    }

    /// The features shown whose volumes hold each point of a track (longitude, latitude, altitude above the sea);
    /// `heights`: the relief's altitude at a longitude and a latitude, above the sea, and the sea level's height above
    /// the ellipsoid; `shown`: a byte a feature, 0 hidden (empty: all shown)
    #[must_use]
    pub fn at_each(&self, track: &[[f64; 3]], heights: impl Fn(f64, f64) -> (f64, f64), shown: &[u8]) -> Vec<Vec<u32>> {
        track
            .iter()
            .map(|&[lon, lat, altitude]| {
                let (ground, sea) = heights(lon, lat);
                let mut found = self.at(DVec2::new(lon, lat), altitude, ground, sea);

                found.retain(|&f| shown.get(f as usize).is_none_or(|&s| s != 0));
                found
            })
            .collect()
    }

    /// Lists this frame's draw (its prisms, drawn in the frame and picked) and writes what it reads; whether it draws
    pub fn prepare(&mut self, frame: &Frame) -> bool {
        let shown = !self.mesh.indices.is_empty() && self.features.layer.shows(frame.camera.zoom);

        self.list.clear(Passes::NONE);
        if !shown {
            return false;
        }

        let raised = frame.relief.is_some_and(|relief| relief.raised_by_geoid);

        if raised != self.raised {
            self.mesh.raise(raised);
            self.raised = raised;
            self.vertices = frame
                .gpu
                .buffer(BufferUse::Vertices, bytemuck::cast_slice(&self.mesh.vertices));
        }

        let pad = DVec2::splat(DRAPE_MARGIN);

        self.overlay
            .prepare(frame, self.mesh.origin, (self.mesh.min - pad, self.mesh.max + pad));
        self.features.prepare(frame.gpu, frame.camera.zoom, frame.pixel_ratio);
        self.list.clear(Material::Volumes.passes());
        self.list.push(
            Material::Volumes,
            (Handle(0), Handle(0)),
            &[(0, self.mesh.indices.len() as u32)],
        );

        true
    }

    /// This frame's draw (`prepare`)
    #[must_use]
    pub fn list(&self) -> &DrawList {
        &self.list
    }
}

/// Whether `altitude` (metres above the sea) is between a feature's floor and ceiling (`heights`: four numbers a feature,
/// as `set_heights` takes them), `ground` the relief's altitude there above the sea, `sea` the sea level's above the
/// ellipsoid
fn between(heights: &[f32], feature: u32, altitude: f64, (ground, sea): (f64, f64)) -> bool {
    let at = feature as usize * 4;
    let Some(&[floor, ceiling, floor_above, ceiling_above]) = heights.get(at..at + 4) else {
        return false;
    };
    let above_sea = |height: f32, above: f32| {
        f64::from(height)
            + match above {
                0.0 => ground,
                1.0 => 0.0,
                _ => -sea,
            }
    };

    (above_sea(floor, floor_above)..=above_sea(ceiling, ceiling_above)).contains(&altitude)
}

impl isard_map::map::layer::Layer for VolumeLayer {
    fn update(&mut self, frame: &crate::Frame<'_>, _loading: &isard_map::map::update::FrameLoading<'_>) -> bool {
        Self::prepare(self, frame);

        false
    }

    /// Its list of the frame (`update`'s), its handles its own
    fn lists<'a>(&'a self, scene: &mut FrameScene<'a>, layering: Layering) {
        scene.layers.push(Listed {
            list: Self::list(self),
            resources: self,
            layering,
        });
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_is_between_floor_and_ceiling_above_the_ground_or_the_sea() {
        // Feature 0 from 500 m above the sea to 3000; feature 1 from 100 m above the ground to 3000 above the sea
        let heights = [500.0, 3000.0, 1.0, 1.0, 100.0, 3000.0, 0.0, 1.0];

        assert!(between(&heights, 0, 1000.0, (2000.0, 0.0)));
        assert!(!between(&heights, 0, 400.0, (2000.0, 0.0)));
        assert!(!between(&heights, 0, 3100.0, (2000.0, 0.0)));
        assert!(!between(&heights, 1, 2050.0, (2000.0, 0.0)));
        assert!(between(&heights, 1, 2150.0, (2000.0, 0.0)));
        assert!(!between(&heights, 2, 1000.0, (0.0, 0.0)), "no such feature");
    }

    #[test]
    fn a_height_above_the_ellipsoid_is_brought_above_the_sea() {
        // From 100 m above the ellipsoid to 200, where the sea level is 50 m above it: 50 m above the sea to 150
        let heights = [100.0, 200.0, 2.0, 2.0];

        assert!(between(&heights, 0, 60.0, (0.0, 50.0)));
        assert!(!between(&heights, 0, 160.0, (0.0, 50.0)));
    }

    #[test]
    fn no_point_is_in_a_volume_without_a_floor_or_a_ceiling() {
        let heights = [f32::NAN, 3000.0, 0.0, 1.0, 0.0, f32::NAN, 0.0, 1.0];

        assert!(!between(&heights, 0, 1000.0, (0.0, 0.0)));
        assert!(!between(&heights, 1, 1000.0, (0.0, 0.0)));
    }
}
