//! The body's surroundings, drawn behind and under the tiles: space behind the globe (a deep blue to black sky,
//! procedural stars fixed to the body's frame, a halo round its silhouette; none round an airless body), the plane's
//! optional atmosphere (`MapLibre`'s sky: a gradient from the horizon up, fog below it, where a tilted camera sees past
//! the end of the ground; the ground itself fades into the fog, `Atmosphere::fog`), and the globe's plain sphere under
//! the tiles, which fills the polar caps Web Mercator's tiles leave and gives the globe its outline while they load.
//! Space and the sphere are drawn in the globe projection only, fading out with it; under relief the sphere lies as
//! deep as the body's lowest ground (at the datum it would show its color over a canyon's floor forming the horizon).
//!
//! Here, the settings and what a frame draws of it (`Backdrop::prepare`); how each part is drawn is the renderer's
//! (`isard_graphic_engine::renderer::backdrop`).

pub mod settings;

use isard_graphic_engine::renderer::backdrop::{AtmosphereUniforms, BackdropDraws, GlobeUniforms, SpaceUniforms};
use isard_graphic_engine::renderer::ground::Grid;
use isard_graphic_engine::renderer::view::{axis, clip_matrix, matrix};
use isard_map::camera::View;
use isard_rhi::memory::Gpu;
use std::rc::Rc;

/// Sky, horizon and fog over the plane, after `MapLibre`'s `setSky`
#[derive(Clone, Copy, Debug)]
pub struct Atmosphere {
    /// Color high in the sky, RGB 0-1
    pub sky: [f32; 3],
    /// Color at the horizon, RGB 0-1
    pub horizon: [f32; 3],
    /// Color of the fog below the horizon and on the far ground, RGB 0-1
    pub fog: [f32; 3],
    /// Share of the field of view above the horizon over which the horizon turns into the sky, 0 to 1
    /// (isard's own: `MapLibre`'s is a share of half of it)
    pub sky_horizon_blend: f32,
    /// Share of half the field of view below the horizon over which the horizon turns into the fog, 0 to 1 (isard's own
    /// meaning: `MapLibre`'s `horizon-fog-blend` mixes the two colors)
    pub horizon_fog_blend: f32,
    /// Where the ground's fog starts, as a share of the distance to the far plane: 0 at the eye, 1 no fog (the way
    /// `MapLibre`'s `fog-ground-blend` goes, whose 0 is the map's center)
    pub fog_ground_blend: f32,
}

impl Atmosphere {
    /// Fog of the ground: its color and the distances (pixels of the local frame) where it starts and is full
    #[must_use]
    pub fn fog(&self, view: &View) -> ([f32; 3], [f32; 2]) {
        let far = view.far as f32;

        (self.fog, [far * self.fog_ground_blend.clamp(0.0, 1.0), far])
    }
}

/// The Earth's halo, a light blue at full strength
pub const HALO: [f32; 4] = [0.42, 0.66, 1.0, 1.0];

/// The Earth's globe under its tiles, before a basemap gives it its sea's color: the grey `#cacaca`
const EARTH_COLOR: [f32; 3] = [202.0 / 255.0; 3];

/// A halo from the page (RGB 0-1 and its strength), clamped; none without its 4 numbers
#[must_use]
pub fn halo(settings: Option<&[f32]>) -> [f32; 4] {
    match settings {
        Some(&[r, g, b, a]) => [r, g, b, a].map(|v| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 }),
        _ => [0.0; 4],
    }
}

/// How far under the datum the body's lowest ground lies (pixels), under relief of this exaggeration (None: no
/// relief, 0)
#[must_use]
pub fn depth(view: &View, exaggeration: Option<f32>) -> f64 {
    exaggeration.map_or(0.0, |e| {
        -view.body.relief.0.min(0.0) * f64::from(e.max(0.0)) * view.vertical
    })
}

/// The backdrop: its settings, and a frame's draws of it
pub struct Backdrop {
    /// The space behind the globe is drawn (off: none, and the atmosphere over the plane no longer fades out on the
    /// globe)
    pub enabled: bool,
    /// The atmosphere halo around the globe: RGB 0-1 and its strength, 0 for none (an airless body)
    pub halo: [f32; 4],
    /// The sky over the plane, None for none (the clear color shows)
    pub atmosphere: Option<Atmosphere>,
    /// The globe's color, RGB 0-1 (its alpha follows the globe factor, fading with it)
    pub color: [f32; 3],
    /// What the last frame prepared draws of it
    pub draws: BackdropDraws,
}

