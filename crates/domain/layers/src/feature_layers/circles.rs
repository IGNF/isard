//! A circle layer without a GPU: points drawn as discs with a stroke, styled per feature (fill and stroke colors, radius
//! and stroke width as zoom stops, a value through the layer's ramp): gauges, stations, marks. Each point an instance
//! of a quad, the disc worked out per pixel (`Material::Circles`, `circles.wgsl`), its edge fading over a share of it
//! (`MapLibre`'s `circle-blur`). Facing the screen (`MapLibre`'s
//! `circle-pitch-alignment: viewport`) or lying on the ground (`map`); in relief, standing on the ground, the hills
//! hiding them; on the globe, hidden past its horizon.
//!
//! The points are sorted by square of a grid over the layer (`isard_graphic_engine::scene::sorted_points`), in their order within a
//! square: only the squares in view are drawn, a span of instances each. Circles of different squares overlapping may
//! stack in another order than the points'.

use crate::Frame;
use glam::DVec2;
use isard_graphic_engine::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh, Pass, Passes, Resources, Span};
use isard_graphic_engine::renderer::feature_tables::{FeatureTables, Layout};
use isard_graphic_engine::renderer::graph::Layering;
use isard_graphic_engine::renderer::graph::Listed;
use isard_graphic_engine::renderer::overlay::{DRAPE_MARGIN, Overlay};
use isard_graphic_engine::scene::pieces::Grid;
use isard_graphic_engine::scene::sorted_points::{Point, sort};
use isard_map::camera::visible;
use isard_map::camera::visible::Visible;
use isard_map::map::layer::FrameScene;
use isard_rhi::memory::{Buffer, BufferUse, Gpu};
use isard_rhi::memory::{Group, Handle};

/// The least margin around the points when culling the layer, CSS pixels; its largest circle's radius and stroke past
/// it
const CULL_MARGIN: f64 = 128.0;

const _: () = assert!(size_of::<Point>() == 20);

/// The layer's own uniforms, as `circles.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CircleUniforms {
    params: [f32; 4],
}

/// A circle layer: its points sorted by grid square, a quad each
pub struct CircleLayer {
    /// Per-feature style (colors, radius and stroke width stops, values) and visibility
    pub features: FeatureTables,
    /// Lying on the ground rather than facing the screen
    pub on_ground: bool,
    /// The share of each circle, its stroke included, its edge fades over: 0 sharp, 1 opaque at its center only
    pub blur: f32,
    overlay: Overlay,
    uniforms: Buffer,
    /// The points, sorted (none while it has none)
    points: Option<Buffer>,
    origin: DVec2,
    min: DVec2,
    max: DVec2,
    /// The culling grid and the first point of each of its squares (and the end)
    grid: Grid,
    start: Vec<u32>,
    count: usize,
    /// The squares in view and their points, kept from frame to frame
    visible: Visible,
    /// This frame's draw: its points in view, a span of instances a square's run
    list: DrawList,
}

impl CircleLayer {
    /// Its points (x, y pairs in Mercator 0-1) and the feature of each (index below `feature_count`), sorted by square
    /// of the culling grid, in `gpu`'s memory
    ///
    /// # Errors
    ///
    /// When the features need a table past the GPU's largest texture
    pub fn new(gpu: &dyn Gpu, (points, feature): (&[f64], &[u32]), feature_count: usize) -> Result<Self, String> {
        let mut layer = Self {
            features: FeatureTables::new(gpu, feature_count, Layout::CIRCLE)?,
            on_ground: false,
            blur: 0.0,
            overlay: Overlay::new(gpu),
            uniforms: gpu.uniforms(size_of::<CircleUniforms>() as u64),
            points: None,
            origin: DVec2::ZERO,
            min: DVec2::ZERO,
            max: DVec2::ZERO,
            grid: Grid::over(DVec2::ZERO, DVec2::ZERO, 1.0),
            start: vec![0, 0],
            count: 0,
            visible: Visible::default(),
            list: DrawList::default(),
        };

        layer.set_geometry(gpu, points, feature);

        Ok(layer)
    }

    /// Replaces the points (Mercator, interleaved) and their features
    pub fn set_geometry(&mut self, gpu: &dyn Gpu, points: &[f64], feature: &[u32]) {
        let sorted = sort(points, feature);

        self.origin = sorted.origin();
        self.count = sorted.data.len();
        self.points = (self.count > 0).then(|| gpu.buffer(BufferUse::Instances, bytemuck::cast_slice(&sorted.data)));
        (self.min, self.max, self.grid, self.start) = (sorted.min, sorted.max, sorted.grid, sorted.start);
        self.visible.invalidate();
        // The extent changed: a new page table
        self.overlay.invalidate();
    }

    /// Lists this frame's draw (its points in view, drawn in the frame and picked) and writes what it reads; whether it
    /// draws
    pub fn prepare(&mut self, frame: &Frame) -> bool {
        let shows = self.count > 0 && self.features.layer.shows(frame.camera.zoom);

        self.list.clear(if shows {
            Material::Circles.passes()
        } else {
            Passes::NONE
        });
        if !shows {
            return false;
        }

        // How far the circles reach out of their points, CSS pixels
        let reach = CULL_MARGIN.max(f64::from(self.features.largest_sizes()));
        let look = visible::look(
            self.origin,
            frame.view,
            frame.relief.map(|relief| relief.exaggeration),
            reach / frame.view.world_size,
        );
        let ranges = self.visible.update(&self.grid, &self.start, frame.view, look);

        if ranges.is_empty() {
            self.list.clear(Passes::NONE);

            return false;
        }
        // Each span of instances a quad of four vertices
        self.list.push_spans(
            Material::Circles,
            (Handle(0), Handle(0)),
            ranges.iter().map(|&range| Span::instances(range, (0, 4))),
        );

        let pad = DVec2::splat(DRAPE_MARGIN);

        self.overlay
            .prepare(frame, self.origin, (self.min - pad, self.max + pad));
        self.features.prepare(frame.gpu, frame.camera.zoom, frame.pixel_ratio);
        frame.gpu.write(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&CircleUniforms {
                params: [if self.on_ground { 1.0 } else { 0.0 }, 0.0, self.blur, 0.0],
            }),
        );

        true
    }

    /// This frame's draw (`prepare`)
    #[must_use]
    pub fn list(&self) -> &DrawList {
        &self.list
    }
}

impl isard_map::map::layer::Layer for CircleLayer {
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

/// Its one draw: its points, its overlay, its features, its uniforms
impl Resources for CircleLayer {
    fn mesh(&self, _: &Draw) -> Option<Mesh<'_>> {
        Some(Mesh {
            vertices: Some(self.points.as_ref()?),
            indices: None,
            instances: None,
            more: None,
            short: false,
        })
    }

    fn bindings(&self, _: &Draw) -> Option<Bindings<'_>> {
        Some(Bindings::Circles {
            overlay: self.overlay.bindings(),
            features: self.features.bindings(),
            circles: Group::new(&self.uniforms, &[]),
        })
    }
}
