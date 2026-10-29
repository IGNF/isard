//! Models: a glTF / GLB mesh drawn at many positions, in one instanced draw per primitive. The file is fetched and
//! decoded like a 3D Tiles tile (`tiles3d::decode`: meshopt, quantization, Draco and KTX2 in the decoding workers),
//! uploaded once. The instances are uploaded once too (until they or the relief under them change): each one's Mercator
//! offset from the layer's origin, its altitude and its model matrix (heading, pitch, roll, scale); the vertex shader
//! puts each in its east-north-up frame where the view shows it (`View::enu_matrix` on the GPU, the offsets taken
//! relative to the camera: exact at street level, on the plane and the globe), so a moving view costs the CPU nothing
//! per instance. Textured surfaces are drawn unlit as the 3D Tiles are; surfaces without texture take their material's base
//! color, lit from above so that their shape reads. Instances are picked by their index; a model with features
//! (`_BATCHID`, `EXT_mesh_features`: an IFC model's elements) by its feature's.

use crate::engine::Engine;
use crate::js;
use crate::layer::{Frame, Layer};
use crate::render::gl::{self, DepthState, Objects, Projection};
use crate::render::overlay::{ANCHOR, Anchor};
use crate::render::tiles3d::fetch::{decode_images, fetch_bytes, get_array, js_get, load_in_worker};
use crate::render::tiles3d::gpu::{FEATURE_ATTRIBUTE, GpuMesh, delete_mesh, upload, upload_decoded};
use crate::render::tiles3d::next_request;
use geo::view::camera::mercator;
use glam::{DMat4, DVec2, DVec3};
use glow::HasContext;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::rc::Rc;
use tiles3d::decode::{self, Mesh};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

/// The vertex shader, after `PROJECT` and `ANCHOR`: a vertex of the mesh at an instance, in the instance's east-north-up
/// frame
const VERTEX: &str = "layout(location = 0) in vec3 a_position;
layout(location = 1) in vec2 a_uv;
// The instance (`INSTANCE_FLOATS`): its Mercator offset from the origin and altitude (metres), its model matrix
layout(location = 2) in vec3 a_instance;
layout(location = 3) in vec3 a_model_x;
layout(location = 4) in vec3 a_model_y;
layout(location = 5) in vec3 a_model_z;
layout(location = 6) in vec3 a_model_t;
// The feature of the vertex (`_BATCHID`, `EXT_mesh_features`: an IFC model's element), 0 without
layout(location = 7) in float a_feature;
// What `a_instance.xy` (f32) leaves of the offset; the cosine and sine of the instance's latitude and longitude, once
// for all its vertices
layout(location = 8) in vec2 a_instance_lo;
layout(location = 9) in vec4 a_trig;
// Picked by feature (a model with features: its elements), else by instance
uniform bool u_by_feature;
out vec2 v_uv;
out vec3 v_local;
// Metres above the instance's foot (the glow's part of the model, `GLOW_FRAGMENT`)
out float v_up;
flat out highp uint v_id;
// The vertex's feature (`a_feature`), for the feature highlighted
flat out float v_feature;

vec3 local_of(vec3 v) { return vec3(dot(v, u_east), -dot(v, u_north), dot(v, u_up)); }

// The east, north and up axes at the instance (its latitude's and longitude's cosine and sine), local units per metre,
// as View::enu_matrix
mat3 enu_at(vec4 trig) {
  float cos_lat = trig.x, sin_lat = trig.y, cos_lon = trig.z, sin_lon = trig.w;
  float k = u_world / (u_body.x * cos_lat);
  vec3 e = vec3(1.0, 0.0, 0.0);
  vec3 n = vec3(0.0, -1.0, 0.0);
  vec3 u = vec3(0.0, 0.0, 1.0);
  if (u_globe > 0.0) {
    e = mix(e, local_of(vec3(-sin_lon, cos_lon, 0.0)), u_globe);
    n = mix(n, local_of(vec3(-sin_lat * cos_lon, -sin_lat * sin_lon, cos_lat)), u_globe);
    u = mix(u, local_of(vec3(cos_lat * cos_lon, cos_lat * sin_lon, sin_lat)), u_globe);
  }
  return mat3(e * k, n * k, u * k);
}

