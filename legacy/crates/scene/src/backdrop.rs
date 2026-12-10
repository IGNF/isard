//! What is drawn behind and under the tiles, before them, without a GPU: space behind the globe (a deep blue to black
//! sky, procedural stars fixed to the body's frame, a halo round its silhouette; none round an airless body), the
//! plane's optional atmosphere (`MapLibre`'s sky: a gradient from the horizon up, fog below it, where a tilted camera
//! sees past the end of the ground; the ground itself fades into the fog, `Atmosphere::fog`), and the globe's plain
//! sphere under the tiles, which fills the polar caps Web Mercator's tiles leave and gives the globe its outline while
//! they load. Space and the sphere are drawn in the globe projection only, fading out with it; under relief the sphere
//! lies as deep as the body's lowest ground (at the datum it would show its color over a canyon's floor forming the
//! horizon). Each frame its uniforms written (`prepare`), its draws listed (`list`: `Material::Atmosphere`, `Space`,
//! `Globe`, in that order).

use isard_graphic_engine::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh, Passes, Resources, Span};
use isard_graphic_engine::renderer::ground::Grid;
use isard_graphic_engine::renderer::view::{axis, clip_matrix, matrix};
use isard_graphic_engine::scene::tile_grid;
use isard_map::camera::View;
use isard_rhi::memory::{Buffer, BufferUse, Gpu};
use isard_rhi::memory::{Group, Handle};
use std::rc::Rc;

/// Sky, horizon and fog over the plane (`MapLibre`'s `setSky`)
#[derive(Clone, Copy, Debug)]
pub struct Atmosphere {
    /// Color high in the sky, RGB 0-1
    pub sky: [f32; 3],
    /// Color at the horizon, RGB 0-1
    pub horizon: [f32; 3],
    /// Color of the fog below the horizon and on the far ground, RGB 0-1
    pub fog: [f32; 3],
    /// Share of the field of view above the horizon over which the horizon turns into the sky, 0 to 1
    pub sky_horizon_blend: f32,
    /// Share of half the field of view below the horizon over which the horizon turns into the fog, 0 to 1
    pub horizon_fog_blend: f32,
    /// Share of the distance to the far plane over which the ground fades into the fog (0: no fog on the ground)
    pub fog_ground_blend: f32,
}

impl Atmosphere {
    /// Fog of the ground: its color and the distances (pixels of the local frame) where it starts and is full
    #[must_use]
    pub fn fog(&self, view: &View) -> ([f32; 3], [f32; 2]) {
        let far = view.far as f32;
        let blend = self.fog_ground_blend.clamp(0.0, 1.0);

        (self.fog, [far * (1.0 - blend), far])
    }
}

/// The Earth's halo, a light blue at full strength
const HALO: [f32; 4] = [0.42, 0.66, 1.0, 1.0];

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

/// Patches of the sphere: longitude × latitude, each one a grid (`tile_grid`)
const LON: usize = 8;
const LAT: usize = 4;

/// Uniforms of the space behind the globe, as `space.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SpaceUniforms {
    inverse: [f32; 16],
    eye: [f32; 4],
    east: [f32; 4],
    north: [f32; 4],
    up: [f32; 4],
    halo: [f32; 4],
}

/// Uniforms of the sky over the plane, as `atmosphere.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct AtmosphereUniforms {
    inverse: [f32; 16],
    sky: [f32; 4],
    horizon: [f32; 4],
    fog: [f32; 4],
}

/// Uniforms of the globe's base, as `globe.wgsl` reads them (its caps' too, `caps.wgsl`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GlobeUniforms {
    matrix: [f32; 16],
    east: [f32; 4],
    north: [f32; 4],
    up: [f32; 4],
    color: [f32; 4],
}

/// The bytes of `material`'s uniforms (`Space`, `Atmosphere`, else `Globe`), as its shader declares them: its buffer's,
/// and the size a backend's layout declares for them
#[must_use]
pub const fn uniforms_size(material: Material) -> u64 {
    (match material {
        Material::Atmosphere => size_of::<AtmosphereUniforms>(),
        Material::Space => size_of::<SpaceUniforms>(),
        _ => size_of::<GlobeUniforms>(),
    }) as u64
}

/// The handles of its draws: the material's own
const fn handle(material: Material) -> Handle {
    Handle(match material {
        Material::Atmosphere => 0,
        Material::Space => 1,
        _ => 2,
    })
}

/// The backdrop: its settings, its uniforms and the sphere's patches in the GPU's memory, a frame's draws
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
    /// The tiles' grid, the sphere's patches drawn as its instances
    grid: Rc<Grid>,
    patches: Buffer,
    /// The uniforms of the atmosphere, space and the globe, by their handle
    uniforms: [Buffer; 3],
    list: DrawList,
    /// The sphere is drawn this frame (its caps over it)
    sphere: bool,
}

