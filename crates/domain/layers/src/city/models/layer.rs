//! A model layer of the map: its instances and how they look (`ModelLayer`: the instances, their paths, the glow, the
//! highlight, the clip played) beside its model on the GPU (`isard_graphic_engine::renderer::models::DrawnModel`, once
//! loaded), the relief under the instances and a raster layer draped on the model's faces (`Overlay`).
//!
//! The instances are written once, until they or the relief under them change: each one's Mercator offset from the
//! layer's origin, its altitude and its model matrix, in blocks of neighbours (`InstanceBlocks`); the vertex shader
//! puts each in its east-north-up frame where the view shows it (`models.wgsl`), so a moving view costs the CPU
//! nothing per instance and writes nothing. The blocks the camera, or the camera or the sun, can show are picked again
//! only when a view changes: the draws read their runs of the buffer.

use crate::Frame;
use crate::city::models::blocks::InstanceBlocks;
use crate::city::models::{ModelLayer, instance_data, reach};
use glam::{DMat4, DVec2};
use isard_graphic_engine::formats::gltf::Mesh;
use isard_graphic_engine::formats::gltf::animation::Rig;
use isard_graphic_engine::renderer::draw::{Bindings, Draw, DrawList, Mesh as DrawMesh, Pass, Resources};
use isard_graphic_engine::renderer::frame::Relief;
use isard_graphic_engine::renderer::graph::Layering;
use isard_graphic_engine::renderer::graph::Listed;
use isard_graphic_engine::renderer::meshes::UploadedMesh;
use isard_graphic_engine::renderer::models::{DrawnModel, InstanceRuns, ModelLook};
use isard_graphic_engine::renderer::overlay::{DRAPE_MARGIN, DrapeStyle, Overlay};
use isard_map::camera::View;
use isard_map::ground::kept::KeptAltitudes;
use isard_map::ground::{AltitudeReference, sea_level};
use isard_map::map::layer::FrameScene;
use isard_rhi::memory::{Gpu, Image};
use std::collections::{HashMap, HashSet};

/// A decoded model put in the GPU's memory with its images (one per `Mesh::images`, `upload_images`'), and how far its
/// vertices reach from its foot: what `HeldModels::set_mesh` and `add_mesh` take
#[must_use]
pub fn upload(gpu: &dyn Gpu, mesh: &Mesh, images: Vec<Option<(Image, usize)>>) -> (UploadedMesh, f64) {
    let positions = mesh
        .primitives
        .iter()
        .flat_map(|p| p.positions.as_chunks::<3>().0.iter().copied());
    let reach = reach(mesh.anchor, positions);
    let uploaded = UploadedMesh::of_primitives(gpu, (mesh.anchor, &mesh.primitives), images, mesh.listed_features);

    (uploaded, reach)
}

/// What the instances' floats were written for: the instances (their version), the relief under them (its altitudes'
/// generation and exaggeration) and the mesh's anchor
type DataKey = [u64; 6];

/// What a view's instances depend on: its matrix (of its local frame, the same for every center at a zoom, pitch and
/// bearing), so also its center and the world's size
type ViewKey = (DMat4, DVec2, f64);

fn view_key(view: &View) -> ViewKey {
    (view.view_proj, view.center, view.world_size)
}

/// Altitudes by position (longitude, latitude bits), metres before exaggeration (None: no relief there)
type KnownAltitudes = HashMap<[u64; 2], Option<f64>>;

/// A model layer: the domain's, its model on the GPU once loaded, its drape
pub struct HeldModels {
    /// The instances and how they are drawn
    pub models: ModelLayer,
    /// The raster layer draped on its faces
    pub drape: Option<DrapeStyle>,
    drawn: Option<DrawnModel>,
    /// How far the model's vertices reach from its foot (metres at scale 1): the instances' footprint and spheres
    reach: f64,
    overlay: Overlay,
    /// What the instances were last written for, their origin and footprint (Mercator)
    written: Option<DataKey>,
    /// The instances' blocks as written, tested by the views when they move (`pick_runs`)
    blocks: InstanceBlocks,
    origin: DVec2,
    extent: (DVec2, DVec2),
    /// The runs of the instances' buffer the camera can show, and those the camera or the sun can; the views (the
    /// camera's, the sun's) they were picked for, none once the blocks are cut again
    seen: Vec<(u32, u32)>,
    either: Vec<(u32, u32)>,
    picked_for: Option<[Option<ViewKey>; 2]>,
    /// Its draws before its model has arrived: none
    nothing: DrawList,
    /// The relief's altitude under each instance (metres, before exaggeration), read again when the relief loads more
    /// or the instances change; those looked up so far by position, for the relief's generation they were read at
    heights: Option<(u64, u64, Vec<Option<f64>>)>,
    known: (u64, KnownAltitudes),
    /// Its clip plays on the frames' time: another frame asked for
    playing: bool,
}

