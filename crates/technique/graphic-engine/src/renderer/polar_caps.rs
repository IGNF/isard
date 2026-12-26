//! The polar caps of a raster layer: past Web Mercator's last latitude (85.05°), where no tile reaches, each pole's image
//! (the pole seen from above) laid on a disc of the globe's sphere, over it and under the tiles (`Material::Caps`,
//! `shaders/passes/backdrop/caps.wgsl`).

use super::draw::{Bindings, Draw, DrawList, Material, Mesh, Pass, Passes, Resources};
use super::ground::Grid;
use crate::scene::tile_grid;
use isard_rhi::memory::{Buffer, BufferUse, Gpu, Group, Handle, Image};
use std::f32::consts::PI;
use std::rc::Rc;

/// Patches of a cap, around the pole: their outer edge as round as the tiles' it meets (a chord of 1.4°)
const PATCHES: u32 = 16;
/// From Web Mercator's last latitude to the pole (radians), as `caps.wgsl`'s `CAP`
const CAP: f32 = 0.086_374_1;
/// A cap is drawn a little wider than that, under the tiles' edge (drawn after it): no crack between their vertices and
/// the cap's shows the globe's color
const REACH: f32 = 1.01;

/// A raster layer's polar caps in the GPU's memory: the poles' images, how they show, a frame's draws
pub struct PolarCaps {
    /// The tiles' grid, the caps' patches drawn as its instances
    grid: Rc<Grid>,
    /// The north's patches, then the south's
    patches: Buffer,
    /// Their opacity and saturation
    look: Buffer,
    /// The north's image, then the south's: the layers of an array
    images: Image,
    list: DrawList,
}

impl PolarCaps {
    /// The caps showing `images` (an array of two square layers, the north's and the south's), drawn as instances of
    /// `grid`
    pub fn new(gpu: &dyn Gpu, grid: Rc<Grid>, images: Image) -> Self {
        let edge = PI / 2.0 - CAP * REACH;
        let longitude = |i: u32| -PI + 2.0 * PI * i as f32 / PATCHES as f32;
        // Longitude min, latitude max, longitude max, latitude min, as the globe's patches
        let patches: Vec<f32> = [(PI / 2.0, edge), (-edge, -PI / 2.0)]
            .into_iter()
            .flat_map(|(top, bottom)| (0..PATCHES).flat_map(move |i| [longitude(i), top, longitude(i + 1), bottom]))
            .collect();

        Self {
            grid,
            patches: gpu.buffer(BufferUse::Instances, bytemuck::cast_slice(&patches)),
            look: gpu.uniforms(size_of::<[f32; 4]>() as u64),
            images,
            list: DrawList::default(),
        }
    }

    /// The poles' images, to draw them into
    #[must_use]
    pub fn images(&self) -> &Image {
        &self.images
    }

    /// Lists the frame's draws: the poles whose image is there (`ready`: the north, the south), shown at `opacity` and
    /// `saturation`
    pub fn prepare(&mut self, gpu: &dyn Gpu, (opacity, saturation): (f32, f32), ready: [bool; 2]) {
        gpu.write(&self.look, 0, bytemuck::cast_slice(&[opacity, saturation, 0.0, 0.0]));
        self.list.clear(Passes::NONE.with(Pass::Color));
        for (pole, _) in ready.iter().enumerate().filter(|(_, ready)| **ready) {
            self.list.push_instanced(
                Material::Caps,
                (Handle(0), Handle(0)),
                (0, tile_grid::FULL),
                (pole as u32 * PATCHES, (pole as u32 + 1) * PATCHES),
            );
        }
    }

    /// The frame's draws (`prepare`), what they name given by `over`
    #[must_use]
    pub fn list(&self) -> &DrawList {
        &self.list
    }

    /// The caps over the globe whose sphere reads the uniforms `globe`
    #[must_use]
    pub fn over<'a>(&'a self, globe: &'a Buffer) -> CapsOver<'a> {
        CapsOver { caps: self, globe }
    }
}

/// Polar caps and the globe they lie on (`PolarCaps::over`)
pub struct CapsOver<'a> {
    caps: &'a PolarCaps,
    globe: &'a Buffer,
}

impl Resources for CapsOver<'_> {
    fn mesh(&self, _: &Draw) -> Option<Mesh<'_>> {
        Some(Mesh {
            vertices: Some(&self.caps.grid.vertices),
            indices: Some(&self.caps.grid.indices),
            instances: Some(&self.caps.patches),
            more: None,
            short: false,
        })
    }

    fn bindings(&self, _: &Draw) -> Option<Bindings<'_>> {
        Some(Bindings::Caps {
            globe: Group::new(self.globe, &[]),
            caps: Group::new(&self.caps.look, &[Some(self.caps.images.object())]),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_rhi::memory::{ArrayFormat, Numbers};

    #[test]
    fn a_pole_is_drawn_once_its_image_is_there() {
        let gpu = Numbers::default();
        let images = gpu.array(ArrayFormat::Rgba8, 4, 2).unwrap();
        let mut caps = PolarCaps::new(&gpu, Rc::new(Grid::new(&gpu)), images);
        let drawn = |caps: &PolarCaps| {
            let draws = caps.list().draws().iter();

            draws.map(|draw| draw.instances).collect::<Vec<_>>()
        };

        caps.prepare(&gpu, (1.0, 1.0), [false, false]);
        assert_eq!(drawn(&caps), []);
        // The south alone, then both, the north's patches first
        caps.prepare(&gpu, (1.0, 1.0), [false, true]);
        assert_eq!(drawn(&caps), [(16, 32)]);
        caps.prepare(&gpu, (1.0, 1.0), [true, true]);
        assert_eq!(drawn(&caps), [(0, 16), (16, 32)]);
    }
}
