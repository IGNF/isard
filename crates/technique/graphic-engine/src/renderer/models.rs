//! A model drawn at many instances, on the GPU: its mesh (`meshes::UploadedMesh`), the buffer of its instances and how
//! an instance is packed in it (`pack_instance`), its palette posed from its animations, its primitives' uniforms and
//! its draw list. What the instances are, where they stand and which ones a view shows is the model layer's
//! (`isard_layers::city::models`), which hands over where each one is placed, in the order it cut them into blocks of
//! neighbours, and the runs of that order a view shows; this module only packs and writes them and lists the draws, a
//! draw per primitive, part and run.
//!
//! The buffer holds the instances once, written when they change and never for a view: the frame and the picking draw
//! the runs the camera can show, a scene's depth those the camera or the sun can. The glow at night and the picking go
//! with the frame's passes (`Material::Models`' parts).

use crate::formats::gltf::animation::{MAX_JOINTS, Rig};
use crate::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh as DrawMesh, Pass, Passes};
use crate::renderer::material::{MODEL_INSTANCE_BYTES, ModelPart, ModelVertices};
use crate::renderer::meshes::{UploadedMesh, UploadedPrimitive};
use crate::scene::{rig, split};
use glam::{DMat4, DVec2};
use isard_rhi::memory::{Buffer, BufferUse, Gpu, Group, Handle};

/// Bytes between the slots of the primitives' uniforms (WebGPU's offset alignment)
const SLOT: u32 = isard_rhi::memory::UNIFORM_SLOT;
/// Bytes of the palette (`models.wgsl`'s `palette`: three rows of four floats an entry)
const PALETTE: usize = MAX_JOINTS * 48;

/// Floats per instance in the buffer
pub const INSTANCE_FLOATS: usize = MODEL_INSTANCE_BYTES as usize / 4;

/// Where an instance is placed, as the vertex shader reads it
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InstancePlace {
    /// Its index among the layer's instances, which the picking gives back (exact in a float up to the 24 bits of a
    /// picked handle)
    pub index: u32,
    /// Its Mercator offset from the layer's origin
    pub offset: DVec2,
    /// Metres, the relief under it included
    pub altitude: f64,
    /// Model coordinates to its east-north-up frame in metres
    pub matrix: DMat4,
    /// Its latitude, radians (the frame's turn on the globe)
    pub lat: f64,
    /// Its longitude, radians
    pub lon: f64,
}

/// Appends an instance's `INSTANCE_FLOATS` floats to `out`: its offset (in two parts, `scene::split`) and altitude,
/// its matrix's three columns then its translation, its latitude's and longitude's cosine and sine, its index
pub fn pack_instance(out: &mut Vec<f32>, place: &InstancePlace) {
    let ((x, x_lo), (y, y_lo)) = (split(place.offset.x), split(place.offset.y));
    let m = place.matrix;
    let (sin_lat, cos_lat) = place.lat.sin_cos();
    let (sin_lon, cos_lon) = place.lon.sin_cos();

    out.extend([x, y, place.altitude as f32]);
    for column in [m.x_axis, m.y_axis, m.z_axis, m.w_axis] {
        out.extend([column.x as f32, column.y as f32, column.z as f32]);
    }
    out.extend([x_lo, y_lo]);
    out.extend([cos_lat, sin_lat, cos_lon, sin_lon].map(|t| t as f32));
    out.push(place.index as f32);
}

/// A primitive's uniforms (`models.wgsl`'s `Primitive`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PrimitiveUniforms {
    color: [f32; 4],
    highlight: [f32; 4],
    pick: [f32; 4],
    glow: [f32; 4],
}

const _: () = assert!(size_of::<PrimitiveUniforms>() <= SLOT as usize);

/// How the primitives are lit and marked
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ModelLook {
    /// The glow at night: metres from the foot up, color as the screen shows it (sRGB)
    pub glow: Option<(f32, [f32; 3])>,
    /// The feature highlighted: its number, color as the screen shows it (sRGB)
    pub highlight: Option<(f32, [f32; 3])>,
    /// 0 by day, 1 at night
    pub night: f32,
}