impl HeldModels {
    /// A layer of the domain's `models`, its model to come (`set_mesh`), in `gpu`'s memory
    pub fn new(gpu: &dyn Gpu, models: ModelLayer) -> Self {
        Self {
            models,
            drape: None,
            drawn: None,
            reach: 0.0,
            overlay: Overlay::new(gpu),
            written: None,
            blocks: InstanceBlocks::default(),
            origin: DVec2::splat(0.5),
            extent: (DVec2::splat(0.5), DVec2::splat(0.5)),
            seen: Vec::new(),
            either: Vec::new(),
            picked_for: None,
            nothing: DrawList::default(),
            heights: None,
            known: (0, HashMap::new()),
            playing: false,
        }
    }

    /// Its model, loaded (`reach`: how far its vertices reach from its foot), and its animations
    pub fn set_mesh(&mut self, gpu: &dyn Gpu, mesh: UploadedMesh, rig: Option<Rig>, reach: f64) {
        self.drawn = Some(DrawnModel::new(gpu, mesh, rig));
        self.reach = reach;
        // Its buffer is new: every instance written again
        self.written = None;
    }

    /// More primitives of its model, about the same anchor (an IFC model's storey, arriving after those below it;
    /// `reach`: how far its vertices reach from the model's foot); its model if it has none yet
    pub fn add_mesh(&mut self, gpu: &dyn Gpu, mesh: UploadedMesh, reach: f64) {
        match &mut self.drawn {
            Some(drawn) => drawn.append(mesh),
            None => self.drawn = Some(DrawnModel::new(gpu, mesh, None)),
        }
        self.reach = self.reach.max(reach);
        // Its footprint and blocks may be larger: worked out again with the instances
        self.written = None;
    }

    /// Whether its model has arrived
    #[must_use]
    pub const fn ready(&self) -> bool {
        self.drawn.is_some()
    }

    /// The clips of its model's animations
    #[must_use]
    pub fn clips(&self) -> Vec<String> {
        self.drawn.as_ref().map(DrawnModel::clips).unwrap_or_default()
    }

    /// Lists this frame's draws (each primitive at the instances the camera can show, lit at night, picked, in a
    /// scene's depth) and writes what they read: the instances, the palette posed, the primitives' uniforms; whether it
    /// draws
    pub fn prepare(&mut self, frame: &Frame) -> bool {
        self.playing = self.models.advance(frame.now);

        let Some(anchor) = self.drawn.as_ref().map(|d| d.mesh().anchor) else {
            return false;
        };

        if self.models.instances().is_empty() {
            if let Some(drawn) = &mut self.drawn {
                drawn.clear_draws();
            }

            return false;
        }

        self.write_instances(frame, anchor);
        self.pick_runs(frame);

        let drape = frame.drape.zip(self.drape);
        // The relief under the instances is read on the CPU: a table only for the drape
        let extent = if drape.is_some() {
            self.extent
        } else {
            (self.origin, self.origin)
        };

        self.overlay.prepare_draped(frame, self.origin, extent, drape);

        let Some(drawn) = &mut self.drawn else {
            return false;
        };
        let look = ModelLook {
            glow: self.models.glow.map(|g| (g.from, g.color)),
            highlight: self.models.highlight.map(|h| (h.feature, h.color)),
            night: frame.night,
        };

        drawn.pose(frame.gpu, self.models.pose());
        drawn.write_uniforms(frame.gpu, look);
        drawn.list_draws(
            InstanceRuns {
                seen: &self.seen,
                either: &self.either,
            },
            look.glow.is_some(),
            |k| self.models.shows_primitive(k),
        );

        true
    }

    /// Whether its clip plays on the frames' time (`ModelLayer::advance`), and so asks for another frame
    #[must_use]
    pub const fn playing(&self) -> bool {
        self.playing
    }

    /// This frame's draws (`prepare`)
    #[must_use]
    pub fn list(&self) -> &DrawList {
        self.drawn.as_ref().map_or(&self.nothing, DrawnModel::list)
    }

    /// The relief's altitude under each instance, looked up again when the relief loaded more or the instances
    /// changed: of the positions seen at this generation, those still there kept
    fn ground_heights(&mut self, relief: Relief<KeptAltitudes>) {
        let generation = relief.pages.pool.generation();
        let version = self.models.version();

        if self
            .heights
            .as_ref()
            .is_some_and(|(g, v, _)| *g == generation && *v == version)
        {
            return;
        }
        if self.known.0 != generation {
            self.known = (generation, HashMap::new());
        }

        let instances = self.models.instances();
        let known = &mut self.known.1;
        let under: Vec<Option<f64>> = instances
            .iter()
            .map(|instance| {
                *known
                    .entry([instance.lon.to_bits(), instance.lat.to_bits()])
                    .or_insert_with(|| {
                        relief
                            .altitudes
                            .altitude(isard_geodesy::crs::mercator(instance.lon, instance.lat))
                    })
            })
            .collect();

        // Bounded: past twice the instances, the positions no longer there are let go
        if known.len() > 2 * instances.len() + 1024 {
            let here: HashSet<[u64; 2]> = instances
                .iter()
                .map(|instance| [instance.lon.to_bits(), instance.lat.to_bits()])
                .collect();

            known.retain(|position, _| here.contains(position));
        }
        self.heights = Some((generation, version, under));
    }