void main() {
  vec2 merc = u_origin + a_instance.xy;
  vec3 ground = project(plane_of_parts(a_instance.xy, a_instance_lo), merc);
  v_uv = a_uv;
  v_id = (u_by_feature ? uint(a_feature + 0.5) : uint(gl_InstanceID)) + 1u;
  v_feature = a_feature;
  // Past the horizon of the globe: left out
  if (u_globe > 0.0 && behind_globe(ground)) {
    v_local = vec3(0.0);
    v_up = 0.0;
    gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
    return;
  }
  vec3 model = mat3(a_model_x, a_model_y, a_model_z) * a_position + a_model_t;
  v_up = model.z;
  vec3 p = ground + enu_at(a_trig) * (model + vec3(0.0, 0.0, a_instance.z));
  v_local = p;
  gl_Position = u_matrix * vec4(p, 1.0);
}";

const FRAGMENT: &str = "uniform sampler2D u_texture;
uniform float u_textured;
uniform vec4 u_color;
uniform vec3 u_eye;
// The feature highlighted (-1: none) and its color
uniform float u_highlight;
uniform vec3 u_highlight_color;
in vec2 v_uv;
in vec3 v_local;
flat in highp uint v_id;
flat in float v_feature;
out vec4 color;
void main() {
  if (u_textured > 0.5) {
    color = texture(u_texture, v_uv) * u_color;
  } else {
    // The face's normal from the screen derivatives, turned towards the eye; light from above, the south-east
    vec3 n = normalize(cross(dFdx(v_local), dFdy(v_local)));
    if (dot(n, u_eye - v_local) < 0.0) n = -n;
    float light = 0.55 + 0.45 * max(dot(n, normalize(vec3(0.4, 0.5, 1.0))), 0.0);
    color = vec4(u_color.rgb * light, u_color.a);
  }
  // The feature highlighted: tinted, opaque
  if (abs(v_feature - u_highlight) < 0.5) color = vec4(mix(color.rgb, u_highlight_color, 0.6), 1.0);
}";

/// The fragment shader of the glow at night (`ModelLayer::glow`): the part of the model from a height up, added in its
/// light (a street lamp's head)
const GLOW_FRAGMENT: &str = "uniform float u_night;
uniform vec3 u_glow;
uniform float u_glow_from;
in float v_up;
out vec4 color;
void main() {
  if (v_up < u_glow_from) discard;
  color = vec4(u_glow * u_night, 0.0);
}";

const PICK_FRAGMENT: &str = "uniform float u_layer;
flat in highp uint v_id;
out vec4 color;
void main() {
  color = pick_color(v_id, u_layer);
}";

/// Numbers per instance handed over by the page: longitude, latitude, altitude, heading, pitch, roll, scale
pub const INSTANCE_NUMBERS: usize = 7;

/// Where and how an instance stands
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Instance {
    /// Degrees
    pub lon: f64,
    /// Degrees
    pub lat: f64,
    /// Metres, above the ground or above the ellipsoid (`ModelLayer::ground`)
    pub altitude: f64,
    /// Degrees, clockwise from the north
    pub heading: f64,
    /// Degrees, nose up
    pub pitch: f64,
    /// Degrees, right side down
    pub roll: f64,
    /// Size factor of the model (1: its own size, its units read as metres)
    pub scale: f64,
}

impl Instance {
    /// The instances of the page's numbers (`INSTANCE_NUMBERS` each); one that is not a number is left out
    #[must_use]
    pub fn parse(numbers: &[f64]) -> Vec<Self> {
        numbers
            .as_chunks::<INSTANCE_NUMBERS>()
            .0
            .iter()
            .map(|&[lon, lat, altitude, heading, pitch, roll, scale]| Self {
                lon,
                lat,
                altitude,
                heading,
                pitch,
                roll,
                scale,
            })
            .collect()
    }

    fn valid(&self) -> bool {
        [
            self.lon,
            self.lat,
            self.altitude,
            self.heading,
            self.pitch,
            self.roll,
            self.scale,
        ]
        .iter()
        .all(|v| v.is_finite())
            && self.lat.abs() <= 90.0
    }

    /// Model coordinates (the decoded mesh: glTF's y up turned to z up, around `anchor`) to the instance's east-north-up
    /// frame in metres: the model's front (glTF +Z) to the north turned by the heading, its up (glTF +Y) to the
    /// vertical, then pitch, roll and scale
    #[must_use]
    pub fn matrix(&self, anchor: DVec3) -> DMat4 {
        DMat4::from_rotation_z(-self.heading.to_radians())
            * DMat4::from_rotation_x(self.pitch.to_radians())
            * DMat4::from_rotation_y(self.roll.to_radians())
            * DMat4::from_scale(DVec3::splat(self.scale))
            // The decoder turns glTF's front (+Z) to the south: half a turn faces it north
            * DMat4::from_rotation_z(PI)
            * DMat4::from_translation(anchor)
    }
}