/// Which instances each draw reads, as runs (first, end) of the buffer: those the camera shows (the frame's colors,
/// the picking), those the camera or the sun shows (a scene's depth)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstanceRuns<'a> {
    /// Those the camera shows
    pub seen: &'a [(u32, u32)],
    /// Those the camera or the sun shows
    pub either: &'a [(u32, u32)],
}

/// A model on the GPU, drawn at its instances
pub struct DrawnModel {
    mesh: UploadedMesh,
    /// The model's animations, their palette (its joints' rows; never read without a rig), the clip and time it was
    /// posed at
    rig: Option<Rig>,
    palette: Buffer,
    posed: Option<(Option<usize>, u64)>,
    /// The instances' buffer and the bytes it holds
    instances: Option<(Buffer, u64)>,
    /// The primitives' uniforms, a slot each, and how many slots the buffer holds
    uniforms: Option<(Buffer, usize)>,
    list: DrawList,
}

impl DrawnModel {
    /// Its mesh, uploaded, and its animations, in `gpu`'s memory
    pub fn new(gpu: &dyn Gpu, mesh: UploadedMesh, rig: Option<Rig>) -> Self {
        Self {
            mesh,
            rig,
            palette: gpu.uniforms(PALETTE as u64),
            posed: None,
            instances: None,
            uniforms: None,
            list: DrawList::default(),
        }
    }

    /// Its mesh on the GPU
    #[must_use]
    pub const fn mesh(&self) -> &UploadedMesh {
        &self.mesh
    }

    /// More primitives of its model, with their textures, about the same anchor (an IFC model's storey after those
    /// below it)
    pub fn append(&mut self, mesh: UploadedMesh) {
        debug_assert_eq!(mesh.anchor, self.mesh.anchor, "primitives added about another anchor");
        let textures = self.mesh.textures.len();

        self.mesh
            .primitives
            .extend(mesh.primitives.into_iter().map(|primitive| UploadedPrimitive {
                texture: primitive.texture.map(|t| t + textures),
                ..primitive
            }));
        self.mesh.textures.extend(mesh.textures);
        self.mesh.points.extend(mesh.points);
        self.mesh.feature_count = self.mesh.feature_count.max(mesh.feature_count);
        self.mesh.bytes += mesh.bytes;
    }

    /// The clips of its animations
    #[must_use]
    pub fn clips(&self) -> Vec<String> {
        self.rig
            .as_ref()
            .map(|rig| rig.clips().map(str::to_owned).collect())
            .unwrap_or_default()
    }

    /// The instances' floats written, their buffer made with room for them
    pub fn write_instances(&mut self, gpu: &dyn Gpu, floats: &[f32]) {
        let bytes: &[u8] = bytemuck::cast_slice(floats);
        let size = bytes.len() as u64;

        if self.instances.as_ref().is_none_or(|(_, held)| *held < size) {
            let held = size.next_power_of_two().max(256);

            self.instances = Some((gpu.buffer(BufferUse::Instances, &vec![0; held as usize]), held));
        }
        if let Some((buffer, _)) = &self.instances {
            gpu.write(buffer, 0, bytes);
        }
    }

    /// The palette posed at clip `clip` (by its name, empty: the first) and `seconds` of it, at rest without; and the
    /// vertices of the primitives with morph targets blended at their weights then, only when they changed
    pub fn pose(&mut self, gpu: &dyn Gpu, animation: Option<(&str, f64)>) {
        let Some(rig) = &self.rig else {
            return;
        };
        let (clip, seconds) = animation.map_or((None, 0.0), |(name, seconds)| (rig.clip(name), seconds));
        let key = (clip, seconds.to_bits());

        if self.posed == Some(key) {
            return;
        }

        let mut rows = Vec::with_capacity(rig.joints());

        rig::pose(rig, clip, seconds, &mut rows);
        gpu.write(&self.palette, 0, bytemuck::cast_slice(&rows));
        self.posed = Some(key);
        if rig.morphs() == 0 {
            return;
        }

        let (mut weights, mut vertices) = (Vec::new(), Vec::new());

        rig::weights(rig, clip, seconds, &mut weights);
        for primitive in &mut self.mesh.primitives {
            let Some(morph) = primitive.morph.as_mut() else {
                continue;
            };
            let Some(at) = weights.get(morph.set).filter(|w| **w != morph.blended) else {
                continue;
            };

            rig::blend(&morph.rest, &morph.offsets, at, &mut vertices);
            gpu.write(&primitive.vertices, 0, bytemuck::cast_slice(&vertices));
            morph.blended.clone_from(at);
        }
    }

