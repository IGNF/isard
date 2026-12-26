//! What is drawn behind and under the tiles, before them, without a GPU: the sky over the plane (`atmosphere`), the
//! space behind the globe with its stars and halo (`space`), the globe's plain sphere (`sphere`), each its uniforms
//! written and its draw listed, in the order asked for (`Material::Atmosphere`, `Space`, `Globe`). What of it a frame
//! draws, and its colors, are the caller's (`isard_layers::backdrop`).

use super::draw::{Bindings, Draw, DrawList, Material, Mesh, Pass, Passes, Resources, Span};
use super::graph::{Counted, Layering, Listed};
use super::ground::Grid;
use crate::scene::tile_grid;
use isard_rhi::memory::{Buffer, BufferUse, Gpu, Group, Handle};
use std::rc::Rc;

/// Patches of the sphere: longitude × latitude, each one a grid (`tile_grid`)
const LON: usize = 8;
const LAT: usize = 4;

/// Uniforms of the space behind the globe, as `space.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SpaceUniforms {
    /// Clip space to the local frame
    pub inverse: [f32; 16],
    /// The eye in the local frame; w: the body's radius
    pub eye: [f32; 4],
    /// The local frame's east; w: how far under the datum the lowest ground lies
    pub east: [f32; 4],
    /// Its north; w: how far the view is blended into the globe, 0 to 1
    pub north: [f32; 4],
    /// Its up
    pub up: [f32; 4],
    /// The halo round the globe: RGB 0-1 and its strength
    pub halo: [f32; 4],
}

/// Uniforms of the sky over the plane, as `atmosphere.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct AtmosphereUniforms {
    /// Clip space to the local frame
    pub inverse: [f32; 16],
    /// Color high in the sky; w: how far the view is blended into the globe, where it fades out
    pub sky: [f32; 4],
    /// Color at the horizon; w: the share of the field of view over which it turns into the sky
    pub horizon: [f32; 4],
    /// Color of the fog; w: the share of half the field of view over which the horizon turns into it
    pub fog: [f32; 4],
}

/// Uniforms of the globe's sphere, as `globe.wgsl` reads them (its caps' too, `caps.wgsl`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GlobeUniforms {
    /// The local frame to clip space, its depth from 0 to 1
    pub matrix: [f32; 16],
    /// The local frame's east; w: the body's radius
    pub east: [f32; 4],
    /// Its north; w: how far under the datum the sphere lies
    pub north: [f32; 4],
    /// Its up
    pub up: [f32; 4],
    /// Its color; w: its opacity
    pub color: [f32; 4],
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

/// The backdrop's draws: its uniforms and the sphere's patches in the GPU's memory, a frame's list
pub struct BackdropDraws {
    /// The tiles' grid, the sphere's patches drawn as its instances
    grid: Rc<Grid>,
    patches: Buffer,
    /// The uniforms of the atmosphere, space and the globe, by their handle
    uniforms: [Buffer; 3],
    list: DrawList,
    /// The sphere is drawn this frame (its caps over it)
    sphere: bool,
}

impl BackdropDraws {
    /// Its patches and uniforms in `gpu`'s memory, the sphere drawn as instances of `grid`; nothing listed yet
    pub fn new(gpu: &dyn Gpu, grid: Rc<Grid>) -> Self {
        let pi = std::f32::consts::PI;
        let lon = |i: usize| -pi + 2.0 * pi * i as f32 / LON as f32;
        let lat = |j: usize| pi / 2.0 - pi * j as f32 / LAT as f32;
        let patches: Vec<f32> = (0..LAT)
            .flat_map(|j| (0..LON).flat_map(move |i| [lon(i), lat(j), lon(i + 1), lat(j + 1)]))
            .collect();

        Self {
            grid,
            patches: gpu.buffer(BufferUse::Instances, bytemuck::cast_slice(&patches)),
            uniforms: [Material::Atmosphere, Material::Space, Material::Globe].map(|m| gpu.uniforms(uniforms_size(m))),
            list: DrawList::default(),
            sphere: false,
        }
    }

    /// Starts a frame's list: nothing drawn yet
    pub fn clear(&mut self) {
        self.list.clear(Passes::NONE.with(Pass::Color));
        self.sphere = false;
    }

    /// Draws the sky over the plane
    pub fn atmosphere(&mut self, gpu: &dyn Gpu, uniforms: &AtmosphereUniforms) {
        gpu.write(&self.uniforms[0], 0, bytemuck::bytes_of(uniforms));
        self.screen(Material::Atmosphere);
    }

    /// Draws the space behind the globe
    pub fn space(&mut self, gpu: &dyn Gpu, uniforms: &SpaceUniforms) {
        gpu.write(&self.uniforms[1], 0, bytemuck::bytes_of(uniforms));
        self.screen(Material::Space);
    }

    /// Draws the globe's sphere
    pub fn sphere(&mut self, gpu: &dyn Gpu, uniforms: &GlobeUniforms) {
        self.sphere = true;
        gpu.write(&self.uniforms[2], 0, bytemuck::bytes_of(uniforms));
        self.list.push_instanced(
            Material::Globe,
            (handle(Material::Globe), handle(Material::Globe)),
            (0, tile_grid::FULL),
            (0, (LON * LAT) as u32),
        );
    }

    /// A triangle over the screen of `material`
    fn screen(&mut self, material: Material) {
        self.list.push_spans(
            material,
            (handle(material), handle(material)),
            [Span::instances((0, 1), (0, 3))],
        );
    }

    /// The frame's draws
    #[must_use]
    pub fn list(&self) -> &DrawList {
        &self.list
    }

    /// Its list and what its handles name, as the frame's walk takes them
    #[must_use]
    pub fn listed(&self) -> Listed<'_> {
        // Behind every copy of the world: drawn once, from the camera's view
        Listed {
            list: &self.list,
            resources: self,
            layering: Layering {
                repeats: false,
                counted: Counted::Backdrop,
                ..Layering::PLAIN
            },
        }
    }

    /// Whether the globe's sphere is drawn this frame: its caps go over it
    #[must_use]
    pub fn draws_sphere(&self) -> bool {
        self.sphere
    }

    /// The globe's uniforms, as its caps read them too
    #[must_use]
    pub fn globe_uniforms(&self) -> &Buffer {
        &self.uniforms[2]
    }
}

/// The backdrop's draws by their handle: the screen's triangle or the sphere's patches, its uniforms
impl Resources for BackdropDraws {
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