/// Floats per instance in the GPU's buffer: its Mercator offset from the layer's origin, its altitude (metres, the relief
/// under it included), its model matrix (`Instance::matrix`: three columns, then the translation), the offset's low part
/// (`overlay::split`), the cosine and sine of its latitude and longitude
const INSTANCE_FLOATS: usize = 21;

/// The middle of the instances (Mercator; the center of the world without any): the layer's origin, their offsets
/// small from it in f32
#[must_use]
pub fn origin_of(instances: &[Instance]) -> DVec2 {
    let (min, max) = instances.iter().filter(|i| i.valid()).fold(
        (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)),
        |(min, max), i| {
            let m = mercator(i.lon, i.lat);

            (min.min(m), max.max(m))
        },
    );

    if min.x <= max.x {
        (min + max) / 2.0
    } else {
        DVec2::splat(0.5)
    }
}

/// The instances as the vertex shader reads them (`INSTANCE_FLOATS` each), from `origin`; `anchor` the mesh's, `ground`
/// the altitude of the relief under instance `i` (metres, as drawn). One left out (not a number) all zeros: it keeps its
/// index, which the picking gives back
#[must_use]
pub fn instance_data(
    instances: &[Instance],
    anchor: DVec3,
    origin: DVec2,
    ground: impl Fn(usize) -> Option<f64>,
) -> Vec<f32> {
    let mut out = Vec::with_capacity(instances.len() * INSTANCE_FLOATS);

    for (i, instance) in instances.iter().enumerate() {
        if !instance.valid() {
            out.extend([0.0; INSTANCE_FLOATS]);
            continue;
        }

        let offset = mercator(instance.lon, instance.lat) - origin;
        let ((x, x_lo), (y, y_lo)) = (
            crate::render::overlay::split(offset.x),
            crate::render::overlay::split(offset.y),
        );
        let model = instance.matrix(anchor);
        let (sin_lat, cos_lat) = instance.lat.to_radians().sin_cos();
        let (sin_lon, cos_lon) = instance.lon.to_radians().sin_cos();

        out.extend([x, y, (instance.altitude + ground(i).unwrap_or(0.0)) as f32]);
        for column in [model.x_axis, model.y_axis, model.z_axis, model.w_axis] {
            out.extend([column.x as f32, column.y as f32, column.z as f32]);
        }
        out.extend([x_lo, y_lo]);
        out.extend([cos_lat, sin_lat, cos_lon, sin_lon].map(|t| t as f32));
    }

    out
}

/// What the instances' buffer was made for: the instances (their version), the relief under them (its altitudes'
/// generation and exaggeration) and the mesh's anchor
type DataKey = [u64; 6];

/// A pass of the instances: their colors, their picking colors (the layer's ordinal), or their glow at night (how dark,
/// from what height, its light)
#[derive(Clone, Copy)]
enum Pass {
    Color,
    Pick(u8),
    Glow(f32, f32, [f32; 3]),
}

enum Arrival {
    /// Decoded on this thread (no loader)
    Mesh(Mesh, Vec<Option<web_sys::ImageBitmap>>),
    /// Decoded by a worker: `{ anchor, primitives }`
    Decoded(JsValue),
    Failed(String),
}

enum Model {
    /// The request number, and the controller of a download on this thread
    Loading(u32, Option<web_sys::AbortController>),
    Ready(GpuMesh),
    Failed,
}

/// A model layer: one glTF / GLB file (loading, ready or failed) drawn at every instance, with its picking program
/// Altitudes by position (longitude, latitude bits), metres before exaggeration (None: no relief there)
type KnownAltitudes = HashMap<[u64; 2], Option<f64>>;

pub struct ModelLayer {
    url: String,
    model: Model,
    inbox: Rc<RefCell<Option<Arrival>>>,
    /// The decoding workers' pool (`load`, `abort`), if any
    loader: Option<JsValue>,
    /// Where the model stands
    pub instances: Vec<Instance>,
    /// Altitudes above the relief (else above the ellipsoid)
    pub ground: bool,
    program: glow::Program,
    uniforms: ModelUniforms,
    shared: (Anchor, Projection),
    pick_program: glow::Program,
    pick_uniforms: ModelPickUniforms,
    pick_shared: (Anchor, Projection),
    /// The glow at night: its program, its uniforms, and the part of the model it lights: metres from its foot up and
    /// its light (none: no glow, `setModelGlow`)
    glow_program: glow::Program,
    glow_uniforms: ModelGlowUniforms,
    glow_shared: (Anchor, Projection),
    pub glow: Option<(f32, [f32; 3])>,
    /// The feature highlighted and its color (`setModelHighlight`)
    pub highlight: Option<(f32, [f32; 3])>,
    /// The instances (`instance_data`), their origin, and what they were made for
    buffer: glow::Buffer,
    origin: Cell<DVec2>,
    uploaded: Cell<Option<DataKey>>,
    /// Bumped when the instances change: the buffer made before is no longer theirs
    version: u64,
    /// The relief's altitude under each instance (metres, before exaggeration), read again when the relief loads more
    /// (its generation) or the instances change: looked up once, not at every frame
    heights: RefCell<Option<(u64, Vec<Option<f64>>)>>,
    /// The altitudes looked up so far by position (longitude, latitude bits), for the relief's generation they were read
    /// at: instances set again (trees following the camera) keep those of the positions still there
    known: RefCell<(u64, KnownAltitudes)>,
    redraw: Rc<dyn Fn()>,
}

