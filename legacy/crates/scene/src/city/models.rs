//! A model layer without a GPU: a glTF / GLB mesh (`isard_graphic_engine::renderer::meshes::UploadedMesh`, once loaded) drawn at many positions, a draw per
//! primitive and part. The instances are written once (until they or the relief under them change): each one's
//! Mercator offset from the layer's origin, its altitude and its model matrix (`isard_core::city::models`); the vertex
//! shader puts each in its east-north-up frame where the view shows it (`models.wgsl`), so a moving view costs the CPU
//! nothing per instance. After all of them in the buffer, those the camera can show, then those the camera or the sun
//! can (`visible`): the frame draws the first, a scene's depth the second, the picking pass all (their index the
//! instance's). The glow at night and the picking go with the frame's passes (`Material::Models`' parts).
//!
//! A raster layer draped on it (`drape`) colors the faces looking up, or every face: read through the overlay's page
//! table over the instances' footprint (`Overlay::prepare_draped`).

use crate::frame::Frame;
use crate::overlay::{DRAPE_MARGIN, DrapeStyle, Overlay};
use glam::{DVec2, DVec3};
use isard_core::city::models::paths::Path;
use isard_core::city::models::{INSTANCE_FLOATS, Instance, footprint, instance_data, origin_of, visible};
use isard_graphic_engine::formats::gltf::animation::{MAX_JOINTS, Rig};
use isard_graphic_engine::renderer::draw::{
    Bindings, Draw, DrawList, Material, Mesh as DrawMesh, Pass, Passes, Resources,
};
use isard_graphic_engine::renderer::material::{ModelPart, ModelVertices};
use isard_graphic_engine::renderer::meshes::{UploadedMesh, UploadedPrimitive};
use isard_graphic_engine::scene::rig;
use isard_map::camera::View;
use isard_rhi::memory::{Buffer, BufferUse, Gpu};
use isard_rhi::memory::{Group, Handle};
use std::collections::{HashMap, HashSet};

/// Bytes between the slots of the primitives' uniforms (WebGPU's offset alignment)
pub const SLOT: u32 = isard_rhi::memory::UNIFORM_SLOT;
/// Bytes of an instance in the buffer
const INSTANCE_BYTES: u64 = (INSTANCE_FLOATS * 4) as u64;
/// Bytes of the palette (`models.wgsl`'s `palette`: three rows of four floats an entry)
pub const PALETTE: usize = MAX_JOINTS * 48;

/// A primitive's uniforms (`models.wgsl`'s `Primitive`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct PrimitiveUniforms {
    color: [f32; 4],
    highlight: [f32; 4],
    pick: [f32; 4],
    glow: [f32; 4],
}

const _: () = assert!(size_of::<PrimitiveUniforms>() <= SLOT as usize);

/// What the instances' buffer was written for: the instances (their version), the relief under them (its altitudes'
/// generation and exaggeration) and the mesh's anchor
type DataKey = [u64; 6];

/// The instances a view can show, written after all of them: the view they were picked for (and the sun's, for those
/// of a scene's depth), the data they were picked from, where they are in the buffer and how many
struct Seen {
    views: [Option<glam::DMat4>; 2],
    key: Option<DataKey>,
    first: u32,
    count: u32,
}

/// Altitudes by position (longitude, latitude bits), metres before exaggeration (None: no relief there)
type KnownAltitudes = HashMap<[u64; 2], Option<f64>>;