    /// The instances cut into blocks and their floats written for this frame, again when they, what their altitudes are
    /// counted from (the relief under them, the sea level it draws) or the mesh's anchor changed
    fn write_instances(&mut self, frame: &Frame, anchor: glam::DVec3) {
        let reference = self.models.reference();
        let relief = frame.relief.filter(|_| reference != AltitudeReference::Ellipsoid);

        if let Some(relief) = relief.filter(|_| reference == AltitudeReference::Ground) {
            self.ground_heights(relief);
        }

        let key = [
            self.models.version(),
            self.heights.as_ref().map_or(0, |(g, _, _)| *g),
            relief.map_or(0, |relief| {
                u64::from(relief.exaggeration.to_bits()) << 1 | u64::from(relief.raised_by_geoid)
            }),
            anchor.x.to_bits(),
            anchor.y.to_bits(),
            anchor.z.to_bits(),
        ];

        if self.written == Some(key) {
            return;
        }

        let heights = &self.heights;
        let instances = self.models.instances();
        let foot = |i: usize| {
            let exaggeration = relief?.exaggeration;

            if reference == AltitudeReference::Sea {
                return instances
                    .get(i)
                    .map(|instance| sea_level(relief, instance.lon, instance.lat));
            }

            let (_, _, under) = heights.as_ref()?;

            under.get(i).copied().flatten().map(|h| h * f64::from(exaggeration))
        };
        let blocks = InstanceBlocks::new(
            instances,
            &|i| instances.get(i).map_or(0.0, |instance| instance.altitude) + foot(i).unwrap_or(0.0),
            self.reach,
            frame.view.body.circumference(),
        );
        let origin = blocks.origin();

        if let Some(drawn) = &mut self.drawn {
            drawn.write_instances(
                frame.gpu,
                &instance_data(instances, blocks.order(), anchor, origin, foot),
            );
        }
        self.origin = origin;
        self.written = Some(key);

        let (min, max) = blocks.footprint();
        let pad = DVec2::splat(DRAPE_MARGIN);

        self.extent = (min - pad, max + pad);
        self.blocks = blocks;
        self.picked_for = None;
    }

    /// The runs of the buffer the camera can show (`seen`), and those the camera or the sun can (`either`), picked
    /// again when the blocks were cut again or one of the views changed
    fn pick_runs(&mut self, frame: &Frame) {
        let wanted = [Some(view_key(frame.view)), frame.sun.map(view_key)];

        if self.picked_for == Some(wanted) {
            return;
        }

        // Half the height of each target, device pixels: the canvas's, the sun's shadow map's
        let camera = (frame.view, frame.camera.size.1 * frame.pixel_ratio / 2.0);
        let shadow_map = f64::from(isard_graphic_engine::shaders::SHADOW_MAP) / 2.0;

        self.seen = self.blocks.visible(&[camera]);
        self.either = match frame.sun {
            Some(sun) => self.blocks.visible(&[camera, (sun, shadow_map)]),
            None => self.seen.clone(),
        };
        self.picked_for = Some(wanted);
    }
}

/// Its draws: a primitive at the instances, its slot of uniforms, the palette, its image, the drape's table
impl isard_map::map::layer::Layer for HeldModels {
    // Another frame asked for while its clip plays on the frames' time
    fn update(&mut self, frame: &Frame<'_>, _loading: &isard_map::map::update::FrameLoading<'_>) -> bool {
        Self::prepare(self, frame);

        self.playing()
    }

    /// Its list of the frame (`update`'s), its handles its own
    fn lists<'a>(&'a self, scene: &mut FrameScene<'a>, layering: Layering) {
        scene.layers.push(Listed {
            list: Self::list(self),
            resources: self,
            layering,
        });
    }

    fn solid(&self, _zoom: f64) -> bool {
        self.drawn.is_some() && !self.models.instances().is_empty()
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    fn drape(&self) -> Option<u32> {
        self.drape.map(|d| d.raster)
    }

    fn set_drape(&mut self, drape: Option<DrapeStyle>) {
        self.drape = drape;
    }

    fn pickable(&self) -> bool {
        self.list().passes.has(Pass::Pick)
    }
}

impl Resources for HeldModels {
    fn mesh(&self, draw: &Draw) -> Option<DrawMesh<'_>> {
        self.drawn.as_ref()?.draw_mesh(draw)
    }

    fn bindings(&self, draw: &Draw) -> Option<Bindings<'_>> {
        self.drawn.as_ref()?.draw_bindings(draw, self.overlay.bindings())
    }
}
