//! What a ground layer holds and draws: an application's WGSL `ground(offset)` run over the ground's own tiles, drawn
//! again (`super::GroundMaterial`), its uniforms and textures in the GPU's memory (`inputs`), its draws listed each
//! frame. The mesh and the first group of its draws are the ground's (`renderer::ground::Ground`): the pair of both
//! is what a backend draws its list from (`OverGround`). Where it shows is the caller's (`isard_layers::relief`).

use super::inputs::{Inputs, Texels, described_with};
use super::{CustomRef, GROUND_ISARD_UNIFORMS, GroundMaterial, intern_ground};
use crate::renderer::draw::{Bindings, Draw, DrawList, Mesh, Passes, Resources};
use crate::renderer::ground::Ground;
use glam::DVec2;
use isard_rhi::memory::{ArrayFormat, Buffer, Gpu, Group};

/// The engine's uniforms of a ground layer (`isard` in its shader, `Shader::Ground`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct IsardUniforms {
    anchor_offset: [f32; 2],
    zoom: f32,
    pixel_ratio: f32,
    bounds: [f32; 4],
    fog: [f32; 4],
    range: [f32; 4],
}

const _: () = assert!(size_of::<IsardUniforms>() as u64 == GROUND_ISARD_UNIFORMS);

/// Where a ground layer shows this frame, as its shader reads it
pub struct GroundLayerView {
    /// The camera's center from the layer's anchor (Mercator)
    pub center: DVec2,
    /// Its bounds from its anchor (Mercator): their least and greatest corners
    pub bounds: (DVec2, DVec2),
    /// The camera's zoom
    pub zoom: f64,
    /// Device pixels per CSS pixel
    pub pixel_ratio: f64,
    /// The atmosphere's fog over the ground: its color and range; none without an atmosphere
    pub fog: Option<([f32; 3], [f32; 2])>,
    /// Whether the ground's tiles follow the globe's curve (`GroundView::curved`)
    pub curved: bool,
}

/// A ground layer's draws: its material held, its inputs, its list. A texture new or of another kind interns its
/// material again, and so does the relief coming or going (its depth tested in relief only)
pub struct GroundLayerDraws {
    /// Its material, held while the layer lives (its pipelines kept by the backends)
    held: CustomRef,
    material: GroundMaterial,
    isard: Buffer,
    inputs: Inputs,
    /// Drawn at all
    pub visible: bool,
    list: DrawList,
}

impl GroundLayerDraws {
    /// Of an application's `code` reading `uniforms` (each a name and its WGSL type), on a body of `circumference`
    /// metres; nothing to draw before `prepare`
    ///
    /// # Errors
    ///
    /// Its uniforms not laid out (`custom::intern_ground`)
    pub fn new(gpu: &dyn Gpu, code: &str, uniforms: &[(String, String)], circumference: f64) -> Result<Self, String> {
        let material = GroundMaterial {
            code: code.to_owned(),
            uniforms: uniforms.to_vec(),
            textures: Vec::new(),
            circumference,
            lifted: false,
        };

        Ok(Self {
            held: intern_ground(material.clone())?,
            inputs: Inputs::new(&material.uniforms, 0)?,
            material,
            isard: gpu.uniforms(GROUND_ISARD_UNIFORMS),
            visible: true,
            list: DrawList::default(),
        })
    }

    /// Its uniform `name` (`u.<name>`), its numbers (column major for a matrix)
    ///
    /// # Errors
    ///
    /// No uniform of that name, or numbers not of its type
    pub fn set_uniform(&mut self, gpu: &dyn Gpu, name: &str, values: &[f64]) -> Result<(), String> {
        self.inputs.set_uniform(gpu, name, values)
    }

    /// Creates or replaces its texture `name`: `format`, `size` texels (width, height, and its layers: 0 for a 2D
    /// texture, else a 2D array), filled with `data` if given. A new name, or another format or kind, makes its
    /// material again
    ///
    /// # Errors
    ///
    /// A name WGSL does not take, a size of 0, `data` shorter than the texels, too many textures, or no image of that
    /// size
    pub fn set_texture(
        &mut self,
        gpu: &dyn Gpu,
        name: &str,
        format: ArrayFormat,
        size: (u32, u32, u32),
        data: Option<&[u8]>,
    ) -> Result<(), String> {
        let texels = Texels::new(name, format, size, data)?;

        if let Some(textures) = described_with(&self.material.textures, texels.described(name)) {
            self.remake(GroundMaterial {
                textures,
                ..self.material.clone()
            })?;
        }

        let k = self.material.textures.iter().position(|t| t.name == name).unwrap_or(0);

        self.inputs.set_texture(gpu, k, &texels)
    }

