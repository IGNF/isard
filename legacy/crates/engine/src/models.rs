//! A model layer as the legacy engine holds it until the map holds its layers (slice 8): the domain's layer
//! (`isard_layers::city::models::ModelLayer`: the instances, their paths, the glow, the highlight, the clip played)
//! beside its model on the GPU (`isard_graphic_engine::renderer::models::DrawnModel`, once loaded), with what is still
//! the legacy scene's: the relief under the instances (read from its tile pool) and a raster layer draped on the
//! model's faces (`Overlay::prepare_draped`, until the draping slice).
//!
//! The instances are written once, until they or the relief under them change: each one's Mercator offset from the
//! layer's origin, its altitude and its model matrix; the vertex shader puts each in its east-north-up frame where the
//! view shows it (`models.wgsl`), so a moving view costs the CPU nothing per instance. Those the camera, or the camera
//! or the sun, can show are picked again only when a view changes.

use glam::{DMat4, DVec2};
use isard_graphic_engine::formats::gltf::animation::Rig;
use isard_graphic_engine::renderer::draw::{Bindings, Draw, DrawList, Mesh as DrawMesh, Pass, Resources};
use isard_graphic_engine::renderer::frame::Relief;
use isard_graphic_engine::renderer::meshes::UploadedMesh;
use isard_graphic_engine::renderer::models::{DrawnModel, INSTANCE_FLOATS, InstanceRanges, ModelLook, Shown};
use isard_graphic_engine::renderer::overlay::{DRAPE_MARGIN, DrapeStyle, Overlay};
use isard_layers::city::models::{InstanceSpheres, instance_data};
use isard_layers::relief::kept::KeptAltitudes;
use isard_map::camera::View;
use isard_rhi::memory::Gpu;
use isard_scene::Frame;
use std::collections::{HashMap, HashSet};

use isard_layers::city::models::ModelLayer;

/// What the instances' floats were written for: the instances (their version), the relief under them (its altitudes'
/// generation and exaggeration) and the mesh's anchor
type DataKey = [u64; 6];