gl::uniform_struct! {
    /// Uniforms of the model's program (besides the anchor's and the projection's)
    struct ModelUniforms {
        texture: "u_texture",
        textured: "u_textured",
        color: "u_color",
        eye: "u_eye",
        highlight: "u_highlight",
        highlight_color: "u_highlight_color",
    }
}

gl::uniform_struct! {
    /// Uniforms of the picking program: the layer's ordinal, whether its features are picked (not its instances)
    struct ModelPickUniforms {
        layer: "u_layer",
        by_feature: "u_by_feature",
    }
}

gl::uniform_struct! {
    /// Uniforms of the glow's program: how dark the night is, the light's color, the height it lights from
    struct ModelGlowUniforms {
        night: "u_night",
        glow: "u_glow",
        glow_from: "u_glow_from",
    }
}

impl ModelLayer {
    /// Starts loading `url` (in the decoding workers of `loader` if any) and builds the programs; `redraw` is called when
    /// the model arrives
    pub fn new(
        gl: &glow::Context,
        url: String,
        instances: Vec<Instance>,
        ground: bool,
        loader: Option<JsValue>,
        redraw: &Rc<dyn Fn()>,
    ) -> Result<Self, String> {
        let mut objects = Objects::new(gl);
        let vertex = gl::vertex_shader(&[gl::PROJECT, ANCHOR, VERTEX]);
        let program = objects.program(&vertex, &gl::fragment_shader(&[FRAGMENT]))?;
        let pick_program = objects.program(&vertex, &gl::fragment_shader(&[PICK_FRAGMENT]))?;
        let glow_program = objects.program(&vertex, &gl::fragment_shader(&[GLOW_FRAGMENT]))?;
        let buffer = objects.buffer()?;

        objects.keep();

        let mut layer = Self {
            uniforms: ModelUniforms::locate(gl, program),
            shared: (Anchor::new(gl, program), Projection::new(gl, program)),
            pick_uniforms: ModelPickUniforms::locate(gl, pick_program),
            pick_shared: (Anchor::new(gl, pick_program), Projection::new(gl, pick_program)),
            glow_program,
            glow_uniforms: ModelGlowUniforms::locate(gl, glow_program),
            glow_shared: (Anchor::new(gl, glow_program), Projection::new(gl, glow_program)),
            glow: None,
            highlight: None,
            url,
            model: Model::Failed,
            inbox: Rc::default(),
            loader,
            instances,
            ground,
            program,
            pick_program,
            buffer,
            origin: Cell::new(DVec2::splat(0.5)),
            uploaded: Cell::new(None),
            version: 0,
            heights: RefCell::new(None),
            known: RefCell::new((0, HashMap::new())),
            redraw: redraw.clone(),
        };

        layer.model = layer.load();

        Ok(layer)
    }

    /// Starts loading the file: in a worker when there is a pool (Draco and KTX2 decoded there), else here
    fn load(&self) -> Model {
        let (inbox, redraw, url) = (self.inbox.clone(), self.redraw.clone(), self.url.clone());
        let id = next_request();
        let deliver = move |arrival| {
            *inbox.borrow_mut() = Some(arrival);
            redraw();
        };

        if let Some(promise) = self
            .loader
            .as_ref()
            .and_then(|l| load_in_worker(l, id, &url, &DMat4::IDENTITY, (true, false), "high"))
        {
            wasm_bindgen_futures::spawn_local(async move {
                deliver(match JsFuture::from(promise).await {
                    Ok(decoded) => Arrival::Decoded(decoded),
                    Err(e) => Arrival::Failed(format!("{e:?}")),
                });
            });

            return Model::Loading(id, None);
        }

        let Ok(controller) = web_sys::AbortController::new() else {
            return Model::Failed;
        };
        let signal = controller.signal();

        wasm_bindgen_futures::spawn_local(async move {
            let arrival = match fetch_bytes(&url, Some(&signal), false, "high").await {
                Ok(bytes) => match decode::decode(&bytes, &DMat4::IDENTITY, true, &[]) {
                    Ok(mesh) => {
                        let images = decode_images(&mesh).await;

                        Arrival::Mesh(mesh, images)
                    }
                    Err(e) => Arrival::Failed(e),
                },
                Err(e) => Arrival::Failed(format!("{e:?}")),
            };

            if signal.aborted() {
                discard(arrival);
            } else {
                deliver(arrival);
            }
        });

        Model::Loading(id, Some(controller))
    }