    /// The primitives' uniforms written (their base colors, the feature highlighted, the glow), their buffer made with
    /// room for them
    pub fn write_uniforms(&mut self, gpu: &dyn Gpu, look: ModelLook) {
        let primitives = self.mesh.primitives.len().max(1);

        if self.uniforms.as_ref().is_none_or(|(_, held)| *held < primitives) {
            self.uniforms = Some((gpu.uniforms(u64::from(SLOT) * primitives as u64), primitives));
        }

        let Some((buffer, _)) = &self.uniforms else {
            return;
        };
        let (feature, [r, g, b]) = look.highlight.unwrap_or((-1.0, [0.0; 3]));
        let (from, glow) = look.glow.unwrap_or((f32::INFINITY, [0.0; 3]));
        let picked = if self.mesh.feature_count > 0 { 1.0 } else { 0.0 };
        let mut bytes = vec![0u8; self.mesh.primitives.len() * SLOT as usize];

        for (k, primitive) in self.mesh.primitives.iter().enumerate() {
            let uniforms = PrimitiveUniforms {
                color: primitive.color,
                highlight: [feature, r, g, b],
                pick: [picked, look.night, 0.0, 0.0],
                glow: [glow[0], glow[1], glow[2], from],
            };
            let offset = k * SLOT as usize;

            bytes[offset..offset + size_of::<PrimitiveUniforms>()].copy_from_slice(bytemuck::bytes_of(&uniforms));
        }
        gpu.write(buffer, 0, &bytes);
    }

    /// Each primitive's draws, the opaque ones then the glass (their color's alpha under 1, blended over what is behind
    /// them), one per run of instances: those the camera shows in the frame (and lit at night with a glow) and picked,
    /// those the camera or the sun shows in a scene's depth (the glass casting no shadow); a primitive `shown` refuses
    /// (an IFC model's storey hidden) left out
    pub fn list_draws(&mut self, runs: InstanceRuns, glow: bool, shown: impl Fn(usize) -> bool) {
        let glass = |p: &UploadedPrimitive| p.color[3] < 1.0;
        let opaque = self.mesh.primitives.iter().enumerate().filter(|(_, p)| !glass(p));
        let translucent = self.mesh.primitives.iter().enumerate().filter(|(_, p)| glass(p));
        let mut passes = Passes::NONE.with(Pass::Color).with(Pass::Pick).with(Pass::Depth);

        if glow {
            passes = passes.with(Pass::Lights);
        }
        self.list.clear(passes);
        for (k, primitive) in opaque.chain(translucent) {
            // An empty primitive (a buffer of no bytes cannot be bound) is left out
            if primitive.count == 0 || !shown(k) {
                continue;
            }

            let handles = (Handle(k as u32), Handle(k as u32));
            let indices = (0, primitive.count);
            // Only the frame's colors read the image and blend the glass: the other parts one material each
            let material = |part| Material::Models {
                vertices: vertices_of(primitive, self.rig.is_some()),
                textured: part == ModelPart::Seen && primitive.texture.is_some(),
                glass: part == ModelPart::Seen && glass(primitive),
                part,
            };
            // Each part, the instances it is drawn at, and whether this primitive has it
            let parts = [
                (ModelPart::Seen, runs.seen, true),
                (ModelPart::Lit, runs.seen, glow),
                (ModelPart::Picked, runs.seen, true),
                (ModelPart::Shadow, runs.either, !glass(primitive)),
            ];

            for (part, runs, drawn) in parts {
                for &run in runs.iter().filter(|_| drawn) {
                    self.list.push_instanced(material(part), handles, indices, run);
                }
            }
        }
    }

    /// No draw this frame (no instance)
    pub fn clear_draws(&mut self) {
        self.list.clear(Passes::NONE);
    }

    /// This frame's draws (`list_draws`)
    #[must_use]
    pub const fn list(&self) -> &DrawList {
        &self.list
    }