    /// A region of its texture `name`: `size` texels at `origin` of layer `layer`, `data` its texels row after row
    ///
    /// # Errors
    ///
    /// No texture of that name, a region out of its bounds, or `data` shorter than its texels
    pub fn update_texture(
        &self,
        gpu: &dyn Gpu,
        name: &str,
        region: ((u32, u32), (u32, u32), u32),
        data: &[u8],
    ) -> Result<(), String> {
        let k = self
            .material
            .textures
            .iter()
            .position(|t| t.name == name)
            .ok_or_else(|| format!("no texture {name}"))?;

        self.inputs
            .update_texture(gpu, (k, &self.material.textures[k]), region, data)
    }

    /// Its material made again from `material`, held in place of the one before (freed once no layer holds it)
    fn remake(&mut self, material: GroundMaterial) -> Result<(), String> {
        self.held = intern_ground(material.clone())?;
        self.material = material;

        Ok(())
    }

    /// Writes the engine's uniforms for the frame (`view`) and lists its draws: the tiles of the frame's `ground`
    /// recorded so far whose Mercator bounds `keep` accepts, drawn again; nothing hidden, or before the ground is drawn
    pub fn prepare(
        &mut self,
        gpu: &dyn Gpu,
        ground: &Ground,
        view: &GroundLayerView,
        keep: impl Fn(DVec2, DVec2) -> bool,
    ) {
        self.list.clear(Passes::NONE);
        if !self.visible || ground.ground_drawn().is_none() {
            return;
        }
        // Made for the relief or not: its depth tested in relief only
        if self.material.lifted != ground.ground_lifted() {
            self.remake(GroundMaterial {
                lifted: ground.ground_lifted(),
                ..self.material.clone()
            })
            .unwrap_or_else(|e| unreachable!("the inputs of the material before, interned: {e}"));
        }

        let ([red, green, blue], [start, end]) = view.fog.unwrap_or(([0.0; 3], [0.0; 2]));
        let (low, high) = view.bounds;
        let uniforms = IsardUniforms {
            anchor_offset: [view.center.x as f32, view.center.y as f32],
            zoom: view.zoom as f32,
            pixel_ratio: view.pixel_ratio as f32,
            bounds: [low.x as f32, low.y as f32, high.x as f32, high.y as f32],
            fog: [red, green, blue, 0.0],
            range: [start, end, 0.0, 0.0],
        };

        gpu.write(&self.isard, 0, bytemuck::bytes_of(&uniforms));
        self.list.clear(self.held.material().passes());
        ground.draw_again(
            &mut self.list,
            self.held.material(),
            view.curved,
            &ground.ground_runs(keep),
        );
    }

    /// Its list of the frame
    #[must_use]
    pub fn list(&self) -> &DrawList {
        &self.list
    }

    /// What a backend draws its list from: the frame's `ground` (uploaded) and its own inputs
    #[must_use]
    pub fn over<'a>(&'a self, ground: &'a Ground) -> OverGround<'a> {
        OverGround { ground, draws: self }
    }
}

/// What a ground layer's list is drawn from: the ground's mesh and group, by the handles of the ground's draw drawn
/// again, and the layer's own group after it
pub struct OverGround<'a> {
    ground: &'a Ground,
    draws: &'a GroundLayerDraws,
}

impl<'a> OverGround<'a> {
    /// The layer's list of the frame; none when it draws nothing
    #[must_use]
    pub fn list(&self) -> Option<&'a DrawList> {
        Some(&self.draws.list).filter(|list| list.passes != Passes::NONE)
    }
}

impl Resources for OverGround<'_> {
    fn mesh(&self, draw: &Draw) -> Option<Mesh<'_>> {
        self.ground.mesh(draw)
    }

    fn bindings(&self, draw: &Draw) -> Option<Bindings<'_>> {
        let Bindings::Ground { ground } = self.ground.bindings(draw)? else {
            return None;
        };

        Some(Bindings::GroundLayer {
            ground,
            layer: Group::new(&self.draws.isard, &self.draws.inputs.objects()),
        })
    }
}
