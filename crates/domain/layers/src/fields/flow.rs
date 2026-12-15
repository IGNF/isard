//! A flow layer: the particles of a field of velocities (`isard_graphic_engine::scene::flow`) stepped in the map's
//! view, their trails drawn (`isard_graphic_engine::renderer::flow`): wind maps, currents, the wind of the streets.
//! What the particles need of the map is given here: the projection, and each step what the camera sees.

use glam::DVec4;
use isard_geodesy::crs;
use isard_graphic_engine::renderer::flow::Trails;
use isard_graphic_engine::scene::flow::Spawn;
use isard_map::camera::Camera;
use isard_rhi::memory::Gpu;

/// A flow layer: its particles and their trails in the GPU's memory
pub struct FlowLayer {
    /// Its field, particles, style and trails
    pub trails: Trails,
}

impl FlowLayer {
    /// A layer of `particles` particles (rounded up to whole rows of the trails' table) with trails of `slots`
    /// positions, in `gpu`'s memory
    ///
    /// # Errors
    ///
    /// When the trails need a table past the GPU's largest texture
    pub fn new(gpu: &dyn Gpu, particles: usize, slots: usize) -> Result<Self, String> {
        Ok(Self {
            trails: Trails::new(gpu, particles, slots, crs::mercator)?,
        })
    }
}

impl isard_map::map::layers::Layer for FlowLayer {}

/// What a step of the particles needs of `camera` (its view now), particles born within `bounds`
#[must_use]
pub fn spawn(camera: &Camera, bounds: [f64; 4]) -> Spawn {
    let lat = crs::lon_lat(camera.center).y;
    let view = camera.view();
    let center_x = camera.center.x;

    Spawn {
        bounds,
        metres_per_pixel: camera.body.circumference() * lat.to_radians().cos() / camera.world_size(),
        area: camera.width * camera.height,
        radius: camera.body.radius,
        // On screen: in front of the camera, within the viewport (and a little past it), this side of the globe
        sees: Box::new(move |lon, lat| {
            let m = crs::mercator(lon, lat);
            let p = view.position(m, -(m.x - center_x).round());

            if view.globe.factor > 0.0 && !view.faces_camera(p) {
                return false;
            }

            let clip = view.view_proj * DVec4::new(p.x, p.y, p.z, 1.0);

            clip.w > 0.0 && (clip.x / clip.w).abs() <= 1.05 && (clip.y / clip.w).abs() <= 1.05
        }),
    }
}