    /// Uploads the file once it has arrived; its primitives' arrays then read the instances' matrices
    fn receive(&mut self, gl: &glow::Context, raw: &web_sys::WebGl2RenderingContext, frame: u64) {
        let Some(arrival) = self.inbox.borrow_mut().take() else {
            return;
        };
        let uploaded = match arrival {
            Arrival::Mesh(mesh, images) => upload(gl, &mesh, images, frame),
            Arrival::Decoded(tile) => upload_decoded(gl, raw, &tile, frame).map_err(|e| {
                discard(Arrival::Decoded(tile));

                format!("{e:?}")
            }),
            Arrival::Failed(e) => Err(e),
        };

        self.model = match uploaded {
            Ok(mesh) => {
                // SAFETY: setup of the arrays just uploaded: per instance its position and the columns of its model
                // matrix, three floats each, then the position's low part and its latitude's and longitude's cosine
                // and sine (`INSTANCE_FLOATS`)
                unsafe {
                    let parts = (0..5)
                        .map(|part: u32| (2 + part, 3, 12 * part as i32))
                        .chain([(8, 2, 60), (9, 4, 68)]);

                    for p in &mesh.primitives {
                        gl.bind_vertex_array(Some(p.vao));
                        gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.buffer));

                        for (location, size, offset) in parts.clone() {
                            gl.enable_vertex_attrib_array(location);
                            gl.vertex_attrib_pointer_f32(
                                location,
                                size,
                                glow::FLOAT,
                                false,
                                (INSTANCE_FLOATS * 4) as i32,
                                offset,
                            );
                            gl.vertex_attrib_divisor(location, 1);
                        }
                    }
                    gl.bind_vertex_array(None);
                }

                Model::Ready(mesh)
            }
            Err(e) => {
                js::error(&format!("Model {}: {e}", self.url));

                Model::Failed
            }
        };
    }

    /// The instances uploaded for this frame, made again when they, the relief under them or the mesh's anchor changed
    fn upload_instances(&self, frame: &Frame, anchor: DVec3) {
        let relief = frame.relief.filter(|_| self.ground);
        let mut heights = self.heights.borrow_mut();

        if let Some((source, _)) = relief
            && heights.as_ref().is_none_or(|(g, _)| *g != source.generation())
        {
            let generation = source.generation();
            let mut known = self.known.borrow_mut();

            if known.0 != generation {
                *known = (generation, HashMap::new());
            }

            let under: Vec<Option<f64>> = self
                .instances
                .iter()
                .map(|i| {
                    *known
                        .1
                        .entry([i.lon.to_bits(), i.lat.to_bits()])
                        .or_insert_with(|| source.altitude(geo::view::camera::mercator(i.lon, i.lat)))
                })
                .collect();

            // Bounded: past twice the instances, the positions no longer there are let go
            if known.1.len() > 2 * self.instances.len() + 1024 {
                let here: HashSet<[u64; 2]> = self
                    .instances
                    .iter()
                    .map(|i| [i.lon.to_bits(), i.lat.to_bits()])
                    .collect();

                known.1.retain(|k, _| here.contains(k));
            }
            *heights = Some((generation, under));
        }

        let ground = |i: usize| {
            let (_, exaggeration) = relief?;
            let (_, under) = heights.as_ref()?;

            under.get(i).copied().flatten().map(|h| h * f64::from(exaggeration))
        };
        let key = [
            self.version,
            heights.as_ref().map_or(0, |(g, _)| *g),
            relief.map_or(0, |(_, e)| u64::from(e.to_bits())),
            anchor.x.to_bits(),
            anchor.y.to_bits(),
            anchor.z.to_bits(),
        ];

        if self.uploaded.get() == Some(key) {
            return;
        }

        let origin = origin_of(&self.instances);
        let data = instance_data(&self.instances, anchor, origin, ground);

        // SAFETY: upload into a buffer owned by this layer
        unsafe {
            frame.gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.buffer));
            frame
                .gl
                .buffer_data_u8_slice(glow::ARRAY_BUFFER, gl::bytes(&data), glow::STATIC_DRAW);
        }
        self.origin.set(origin);
        self.uploaded.set(Some(key));
    }

    /// Draws the instances in a `pass`: their colors, their picking colors (the layer's ordinal) or their lights' glow;
    /// their instances uploaded (`upload_instances`)
    fn draw_mesh(&self, frame: &Frame, mesh: &GpuMesh, pass: Pass) {
        let gl = frame.gl;
        let view = frame.view;
        let count = self.instances.len() as i32;
        // The models hide one another and what is drawn after them, and are hidden by the hills (the glow over them as
        // the lights' state says)
        let _depth = (!matches!(pass, Pass::Glow(..))).then(|| DepthState::solid(gl));

        let viewport = (
            frame.camera.width * frame.pixel_ratio,
            frame.camera.height * frame.pixel_ratio,
        );

        // SAFETY: draws with objects owned by this layer and its mesh
        unsafe {
            let (program, (anchor, projection)) = match pass {
                Pass::Pick(_) => (self.pick_program, &self.pick_shared),
                Pass::Glow(..) => (self.glow_program, &self.glow_shared),
                Pass::Color => (self.program, &self.shared),
            };

            gl.use_program(Some(program));
            anchor.set_view(gl, view, viewport, 0.0);
            anchor.set_origin(gl, view, self.origin.get());
            projection.set(gl, view);
            match pass {
                Pass::Pick(layer) => {
                    let ModelPickUniforms {
                        layer: layer_u,
                        by_feature,
                    } = &self.pick_uniforms;

                    gl.uniform_1_f32(layer_u.as_ref(), f32::from(layer));
                    // A model with features (an IFC model's elements): the feature under the point, not the instance
                    gl.uniform_1_i32(by_feature.as_ref(), i32::from(mesh.feature_count > 0));
                }
                Pass::Glow(night, from, [r, g, b]) => {
                    let ModelGlowUniforms {
                        night: night_u,
                        glow: glow_u,
                        glow_from: from_u,
                    } = &self.glow_uniforms;

                    gl.uniform_1_f32(night_u.as_ref(), night);
                    gl.uniform_3_f32(glow_u.as_ref(), r, g, b);
                    gl.uniform_1_f32(from_u.as_ref(), from);
                }
                Pass::Color => {
                    let ModelUniforms {
                        texture,
                        eye,
                        highlight,
                        highlight_color,
                        ..
                    } = &self.uniforms;
                    let (feature, [r, g, b]) = self.highlight.unwrap_or((-1.0, [0.0; 3]));

                    gl.uniform_1_i32(texture.as_ref(), 0);
                    gl.uniform_1_f32(highlight.as_ref(), feature);
                    gl.uniform_3_f32(highlight_color.as_ref(), r, g, b);

                    let e = view.eye.as_vec3();

                    gl.uniform_3_f32(eye.as_ref(), e.x, e.y, e.z);
                    gl.active_texture(glow::TEXTURE0);
                }
            }

            let ModelUniforms { textured, color, .. } = &self.uniforms;

            // Primitives without features: their vertices the feature 0
            gl.vertex_attrib_1_f32(FEATURE_ATTRIBUTE, 0.0);
            for p in &mesh.primitives {
                if matches!(pass, Pass::Color) {
                    gl.uniform_1_f32(textured.as_ref(), if p.texture.is_some() { 1.0 } else { 0.0 });
                    gl.uniform_4_f32_slice(color.as_ref(), &p.color);
                    gl.bind_texture(glow::TEXTURE_2D, p.texture);
                }
                gl.bind_vertex_array(Some(p.vao));
                gl.draw_elements_instanced(glow::TRIANGLES, p.count, glow::UNSIGNED_INT, 0, count);
            }
            gl.bind_vertex_array(None);
        }
    }
}