impl Backdrop {
    /// Enabled, the Earth's halo and globe, no atmosphere (until the page or the application gives another body,
    /// `settings::CelestialBody`); the sphere drawn as instances of `grid`
    pub fn new(gpu: &dyn Gpu, grid: Rc<Grid>) -> Self {
        Self {
            enabled: true,
            halo: HALO,
            atmosphere: None,
            color: EARTH_COLOR,
            draws: BackdropDraws::new(gpu, grid),
        }
    }

    /// Draws what `view` shows of it: the atmosphere over the plane, then space and the globe's sphere in the globe
    /// projection; `depth`: how far under the datum the lowest ground lies (pixels, `depth`)
    pub fn prepare(&mut self, gpu: &dyn Gpu, view: &View, depth: f64) {
        let globe = &view.globe;
        // Space off, the atmosphere stays whole on the globe
        let fade = if self.enabled { globe.factor } else { 0.0 };

        self.draws.clear();
        if let Some(atmosphere) = self.atmosphere.filter(|_| fade < 1.0) {
            let [sr, sg, sb] = atmosphere.sky;
            let [hr, hg, hb] = atmosphere.horizon;
            let [fr, fg, fb] = atmosphere.fog;

            self.draws.atmosphere(
                gpu,
                &AtmosphereUniforms {
                    inverse: matrix(&view.inverse),
                    sky: [sr, sg, sb, fade as f32],
                    horizon: [hr, hg, hb, atmosphere.sky_horizon_blend],
                    fog: [fr, fg, fb, atmosphere.horizon_fog_blend],
                },
            );
        }
        if globe.factor <= 0.0 {
            return;
        }
        if self.enabled {
            self.draws.space(
                gpu,
                &SpaceUniforms {
                    inverse: matrix(&view.inverse),
                    eye: axis(view.eye, globe.radius),
                    east: axis(globe.east, depth),
                    north: axis(globe.north, globe.factor),
                    up: axis(globe.up, 0.0),
                    halo: self.halo,
                },
            );
        }

        let [red, green, blue] = self.color;

        self.draws.sphere(
            gpu,
            &GlobeUniforms {
                matrix: clip_matrix(&view.view_proj),
                east: axis(globe.east, globe.radius),
                north: axis(globe.north, depth),
                up: axis(globe.up, 0.0),
                color: [red, green, blue, globe.factor as f32],
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_graphic_engine::renderer::draw::Material;
    use isard_map::camera::Camera;
    use isard_rhi::memory::Numbers;

    const SKY: Atmosphere = Atmosphere {
        sky: [0.2, 0.4, 0.8],
        horizon: [1.0; 3],
        fog: [0.9; 3],
        sky_horizon_blend: 0.5,
        horizon_fog_blend: 0.5,
        fog_ground_blend: 0.75,
    };

    /// The materials drawn of a backdrop with an atmosphere, space `enabled`, on the globe or the plane
    fn drawn(globe: bool, enabled: bool) -> Vec<Material> {
        let gpu = Numbers::default();
        let mut backdrop = Backdrop::new(&gpu, Rc::new(Grid::new(&gpu)));
        let mut camera = Camera::new(2.35, 48.85, 2.0);

        camera.globe = globe;
        backdrop.enabled = enabled;
        backdrop.atmosphere = Some(SKY);
        backdrop.prepare(&gpu, &camera.view(), 0.0);
        assert_eq!(backdrop.draws.draws_sphere(), globe);

        backdrop.draws.list().draws().iter().map(|d| d.material).collect()
    }

    #[test]
    fn the_atmosphere_is_the_plane_s_space_and_the_sphere_the_globe_s() {
        assert_eq!(drawn(false, true), [Material::Atmosphere]);
        assert_eq!(drawn(true, true), [Material::Space, Material::Globe]);
        // Without space, the atmosphere stays on the globe
        assert_eq!(drawn(true, false), [Material::Atmosphere, Material::Globe]);
    }

    #[test]
    fn the_ground_fades_into_the_fog_up_to_the_far_plane() {
        let view = Camera::new(2.35, 48.85, 12.0).view();
        let far = view.far as f32;

        assert_eq!(SKY.fog(&view), (SKY.fog, [far * 0.75, far]));
    }

    #[test]
    fn a_halo_is_four_numbers_clamped_or_none() {
        assert_eq!(halo(Some(&[2.0, -1.0, f32::NAN, 0.5])), [1.0, 0.0, 0.0, 0.5]);
        assert_eq!(halo(Some(&[1.0])), [0.0; 4]);
        assert_eq!(halo(None), [0.0; 4]);
    }
}