/// A model layer: its mesh once loaded, drawn at every instance
pub struct ModelLayer {
    /// Where the model stands
    pub instances: Vec<Instance>,
    /// Altitudes above the relief (else above the ellipsoid)
    pub ground: bool,
    /// The glow at night: the part of the model it lights, metres from its foot up, and its light (none: no glow)
    pub glow: Option<(f32, [f32; 3])>,
    /// The feature highlighted and its color
    pub highlight: Option<(f32, [f32; 3])>,
    /// The raster layer draped on its faces
    pub drape: Option<DrapeStyle>,
    /// The clip played and its time (seconds; none: at rest)
    pub animation: Option<(String, f64)>,
    /// The instances moving along paths: their index, their path and their heading from it (the instance's own,
    /// added to the path's bearing)
    paths: Vec<(usize, Path, f64)>,
    mesh: Option<UploadedMesh>,
    /// The model's animations, their palette (its joints' rows; never read without a rig), the clip and time it was
    /// posed at
    rig: Option<Rig>,
    palette: Buffer,
    posed: Option<(Option<usize>, u64)>,
    /// How far the model's vertices reach from its foot (metres at scale 1): the instances' footprint
    reach: f64,
    overlay: Overlay,
    /// All the instances, then those the camera can show, then those the camera or the sun can: their buffer and the
    /// bytes it holds
    buffer: Option<(Buffer, u64)>,
    data: Vec<f32>,
    seen: [Option<Seen>; 2],
    origin: DVec2,
    /// The instances' footprint (Mercator, `reach` around each)
    extent: (DVec2, DVec2),
    uploaded: Option<DataKey>,
    /// Bumped when the instances change
    version: u64,
    /// The relief's altitude under each instance (metres, before exaggeration), read again when the relief loads more
    /// or the instances change; those looked up so far by position, for the relief's generation they were read at
    heights: Option<(u64, Vec<Option<f64>>)>,
    known: (u64, KnownAltitudes),
    /// The primitives' uniforms, a slot each
    uniforms: Option<(Buffer, usize)>,
    list: DrawList,
}

impl ModelLayer {
    /// A layer of `instances` (above the relief if `ground`), its mesh to come (`set_mesh`), in `gpu`'s memory
    pub fn new(gpu: &dyn Gpu, (instances, ground): (Vec<Instance>, bool)) -> Self {
        Self {
            instances,
            ground,
            glow: None,
            highlight: None,
            drape: None,
            animation: None,
            paths: Vec::new(),
            mesh: None,
            rig: None,
            palette: gpu.uniforms(PALETTE as u64),
            posed: None,
            reach: 0.0,
            overlay: Overlay::new(gpu),
            buffer: None,
            data: Vec::new(),
            seen: [None, None],
            origin: DVec2::splat(0.5),
            extent: (DVec2::splat(0.5), DVec2::splat(0.5)),
            uploaded: None,
            version: 0,
            heights: None,
            known: (0, HashMap::new()),
            uniforms: None,
            list: DrawList::default(),
        }
    }

    /// Its mesh, loaded (`reach`: how far its vertices reach from its foot), and its animations
    pub fn set_mesh(&mut self, mesh: UploadedMesh, rig: Option<Rig>, reach: f64) {
        self.mesh = Some(mesh);
        self.rig = rig;
        self.reach = reach;
        self.posed = None;
        self.uploaded = None;
    }

    /// Whether its mesh has arrived
    #[must_use]
    pub const fn ready(&self) -> bool {
        self.mesh.is_some()
    }

    /// The instances placed anew (above the relief if `ground`), none on a path
    pub fn set_instances(&mut self, instances: Vec<Instance>, ground: bool) {
        self.instances = instances;
        self.ground = ground;
        self.paths.clear();
        self.version += 1;
        // The relief under them looked up again (the positions seen so far kept, `known`)
        self.heights = None;
    }

    /// The instances moving along paths (`indices` into the instances, their paths and headings)
    pub fn set_paths(&mut self, paths: Vec<(usize, Path, f64)>) {
        self.paths = paths;
    }

    /// The instances on paths placed where they stand at `time` (ms); whether one moved
    pub fn place_at(&mut self, time: f64) -> bool {
        let mut moved = false;

        for (i, path, heading) in &self.paths {
            let (Some(place), Some(instance)) = (path.at(time), self.instances.get_mut(*i)) else {
                continue;
            };
            let next = Instance {
                lon: place.lon,
                lat: place.lat,
                altitude: place.altitude,
                heading: place.heading + heading,
                ..*instance
            };

            moved |= next != *instance;
            *instance = next;
        }
        if moved {
            self.version += 1;
            self.heights = None;
        }

        moved
    }

    /// The clips of its animations
    #[must_use]
    pub fn clips(&self) -> Vec<String> {
        self.rig
            .as_ref()
            .map(|rig| rig.clips().map(str::to_owned).collect())
            .unwrap_or_default()
    }