/// The instances a view can show, written after all of them: the views they were picked for (the camera's, and the
/// sun's for those of a scene's depth), the floats they were picked from, where they are in the buffer
#[derive(Clone, Copy)]
struct Seen {
    views: [Option<ViewKey>; 2],
    key: DataKey,
    shown: Shown,
}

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
    /// The instances' floats as last written, what they were written for, their origin and footprint (Mercator)
    floats: Vec<f32>,
    written: Option<DataKey>,
    /// The instances' spheres as written, tested by the views at every frame they move (`write_seen`)
    spheres: InstanceSpheres,
    origin: DVec2,
    extent: (DVec2, DVec2),
    /// Those the camera can show, then those the camera or the sun can
    seen: [Option<Seen>; 2],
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
            floats: Vec::new(),
            written: None,
            spheres: InstanceSpheres::default(),
            origin: DVec2::splat(0.5),
            extent: (DVec2::splat(0.5), DVec2::splat(0.5)),
            seen: [None, None],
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
        // Its buffer is new: every instance written again, and those in view
        self.written = None;
        self.seen = [None, None];
    }

    /// More primitives of its model, about the same anchor (an IFC model's storey, arriving after those below it;
    /// `reach`: how far its vertices reach from the model's foot); its model if it has none yet
    pub fn add_mesh(&mut self, gpu: &dyn Gpu, mesh: UploadedMesh, reach: f64) {
        match &mut self.drawn {
            Some(drawn) => drawn.append(mesh),
            None => self.drawn = Some(DrawnModel::new(gpu, mesh, None)),
        }
        self.reach = self.reach.max(reach);
        // Its footprint and spheres may be larger: every instance written again, and those in view
        self.written = None;
        self.seen = [None, None];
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

        let key = self.write_instances(frame, anchor);
        let ranges = self.write_seen(frame, key);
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
        drawn.list_draws(ranges, look.glow.is_some(), |k| self.models.shows_primitive(k));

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

    /// The instances' floats written for this frame, again when they, the relief under them or the mesh's anchor
    /// changed; what they were written for
    fn write_instances(&mut self, frame: &Frame, anchor: glam::DVec3) -> DataKey {
        let relief = frame.relief.filter(|_| self.models.ground());

        if let Some(relief) = relief {
            self.ground_heights(relief);
        }

        let key = [
            self.models.version(),
            self.heights.as_ref().map_or(0, |(g, _, _)| *g),
            relief.map_or(0, |relief| u64::from(relief.exaggeration.to_bits())),
            anchor.x.to_bits(),
            anchor.y.to_bits(),
            anchor.z.to_bits(),
        ];

        if self.written == Some(key) {
            return key;
        }

        let heights = &self.heights;
        let ground = |i: usize| {
            let exaggeration = relief?.exaggeration;
            let (_, _, under) = heights.as_ref()?;

            under.get(i).copied().flatten().map(|h| h * f64::from(exaggeration))
        };
        let instances = self.models.instances();
        // Their Mercator feet worked out once, for their origin, footprint and spheres
        let spheres = InstanceSpheres::new(
            instances,
            &|i| instances.get(i).map_or(0.0, |instance| instance.altitude) + ground(i).unwrap_or(0.0),
            self.reach,
        );
        let origin = spheres.origin();

        self.floats = instance_data(instances, anchor, origin, ground);
        if let Some(drawn) = &mut self.drawn {
            drawn.write_instances(frame.gpu, &self.floats);
        }
        self.origin = origin;
        self.written = Some(key);

        let (min, max) = spheres.footprint(frame.view.body.circumference());
        let pad = DVec2::splat(DRAPE_MARGIN);

        self.extent = (min - pad, max + pad);
        self.spheres = spheres;

        key
    }

    /// The instances the camera can show (`seen[0]`), and those the camera or the sun can (`seen[1]`), picked again
    /// when the instances or the views changed, written after all of them (from the instances' count on, from twice
    /// it); none written when every one is seen (all of them drawn)
    fn write_seen(&mut self, frame: &Frame, key: DataKey) -> InstanceRanges {
        let count = self.models.instances().len();
        // Half the height of each target, device pixels: the canvas's, the sun's shadow map's
        let halves = [
            frame.camera.size.1 * frame.pixel_ratio / 2.0,
            f64::from(isard_graphic_engine::shaders::SHADOW_MAP) / 2.0,
        ];
        let views = [Some(view_key(frame.view)), frame.sun.map(view_key)];

        // The camera's instances, picked once a frame for both slots
        let mut camera: Option<Vec<u32>> = None;

        for slot in 0..2 {
            let wanted = [views[0], if slot == 1 { views[1] } else { None }];

            if self.seen[slot].is_some_and(|s| s.views == wanted && s.key == key) {
                continue;
            }

            // Without a sun, those the camera or the sun can show are the camera's: its slot shared
            if slot == 1
                && frame.sun.is_none()
                && let Some(seen) = self.seen[0]
            {
                self.seen[1] = Some(Seen { views: wanted, ..seen });
                continue;
            }

            let indices = match (slot, frame.sun) {
                (1, Some(sun)) => {
                    let by_camera = camera.get_or_insert_with(|| self.spheres.visible((frame.view, halves[0])));

                    merged(by_camera, &self.spheres.visible((sun, halves[1])))
                }
                _ => camera
                    .get_or_insert_with(|| self.spheres.visible((frame.view, halves[0])))
                    .clone(),
            };
            let floats = &self.floats;
            let first = if indices.len() == count {
                0
            } else {
                let mut compact = Vec::with_capacity(indices.len() * INSTANCE_FLOATS);

                for &i in &indices {
                    let at = i as usize * INSTANCE_FLOATS;

                    compact.extend_from_slice(floats.get(at..at + INSTANCE_FLOATS).unwrap_or_default());
                }

                let first = (count * (slot + 1)) as u32;

                if let Some(drawn) = &self.drawn {
                    drawn.write_shown(frame.gpu, first, &compact);
                }

                first
            };

            self.seen[slot] = Some(Seen {
                views: wanted,
                key,
                shown: Shown {
                    first,
                    count: indices.len() as u32,
                },
            });
        }

        let all = Shown {
            first: 0,
            count: count as u32,
        };
        let shown = |seen: Option<Seen>| seen.filter(|s| s.key == key).map_or(all, |s| s.shown);

        InstanceRanges {
            all: count as u32,
            seen: shown(self.seen[0]),
            either: shown(self.seen[1]),
        }
    }
}

/// The indices in either of two lists in order (each in order), once each
fn merged(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut out = Vec::with_capacity(a.len() + b.len());
    let (mut i, mut j) = (0, 0);

    while let (Some(&x), Some(&y)) = (a.get(i), b.get(j)) {
        out.push(x.min(y));
        i += usize::from(x <= y);
        j += usize::from(y <= x);
    }
    out.extend_from_slice(&a[i..]);
    out.extend_from_slice(&b[j..]);
    out
}

/// Its draws: a primitive at the instances, its slot of uniforms, the palette, its image, the drape's table
impl isard_map::map::layers::Layer for HeldModels {
    fn drape(&self) -> Option<u32> {
        self.drape.map(|d| d.raster)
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