impl Backdrop {
    /// Enabled, the Earth's halo, no atmosphere, a light grey globe; its patches and uniforms in `gpu`'s memory, the
    /// sphere drawn as instances of `grid`
    pub fn new(gpu: &dyn Gpu, grid: Rc<Grid>) -> Self {
        let pi = std::f32::consts::PI;
        let lon = |i: usize| -pi + 2.0 * pi * i as f32 / LON as f32;
        let lat = |j: usize| pi / 2.0 - pi * j as f32 / LAT as f32;
        let patches: Vec<f32> = (0..LAT)
            .flat_map(|j| (0..LON).flat_map(move |i| [lon(i), lat(j), lon(i + 1), lat(j + 1)]))
            .collect();

        Self {
            enabled: true,
            halo: HALO,
            atmosphere: None,
            color: [0.80, 0.86, 0.90],
            grid,
            patches: gpu.buffer(BufferUse::Instances, bytemuck::cast_slice(&patches)),
            uniforms: [Material::Atmosphere, Material::Space, Material::Globe].map(|m| gpu.uniforms(uniforms_size(m))),
            list: DrawList::default(),
            sphere: false,
        }
    }

    /// Writes the uniforms of the frame and lists what it draws: the atmosphere over the plane, then space and the
    /// globe's sphere in the globe projection; `depth`: how far under the datum the lowest ground lies (pixels,
    /// `depth`)
    pub fn prepare(&mut self, gpu: &dyn Gpu, view: &View, depth: f64) {
        let globe = &view.globe;
        let factor = if self.enabled { globe.factor } else { 0.0 };
        let atmosphere = self.atmosphere.filter(|_| factor < 1.0);
        let space = self.enabled && globe.factor > 0.0;

        self.sphere = globe.factor > 0.0;
        self.list
            .clear(Passes::NONE.with(isard_graphic_engine::renderer::draw::Pass::Color));
        if let Some(atmosphere) = &atmosphere {
            let [sr, sg, sb] = atmosphere.sky;
            let [hr, hg, hb] = atmosphere.horizon;
            let [fr, fg, fb] = atmosphere.fog;

            gpu.write(
                &self.uniforms[0],
                0,
                bytemuck::bytes_of(&AtmosphereUniforms {
                    inverse: matrix(&view.inverse),
                    sky: [sr, sg, sb, factor as f32],
                    horizon: [hr, hg, hb, atmosphere.sky_horizon_blend],
                    fog: [fr, fg, fb, atmosphere.horizon_fog_blend],
                }),
            );
            self.screen(Material::Atmosphere);
        }
        if space {
            gpu.write(
                &self.uniforms[1],
                0,
                bytemuck::bytes_of(&SpaceUniforms {
                    inverse: matrix(&view.inverse),
                    eye: axis(view.eye, globe.radius),
                    east: axis(globe.east, depth),
                    north: axis(globe.north, globe.factor),
                    up: axis(globe.up, 0.0),
                    halo: self.halo,
                }),
            );
            self.screen(Material::Space);
        }
        if self.sphere {
            let [red, green, blue] = self.color;

            gpu.write(
                &self.uniforms[2],
                0,
                bytemuck::bytes_of(&GlobeUniforms {
                    matrix: clip_matrix(&view.view_proj),
                    east: axis(globe.east, globe.radius),
                    north: axis(globe.north, depth),
                    up: axis(globe.up, 0.0),
                    color: [red, green, blue, globe.factor as f32],
                }),
            );
            self.list.push_instanced(
                Material::Globe,
                (handle(Material::Globe), handle(Material::Globe)),
                (0, tile_grid::FULL),
                (0, (LON * LAT) as u32),
            );
        }
    }

    /// A triangle over the screen of `material`
    fn screen(&mut self, material: Material) {
        self.list.push_spans(
            material,
            (handle(material), handle(material)),
            [Span::instances((0, 1), (0, 3))],
        );
    }

    /// The frame's draws (`prepare`)
    #[must_use]
    pub fn list(&self) -> &DrawList {
        &self.list
    }

    /// Its list and what its handles name, as the frame's walk takes them
    #[must_use]
    pub fn listed(&self) -> isard_graphic_engine::renderer::graph::Listed<'_> {
        (&self.list, self as &dyn Resources).into()
    }

    /// Whether the globe's sphere is drawn this frame: its caps go over it
    #[must_use]
    pub fn sphere(&self) -> bool {
        self.sphere
    }

    /// The globe's uniforms, as its caps read them too
    #[must_use]
    pub fn globe_uniforms(&self) -> &Buffer {
        &self.uniforms[2]
    }
}

/// The backdrop's draws by their handle: the screen's triangle or the sphere's patches, its uniforms
impl Resources for Backdrop {
    fn mesh(&self, draw: &Draw) -> Option<Mesh<'_>> {
        Some(match draw.material {
            Material::Globe => Mesh {
                vertices: Some(&self.grid.vertices),
                indices: Some(&self.grid.indices),
                instances: Some(&self.patches),
                more: None,
                short: false,
            },
            _ => Mesh {
                vertices: None,
                indices: None,
                instances: None,
                more: None,
                short: false,
            },
        })
    }

    fn bindings(&self, draw: &Draw) -> Option<Bindings<'_>> {
        Some(Bindings::Own {
            group: Group::new(self.uniforms.get(draw.bindings.0 as usize)?, &[]),
        })
    }
}