impl Layer for ModelLayer {
    fn draw(&mut self, frame: &Frame) -> bool {
        self.receive(frame.gl, frame.raw, frame.number);

        let mesh = match &self.model {
            Model::Ready(mesh) => mesh,
            Model::Loading(..) => return true,
            Model::Failed => return false,
        };

        if self.instances.is_empty() {
            return false;
        }

        self.upload_instances(frame, mesh.anchor);
        self.draw_mesh(frame, mesh, Pass::Color);

        false
    }

    fn pickable(&self) -> bool {
        matches!(self.model, Model::Ready(_)) && !self.instances.is_empty()
    }

    fn draw_depth(&self, frame: &Frame) {
        self.draw_pick(frame, 0);
    }

    fn draw_lights(&self, frame: &Frame, night: f32) {
        if let (Model::Ready(mesh), Some((from, light))) = (&self.model, self.glow)
            && !self.instances.is_empty()
        {
            gl::begin_lights(frame.gl);
            self.draw_mesh(frame, mesh, Pass::Glow(night, from, light));
            gl::end_lights(frame.gl);
        }
    }

    fn draw_pick(&self, frame: &Frame, layer: u8) {
        if let Model::Ready(mesh) = &self.model {
            self.upload_instances(frame, mesh.anchor);
            self.draw_mesh(frame, mesh, Pass::Pick(layer));
        }
    }