    /// Lists this frame's draws (each primitive at the instances the camera can show, lit at night, picked, in a
    /// scene's depth) and writes what they read: the instances, the palette posed, the primitives' uniforms; whether it
    /// draws
    pub fn prepare(&mut self, frame: &Frame) -> bool {
        self.list.clear(Passes::NONE);

        let Some(anchor) = self.mesh.as_ref().map(|m| m.anchor) else {
            return false;
        };

        if self.instances.is_empty() {
            return false;
        }
        self.write_instances(frame, anchor);
        self.write_seen(frame);
        self.pose(frame.gpu);

        let drape = frame.drape.zip(self.drape);
        // The relief under the instances is read on the CPU: a table only for the drape
        let extent = if drape.is_some() {
            self.extent
        } else {
            (self.origin, self.origin)
        };

        self.overlay.prepare_draped(frame, self.origin, extent, drape);
        self.write_uniforms(frame);
        self.list_draws();

        true
    }

    /// This frame's draws (`prepare`)
    #[must_use]
    pub fn list(&self) -> &DrawList {
        &self.list
    }

    /// The palette posed at the clip and time played (at rest without), and the vertices of the primitives with
    /// morph targets blended at their weights then, only when they changed
    fn pose(&mut self, gpu: &dyn Gpu) {
        let Some(rig) = &self.rig else {
            return;
        };
        let (clip, seconds) = self
            .animation
            .as_ref()
            .map_or((None, 0.0), |(name, seconds)| (rig.clip(name), *seconds));
        let key = (clip, seconds.to_bits());

        if self.posed == Some(key) {
            return;
        }

        let mut rows = Vec::with_capacity(rig.joints());

        rig::pose(rig, clip, seconds, &mut rows);
        gpu.write(&self.palette, 0, bytemuck::cast_slice(&rows));
        self.posed = Some(key);
        if rig.morphs() > 0
            && let Some(mesh) = &mut self.mesh
        {
            let (mut weights, mut vertices) = (Vec::new(), Vec::new());

            rig::weights(rig, clip, seconds, &mut weights);
            for primitive in &mut mesh.primitives {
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
    }

    /// The relief's altitude under each instance, looked up again when the relief loaded more: of the positions seen at
    /// this generation, those still there kept
    fn ground_heights(&mut self, source: &dyn isard_core::draw::overlay::TilePool) {
        let generation = source.generation();

        if self.heights.as_ref().is_some_and(|(g, _)| *g == generation) {
            return;
        }
        if self.known.0 != generation {
            self.known = (generation, HashMap::new());
        }

        let known = &mut self.known.1;
        let under: Vec<Option<f64>> = self
            .instances
            .iter()
            .map(|instance| {
                *known
                    .entry([instance.lon.to_bits(), instance.lat.to_bits()])
                    .or_insert_with(|| source.altitude(isard_geodesy::crs::mercator(instance.lon, instance.lat)))
            })
            .collect();

        // Bounded: past twice the instances, the positions no longer there are let go
        if known.len() > 2 * self.instances.len() + 1024 {
            let here: HashSet<[u64; 2]> = self
                .instances
                .iter()
                .map(|instance| [instance.lon.to_bits(), instance.lat.to_bits()])
                .collect();

            known.retain(|position, _| here.contains(position));
        }
        self.heights = Some((generation, under));
    }

    /// The instances written for this frame, again when they, the relief under them or the mesh's anchor changed
    fn write_instances(&mut self, frame: &Frame, anchor: DVec3) {
        let relief = frame.relief.filter(|_| self.ground);

        if let Some((source, _)) = relief {
            self.ground_heights(source);
        }

        let key = [
            self.version,
            self.heights.as_ref().map_or(0, |(g, _)| *g),
            relief.map_or(0, |(_, e)| u64::from(e.to_bits())),
            anchor.x.to_bits(),
            anchor.y.to_bits(),
            anchor.z.to_bits(),
        ];

        if self.uploaded == Some(key) {
            return;
        }

        let heights = &self.heights;
        let ground = |i: usize| {
            let (_, exaggeration) = relief?;
            let (_, under) = heights.as_ref()?;

            under.get(i).copied().flatten().map(|h| h * f64::from(exaggeration))
        };
        let origin = origin_of(&self.instances);
        let data = instance_data(&self.instances, anchor, origin, ground);
        let bytes: &[u8] = bytemuck::cast_slice(&data);
        // All of them, and room for those the camera, and the camera or the sun, can show
        let size = 3 * bytes.len() as u64;

        if self.buffer.as_ref().is_none_or(|(_, held)| *held < size) {
            let held = size.next_power_of_two().max(256);

            self.buffer = Some((gpu_instances(frame.gpu, held), held));
        }
        if let Some((buffer, _)) = &self.buffer {
            frame.gpu.write(buffer, 0, bytes);
        }
        self.data = data;
        self.origin = origin;
        self.uploaded = Some(key);

        let (min, max) = footprint(&self.instances, self.reach, frame.camera.body.circumference());
        let pad = DVec2::splat(DRAPE_MARGIN);

        self.extent = (min - pad, max + pad);
    }

    /// The instances the camera can show (`seen[0]`), and those the camera or the sun can (`seen[1]`), picked again
    /// when the instances or the views changed, written after all of them (from the instances' count on, from twice
    /// it); none written when every one is seen (all of them drawn)
    fn write_seen(&mut self, frame: &Frame) {
        let Some((buffer, _)) = &self.buffer else {
            return;
        };
        let count = self.instances.len();
        // Half the height of each target, device pixels: the canvas's, the sun's shadow map's
        let halves = [
            frame.camera.height * frame.pixel_ratio / 2.0,
            f64::from(isard_graphic_engine::shaders::SHADOW_MAP) / 2.0,
        ];
        let data = &self.data;
        let altitude = |i: usize| data.get(i * INSTANCE_FLOATS + 2).map_or(0.0, |&a| f64::from(a));
        let shown = |view: &View, half: f64| visible(&self.instances, &altitude, self.reach, (view, half));
        let views = [Some(frame.view.view_proj), frame.sun.map(|s| s.view_proj)];

        for slot in 0..2 {
            let wanted = [views[0], if slot == 1 { views[1] } else { None }];

            if self.seen[slot]
                .as_ref()
                .is_some_and(|s| s.views == wanted && s.key == self.uploaded)
            {
                continue;
            }

            let mut indices = shown(frame.view, halves[0]);

            if slot == 1
                && let Some(sun) = frame.sun
            {
                indices.extend(shown(sun, halves[1]));
                indices.sort_unstable();
                indices.dedup();
            }

            let first = if indices.len() == count {
                0
            } else {
                let mut compact = Vec::with_capacity(indices.len() * INSTANCE_FLOATS);

                for &i in &indices {
                    let at = i as usize * INSTANCE_FLOATS;

                    compact.extend_from_slice(data.get(at..at + INSTANCE_FLOATS).unwrap_or_default());
                }

                let first = (count * (slot + 1)) as u32;

                if !compact.is_empty() {
                    frame.gpu.write(
                        buffer,
                        u64::from(first) * INSTANCE_BYTES,
                        bytemuck::cast_slice(&compact),
                    );
                }

                first
            };

            self.seen[slot] = Some(Seen {
                views: wanted,
                key: self.uploaded,
                first,
                count: indices.len() as u32,
            });
        }
    }

    /// The primitives' uniforms written (their base colors, the feature highlighted, the glow), their buffer made with
    /// room for them
    fn write_uniforms(&mut self, frame: &Frame) {
        let Some(mesh) = &self.mesh else {
            return;
        };
        let primitives = mesh.primitives.len().max(1);

        if self.uniforms.as_ref().is_none_or(|(_, held)| *held < primitives) {
            self.uniforms = Some((frame.gpu.uniforms(u64::from(SLOT) * primitives as u64), primitives));
        }

        let Some((buffer, _)) = &self.uniforms else {
            return;
        };
        let (feature, [r, g, b]) = self.highlight.unwrap_or((-1.0, [0.0; 3]));
        let (from, glow) = self.glow.unwrap_or((f32::INFINITY, [0.0; 3]));
        let mut bytes = vec![0u8; mesh.primitives.len() * SLOT as usize];

        for (k, primitive) in mesh.primitives.iter().enumerate() {
            let uniforms = PrimitiveUniforms {
                color: primitive.color,
                highlight: [feature, r, g, b],
                pick: [if mesh.feature_count > 0 { 1.0 } else { 0.0 }, frame.night, 0.0, 0.0],
                glow: [glow[0], glow[1], glow[2], from],
            };
            let offset = k * SLOT as usize;

            bytes[offset..offset + size_of::<PrimitiveUniforms>()].copy_from_slice(bytemuck::bytes_of(&uniforms));
        }
        frame.gpu.write(buffer, 0, &bytes);
    }

    /// Each primitive's draws, the opaque ones then the glass (their color's alpha under 1, blended over what is behind
    /// them): at the instances the camera can show in the frame (and lit at night with a glow), all of them picked,
    /// those the camera or the sun can show in a scene's depth (the glass casting no shadow)
    fn list_draws(&mut self) {
        let Some(mesh) = &self.mesh else {
            return;
        };
        let all = (0, self.instances.len() as u32);
        let range = |seen: &Option<Seen>| {
            seen.as_ref()
                .filter(|s| s.key == self.uploaded)
                .map_or(all, |s| (s.first, s.first + s.count))
        };
        let (seen, either) = (range(&self.seen[0]), range(&self.seen[1]));
        let glass = |p: &UploadedPrimitive| p.color[3] < 1.0;
        let opaque = mesh.primitives.iter().enumerate().filter(|(_, p)| !glass(p));
        let translucent = mesh.primitives.iter().enumerate().filter(|(_, p)| glass(p));
        let mut passes = Passes::NONE
            .with(isard_graphic_engine::renderer::draw::Pass::Color)
            .with(isard_graphic_engine::renderer::draw::Pass::Pick);

        passes = passes.with(isard_graphic_engine::renderer::draw::Pass::Depth);
        if self.glow.is_some() {
            passes = passes.with(isard_graphic_engine::renderer::draw::Pass::Lights);
        }
        self.list.clear(passes);
        for (k, primitive) in opaque.chain(translucent) {
            // An empty primitive (a buffer of no bytes cannot be bound) is left out
            if primitive.count == 0 {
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

            self.list
                .push_instanced(material(ModelPart::Seen), handles, indices, seen);
            if self.glow.is_some() {
                self.list
                    .push_instanced(material(ModelPart::Lit), handles, indices, seen);
            }
            self.list
                .push_instanced(material(ModelPart::All), handles, indices, all);
            if !glass(primitive) {
                self.list
                    .push_instanced(material(ModelPart::Shadow), handles, indices, either);
            }
        }
    }
}

impl isard_map::map::layers::Layer for ModelLayer {
    fn drape(&self) -> Option<u32> {
        self.drape.map(|d| d.raster)
    }

    fn pickable(&self) -> bool {
        self.list().passes.has(Pass::Pick)
    }
}

/// A model's instances' buffer of `bytes`, written each time they change
fn gpu_instances(gpu: &dyn Gpu, bytes: u64) -> Buffer {
    gpu.buffer(BufferUse::Instances, &vec![0; bytes as usize])
}

/// The farthest a model's vertices reach from its foot, metres at scale 1 (positions about `anchor`): its instances'
/// footprint
#[must_use]
pub fn reach(anchor: DVec3, positions: impl Iterator<Item = [f32; 3]>) -> f64 {
    positions
        .map(|[x, y, z]| (anchor + DVec3::new(f64::from(x), f64::from(y), f64::from(z))).length())
        .filter(|d| d.is_finite())
        .fold(0.0, f64::max)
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

/// Its draws: a primitive (`Draw::mesh`) at the instances, its slot of uniforms, the palette, its image
impl Resources for ModelLayer {
    fn mesh(&self, draw: &Draw) -> Option<DrawMesh<'_>> {
        let primitive = self.mesh.as_ref()?.primitives.get(draw.mesh.0 as usize)?;
        let (buffer, _) = self.buffer.as_ref()?;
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

    fn bindings(&self, draw: &Draw) -> Option<Bindings<'_>> {
        let mesh = self.mesh.as_ref()?;
        let primitive = mesh.primitives.get(draw.bindings.0 as usize)?;
        let (uniforms, _) = self.uniforms.as_ref()?;
        let image = primitive
            .texture
            .and_then(|t| mesh.textures.get(t))
            .map(isard_rhi::memory::Image::object);

        Some(Bindings::Models {
            overlay: self.overlay.bindings(),
            primitive: Group::new(uniforms, &[None, Some(self.palette.object())]).at(draw.bindings.0 * SLOT),
            image: Group::tables(&[image]),
        })
    }
}