    /// A draw's buffers: its primitive (`Draw::mesh`) at the instances
    #[must_use]
    pub fn draw_mesh(&self, draw: &Draw) -> Option<DrawMesh<'_>> {
        let primitive = self.mesh.primitives.get(draw.mesh.0 as usize)?;
        let (buffer, _) = self.instances.as_ref()?;
        let more = match draw.material {
            Material::Models {
                vertices: ModelVertices::Skinned,
                ..
            } => primitive.skin.as_ref(),
            Material::Models {
                vertices: ModelVertices::Featured,
                ..
            } => primitive.features.as_ref(),
            _ => None,
        };

        Some(DrawMesh {
            vertices: Some(&primitive.vertices),
            indices: Some(&primitive.indices),
            instances: Some(buffer),
            more,
            short: primitive.short,
        })
    }

    /// A draw's bindings: its slot of uniforms, the palette, its image, and the drape's table read over the instances
    /// (`overlay`, the layer's)
    #[must_use]
    pub fn draw_bindings<'a>(&'a self, draw: &Draw, overlay: Group<'a>) -> Option<Bindings<'a>> {
        let primitive = self.mesh.primitives.get(draw.bindings.0 as usize)?;
        let (uniforms, _) = self.uniforms.as_ref()?;
        let image = primitive
            .texture
            .and_then(|t| self.mesh.textures.get(t))
            .map(isard_rhi::memory::Image::object);

        Some(Bindings::Models {
            overlay,
            primitive: Group::new(uniforms, &[None, Some(self.palette.object())]).at(draw.bindings.0 * SLOT),
            image: Group::tables(&[image]).wrapped(primitive.wrap),
        })
    }
}

/// A primitive's vertex buffers: its skin in a model with animations (which holds its feature), else its features if
/// any
fn vertices_of(primitive: &UploadedPrimitive, rigged: bool) -> ModelVertices {
    if rigged && primitive.skin.is_some() {
        ModelVertices::Skinned
    } else if primitive.features.is_some() {
        ModelVertices::Featured
    } else {
        ModelVertices::Plain
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::renderer::meshes::ReadyPrimitive;
    use isard_rhi::memory::{Numbers, Wrap};

    #[test]
    fn a_model_s_image_wraps_as_its_primitive_says() {
        let gpu = Numbers::default();
        let mut mesh = UploadedMesh::new(glam::DVec3::ZERO);
        let texture = mesh.add_texture(gpu.image(&[255; 4], (1, 1), true).unwrap(), 4);
        let wrap = [Wrap::Mirror, Wrap::Repeat];

        mesh.upload(
            &gpu,
            ReadyPrimitive {
                vertices: &[0; 20],
                indices: &[0; 6],
                short: true,
                features: None,
                skin: None,
                texture: Some(texture),
                wrap,
                color: [1.0; 4],
                morph: None,
            },
        );

        let mut model = DrawnModel::new(&gpu, mesh, None);
        let runs = InstanceRuns {
            seen: &[(0, 1)],
            either: &[(0, 1)],
        };

        model.write_uniforms(&gpu, ModelLook::default());
        model.list_draws(runs, false, |_| true);

        let seen = model
            .list()
            .runs()
            .flat_map(|(_, run)| run)
            .find(|draw| matches!(draw.material, Material::Models { textured: true, .. }))
            .expect("the primitive drawn with its image");
        let Some(Bindings::Models { image, .. }) = model.draw_bindings(seen, Group::tables(&[])) else {
            panic!("a model's bindings");
        };

        assert_eq!(image.wrap, wrap);
        assert!(image.objects[0].is_some());
    }

    #[test]
    fn an_instance_is_packed_in_its_strides_floats_with_its_index() {
        let place = InstancePlace {
            index: 7,
            offset: DVec2::new(0.25, -0.5),
            altitude: 12.0,
            matrix: DMat4::from_translation(glam::DVec3::new(1.0, 2.0, 3.0)),
            lat: 0.0,
            lon: 0.0,
        };
        let mut floats = Vec::new();

        pack_instance(&mut floats, &place);

        assert_eq!(floats.len(), INSTANCE_FLOATS);
        assert_eq!(&floats[..3], &[0.25, -0.5, 12.0]);
        assert_eq!(&floats[12..15], &[1.0, 2.0, 3.0]);
        assert_eq!(&floats[17..21], &[1.0, 0.0, 1.0, 0.0]);
        assert_eq!(floats[21], 7.0);
    }
}