    fn delete(&mut self, gl: &glow::Context) {
        self.abort();
        if let Model::Ready(mesh) = std::mem::replace(&mut self.model, Model::Failed) {
            delete_mesh(gl, &mesh);
        }

        // SAFETY: objects owned by this layer, not used afterwards
        unsafe {
            gl.delete_program(self.program);
            gl.delete_program(self.pick_program);
            gl.delete_program(self.glow_program);
            gl.delete_buffer(self.buffer);
        }
    }
}

impl ModelLayer {
    /// Stops the download under way
    fn abort(&self) {
        match &self.model {
            Model::Loading(_, Some(controller)) => controller.abort(),
            Model::Loading(id, None) => {
                if let Some(loader) = &self.loader
                    && let Ok(abort) = js_get(loader, "abort").dyn_into::<js_sys::Function>()
                {
                    let _ = abort.call1(loader, &JsValue::from(*id));
                }
            }
            Model::Ready(_) | Model::Failed => {}
        }
    }
}

impl Drop for ModelLayer {
    /// Stops the download and frees the decoded images still waiting
    fn drop(&mut self) {
        self.abort();

        if let Some(arrival) = self.inbox.borrow_mut().take() {
            discard(arrival);
        }
    }
}

/// Frees what an arrival holds outside the wasm heap (decoded images)
fn discard(arrival: Arrival) {
    match arrival {
        Arrival::Mesh(_, images) => images.into_iter().flatten().for_each(|i| i.close()),
        Arrival::Decoded(tile) => {
            for p in get_array(&tile, "primitives").iter() {
                if let Ok(bitmap) = js_get(&p, "bitmap").dyn_into::<web_sys::ImageBitmap>() {
                    bitmap.close();
                }
            }
        }
        Arrival::Failed(_) => {}
    }
}

#[wasm_bindgen]
impl Engine {
    /// A glTF / GLB model (its URL, a `blob:` one for data of the page) drawn at each instance of `instances`
    /// (`INSTANCE_NUMBERS` numbers each: longitude, latitude, altitude, heading, pitch, roll in degrees, scale);
    /// `ground`: altitudes above the relief, else above the ellipsoid
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when a WebGL object cannot be created or a shader fails to compile (the error carries its
    /// info log). A model that fails to load or decode does not throw: the layer stays empty
    #[wasm_bindgen(js_name = addModels)]
    pub fn add_models(&mut self, url: String, instances: &[f64], ground: bool) -> Result<u32, JsValue> {
        let layer = ModelLayer::new(
            &self.gl,
            url,
            Instance::parse(instances),
            ground,
            self.loader.clone(),
            &self.redraw,
        )?;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// Lights at night the part of a model layer's model from `from` metres up (a street lamp's head) in `r, g, b`;
    /// `from` not a number: none
    #[wasm_bindgen(js_name = setModelGlow)]
    pub fn set_model_glow(&mut self, id: u32, from: f32, r: f32, g: f32, b: f32) {
        if let Some((layer, _)) = self.layer_mut::<ModelLayer>(id) {
            layer.glow = (!from.is_nan()).then_some((from, [r, g, b]));
            (self.redraw)();
        }
    }

    /// Highlights the feature `feature` of a model layer's model (an IFC model's element) in `r, g, b`; `feature` not a
    /// number: none
    #[wasm_bindgen(js_name = setModelHighlight)]
    pub fn set_model_highlight(&mut self, id: u32, feature: f32, r: f32, g: f32, b: f32) {
        if let Some((layer, _)) = self.layer_mut::<ModelLayer>(id) {
            layer.highlight = (!feature.is_nan()).then_some((feature, [r, g, b]));
            (self.redraw)();
        }
    }

    /// Replaces the instances of a model layer (as for `addModels`) and the reference of their altitudes
    #[wasm_bindgen(js_name = setModelInstances)]
    pub fn set_model_instances(&mut self, id: u32, instances: &[f64], ground: bool) {
        if let Some((layer, _)) = self.layer_mut::<ModelLayer>(id) {
            layer.instances = Instance::parse(instances);
            layer.ground = ground;
            layer.heights.replace(None);
            layer.version += 1;
            (self.redraw)();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::view::camera::mercator;

    fn instance(heading: f64, pitch: f64, roll: f64, scale: f64) -> Instance {
        Instance {
            lon: 2.424_573,
            lat: 48.845_726,
            altitude: 0.0,
            heading,
            pitch,
            roll,
            scale,
        }
    }

    /// glTF axes as the decoder leaves them (y up turned to z up: +Z front to -y, +Y up to +z, +X left stays +x)
    const FRONT: DVec3 = DVec3::NEG_Y;
    const UP: DVec3 = DVec3::Z;
    const LEFT: DVec3 = DVec3::X;

    fn close(a: DVec3, b: DVec3) -> bool {
        (a - b).length() < 1e-9
    }

    #[test]
    fn the_front_faces_the_heading() {
        // Heading 0: front north, up up, left west; 90: front east, left north
        let m = instance(0.0, 0.0, 0.0, 1.0).matrix(DVec3::ZERO);

        assert!(close(m.transform_vector3(FRONT), DVec3::Y));
        assert!(close(m.transform_vector3(UP), DVec3::Z));
        assert!(close(m.transform_vector3(LEFT), DVec3::NEG_X));

        let m = instance(90.0, 0.0, 0.0, 1.0).matrix(DVec3::ZERO);

        assert!(close(m.transform_vector3(FRONT), DVec3::X));
        assert!(close(m.transform_vector3(LEFT), DVec3::Y));

        // Pitch 90 points the nose up; roll 90 lays the right side down (up to the east when facing north)
        let m = instance(0.0, 90.0, 0.0, 1.0).matrix(DVec3::ZERO);

        assert!(close(m.transform_vector3(FRONT), DVec3::Z));

        let m = instance(0.0, 0.0, 90.0, 1.0).matrix(DVec3::ZERO);

        assert!(close(m.transform_vector3(UP), DVec3::X));
    }

    #[test]
    fn the_anchor_and_the_scale_put_the_model_s_origin_at_the_position() {
        // Decoded positions are relative to the anchor: the model's origin is at -anchor, where the instance stands
        let anchor = DVec3::new(1.0, -2.0, 3.0);
        let m = instance(30.0, 10.0, -5.0, 2.5).matrix(anchor);

        assert!(close(m.transform_point3(-anchor), DVec3::ZERO));

        // A point 1 m above the origin: 2.5 m up, whatever the heading (pitch and roll off)
        let m = instance(123.0, 0.0, 0.0, 2.5).matrix(anchor);

        assert!(close(m.transform_point3(-anchor + UP), DVec3::new(0.0, 0.0, 2.5)));
    }

    #[test]
    fn instances_are_handed_over_from_their_origin_with_the_ground_under_them() {
        let instances = Instance::parse(&[
            2.424_573,
            48.845_726,
            10.0,
            0.0,
            0.0,
            0.0,
            1.0,
            // Not a number: left out, its index kept
            f64::NAN,
            48.0,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
            2.425,
            48.846,
            0.0,
            45.0,
            0.0,
            0.0,
            3.0,
        ]);
        let origin = origin_of(&instances);
        // The relief 100 m high everywhere
        let data = instance_data(&instances, DVec3::ZERO, origin, |_| Some(100.0));
        let floats = INSTANCE_FLOATS;

        assert_eq!(data.len(), 3 * floats);
        // The origin halfway between the two instances standing; the first 110 m up, its offset from it small
        let (a, b) = (mercator(2.424_573, 48.845_726), mercator(2.425, 48.846));

        assert!((origin - (a + b) / 2.0).length() < 1e-12);
        assert!((f64::from(data[0]) - (a.x - origin.x)).abs() < 1e-12);
        // Its offset's low part (exact with the high one), its latitude's cosine and sine
        assert!((f64::from(data[0]) + f64::from(data[15]) - (a.x - origin.x)).abs() < 1e-15);
        assert!((f64::from(data[17]) - 48.845_726f64.to_radians().cos()).abs() < 1e-7);
        assert!((f64::from(data[18]) - 48.845_726f64.to_radians().sin()).abs() < 1e-7);
        assert!((data[2] - 110.0).abs() < 1e-4);
        // The second all zeros (drawn as nothing)
        assert!(data[floats..2 * floats].iter().all(|&v| v == 0.0));
        // The third's model matrix: 3 m to a metre, turned by its heading
        let column = DVec3::new(
            f64::from(data[2 * floats + 3]),
            f64::from(data[2 * floats + 4]),
            f64::from(data[2 * floats + 5]),
        );

        assert!((column.length() - 3.0).abs() < 1e-6);
        // None standing: the center of the world
        assert_eq!(origin_of(&instances[1..2]), DVec2::splat(0.5));
    }
}
