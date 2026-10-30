//! Flow layer: particles carried by a field of velocities (`geo::flow`: the field, the particles, the ring of their
//! trails), their trails drawn on the globe and the relief, animated: wind maps, currents. The ring is a table texture
//! (one slot uploaded per step), drawn as segments from the oldest to the newest, fading with their age, colored by the
//! speed through the layer's ramp. Drawn in 3D, the trails stay where they are as the camera moves.

use crate::engine::Engine;
use crate::layer::{Frame, Layer};
use crate::render::drape::Drape;
use crate::render::gl::{self, DepthState, Objects, TABLE_WIDTH, unit};
use crate::render::overlay::Overlay;
use geo::flow::{Flow, Spawn};
use glow::HasContext;
use wasm_bindgen::prelude::*;

const VERTEX: &str = r"
// The ring of the particles' positions: Mercator offset, speed (m/s), whether it goes on from the slot before (1)
uniform highp sampler2D u_history;
// Slots of the ring, the newest one, how many are written, table rows of a slot
uniform int u_slots;
uniform int u_head;
uniform int u_filled;
uniform int u_rows;
// The particles drawn: those that moved in any slot of the ring (the others' slots are all empty)
uniform int u_drawn;
// Width of a trail (device pixels), height over the ground (metres), opacity
uniform float u_width;
uniform float u_height;
uniform float u_opacity;
// The colors of the speeds: up to 8 stops (m/s), linear between them
uniform int u_stops;
uniform float u_speeds[8];
uniform vec4 u_colors[8];
flat out vec4 v_color;
flat out float v_half;
out float v_across;

vec4 slot(int particle, int s) {
  return texelFetch(u_history, table_texel(uint((s * u_rows) * TABLE_WIDTH + particle)), 0);
}

vec4 clip_of(vec2 offset) {
  vec2 merc = u_origin + offset;
  vec4 c = u_matrix * vec4(project_up(plane_of(offset), merc, altitude(merc) + u_height), 1.0);
  c.z -= u_depth_bias;
  return c;
}

vec4 ramp(float speed) {
  vec4 c = u_colors[0];
  for (int i = 1; i < 8; i++) {
    if (i >= u_stops) break;
    float t = clamp((speed - u_speeds[i - 1]) / max(u_speeds[i] - u_speeds[i - 1], 1e-6), 0.0, 1.0);
    if (speed >= u_speeds[i - 1]) c = mix(u_colors[i - 1], u_colors[i], t);
  }
  return c;
}

void hide() { gl_Position = vec4(2.0, 2.0, 2.0, 1.0); }

void main() {
  int particle = gl_InstanceID % u_drawn;
  // The segment's age: 0 the oldest
  int j = gl_InstanceID / u_drawn;
  if (j < u_slots - u_filled) { hide(); return; }
  int a = (u_head + 1 + j) % u_slots;
  int b = (a + 1) % u_slots;
  vec4 from = slot(particle, a);
  vec4 to = slot(particle, b);
  // Born again at the newer end: no segment
  if (to.w < 0.5) { hide(); return; }
  if (behind_globe(project(plane_of(to.xy), u_origin + to.xy))) { hide(); return; }
  vec4 ca = clip_of(from.xy);
  vec4 cb = clip_of(to.xy);
  if (ca.w <= 0.0 || cb.w <= 0.0) { hide(); return; }
  vec2 sa = ca.xy / ca.w * u_viewport;
  vec2 sb = cb.xy / cb.w * u_viewport;
  vec2 along = sb - sa;
  float length_ = length(along);
  along = length_ > 1e-3 ? along / length_ : vec2(1.0, 0.0);
  vec2 normal = vec2(-along.y, along.x);
  float side = (gl_VertexID & 1) == 0 ? -1.0 : 1.0;
  vec4 c = (gl_VertexID >> 1) == 0 ? ca : cb;
  float half_ = u_width * 0.5 + 1.0;
  c.xy += normal * side * half_ / u_viewport * c.w;
  gl_Position = c;
  v_across = side * half_;
  v_half = u_width * 0.5;
  v_color = ramp(to.z);
  // Fading towards the oldest end
  v_color.a *= u_opacity * float(j + 1) / float(u_slots - 1);
}";

const FRAGMENT: &str = r"
flat in vec4 v_color;
flat in float v_half;
in float v_across;
out vec4 color;

void main() {
  float a = v_color.a * clamp(v_half - abs(v_across) + 0.5, 0.0, 1.0);
  if (a <= 0.0) discard;
  color = vec4(v_color.rgb, a);
}";

gl::uniform_struct! {
    /// Uniforms of the trails' program (besides `Overlay`'s)
    struct FlowUniforms {
        history: "u_history",
        slots: "u_slots",
        head: "u_head",
        filled: "u_filled",
        rows: "u_rows",
        drawn: "u_drawn",
        width: "u_width",
        height: "u_height",
        opacity: "u_opacity",
        stops: "u_stops",
        speeds: "u_speeds",
        colors: "u_colors",
    }
}

/// Trails in relief are pulled towards the camera by this fraction of their distance
const DEPTH_BIAS: f64 = 0.003;
/// Texture unit of the history
const HISTORY_UNIT: u32 = unit::OWN[0];

/// A flow layer: its particles, the ring of their positions on the GPU
pub struct FlowLayer {
    flow: Flow,
    /// The ring: a slot of rows a step (RGBA32F: Mercator offset, speed, whether it goes on)
    history: glow::Texture,
    overlay: Overlay,
    uniforms: FlowUniforms,
    vao: glow::VertexArray,
    buffer: glow::Buffer,
    drape: Drape,
}

impl FlowLayer {
    /// A layer of `particles` particles (rounded up to whole rows of the table) with trails of `slots` positions
    pub fn new(gl: &glow::Context, particles: usize, slots: usize) -> Result<Self, String> {
        let flow = Flow::new(particles, slots);
        let mut objects = Objects::new(gl);
        let width = format!("const int TABLE_WIDTH = {TABLE_WIDTH};\n");
        let overlay = Overlay::new(&mut objects, gl, &[&width, VERTEX], &[FRAGMENT])?;
        let vao = objects.vertex_array()?;
        // An empty buffer: the overlay's `delete` takes one
        let buffer = objects.buffer()?;
        let history = gl::table_texture(gl, glow::RGBA32F, flow.particles() * flow.ring().0)?;

        objects.keep();

        let uniforms = FlowUniforms::locate(gl, overlay.program);

        gl::sampler_units(gl, overlay.program, &[(uniforms.history.as_ref(), HISTORY_UNIT)]);

        Ok(Self {
            flow,
            history,
            overlay,
            uniforms,
            vao,
            buffer,
            drape: Drape::new(),
        })
    }

    /// Moves the particles by `seconds` of the page's time, each slot uploaded; whether they moved
    fn step(&mut self, gl: &glow::Context, seconds: f64, spawn: &Spawn) -> bool {
        let history = self.history;

        self.flow.step(seconds, spawn, |row, floats| {
            // SAFETY: upload of one slot's rows into the history owned by this layer, within its storage
            unsafe {
                gl.bind_texture(glow::TEXTURE_2D, Some(history));
                gl.tex_sub_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    0,
                    row as i32,
                    TABLE_WIDTH as i32,
                    (floats.len() / 4 / TABLE_WIDTH) as i32,
                    glow::RGBA,
                    glow::FLOAT,
                    glow::PixelUnpackData::Slice(Some(gl::bytes(floats))),
                );
            }
        })
    }
}

impl Layer for FlowLayer {
    fn draw(&mut self, frame: &Frame) -> bool {
        // The trails of the particles that moved in any slot of the ring: the others have none
        let drawn = self.flow.drawn();
        let (slot_count, newest, written) = self.flow.ring();
        let style = &self.flow.style;

        if written < 2 || style.opacity <= 0.0 || drawn == 0 {
            return false;
        }

        let gl = frame.gl;

        if let Some((source, _)) = frame.relief {
            let (north_west, south_east) = self.flow.extent();

            self.drape.update(gl, north_west, south_east, source);
        }

        // Tested against the depth drawn (the relief, and the buildings in front of the particles of a street)
        let _depth = DepthState::over_ground(gl, true);
        let FlowUniforms {
            slots,
            head,
            filled,
            rows,
            drawn: drawn_at,
            width,
            height,
            opacity,
            stops,
            speeds,
            colors,
            ..
        } = &self.uniforms;
        let n = style.speeds.len();
        let mut padded = [0f32; 32];

        padded[..n * 4].copy_from_slice(&style.colors);

        let mut levels = [0f32; 8];

        levels[..n].copy_from_slice(&style.speeds);
        self.overlay.begin(frame, self.flow.origin(), DEPTH_BIAS, &self.drape);
        // SAFETY: uniforms of the program in use, the history bound to its unit, a draw of this layer's objects
        unsafe {
            gl.uniform_1_i32(slots.as_ref(), slot_count as i32);
            gl.uniform_1_i32(head.as_ref(), newest as i32);
            gl.uniform_1_i32(filled.as_ref(), written as i32);
            gl.uniform_1_i32(rows.as_ref(), self.flow.rows() as i32);
            gl.uniform_1_i32(drawn_at.as_ref(), drawn as i32);
            gl.uniform_1_f32(width.as_ref(), style.width * frame.pixel_ratio as f32);
            gl.uniform_1_f32(height.as_ref(), style.height);
            gl.uniform_1_f32(opacity.as_ref(), style.opacity);
            gl.uniform_1_i32(stops.as_ref(), n as i32);
            gl.uniform_1_f32_slice(speeds.as_ref(), &levels);
            gl.uniform_4_f32_slice(colors.as_ref(), &padded);
            gl.active_texture(glow::TEXTURE0 + HISTORY_UNIT);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.history));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, (drawn * (slot_count - 1)) as i32);
            gl.bind_vertex_array(None);
        }

        false
    }

    fn delete(&mut self, gl: &glow::Context) {
        self.overlay.delete(gl, self.vao, self.buffer);
        self.drape.delete(gl);
        // SAFETY: the texture owned by this layer, not used afterwards
        unsafe { gl.delete_texture(self.history) };
    }
}

#[wasm_bindgen]
impl Engine {
    /// A flow layer of `particles` particles (rounded up to a multiple of 4096) with trails of `trail` positions; its
    /// field comes with `setFlowField`
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when a WebGL object cannot be created, a shader fails to compile or the trails need a
    /// table texture past the GPU's `MAX_TEXTURE_SIZE`
    #[wasm_bindgen(js_name = addFlow)]
    pub fn add_flow(&mut self, particles: usize, trail: usize) -> Result<u32, JsValue> {
        let layer = FlowLayer::new(&self.gl, particles, trail)?;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// The field of a flow layer: `width` × `height` points over `bounds` (west, south, east, north, degrees: the
    /// longitudes and latitudes of the corner points; a last column one step short of 360° round the world), their
    /// east and north components (m/s, row after row from the north; not a number: none there). On the grid of the
    /// field before, the particles go on (its next field and blend kept); on another one, they start again
    #[wasm_bindgen(js_name = setFlowField)]
    pub fn set_flow_field(&mut self, id: u32, width: usize, height: usize, u: Vec<f32>, v: Vec<f32>, bounds: &[f64]) {
        if let Some((layer, gl)) = self.layer_mut::<FlowLayer>(id)
            && layer.flow.set_field(width, height, u, v, bounds)
        {
            // Started again: the relief read over its new extent
            layer.drape.delete(gl);
            layer.drape = Drape::new();
        }
    }

    /// A flow layer's second field, on its grid (the model's next hour, or the flow of a wind towards the north: east
    /// and north components, row after row; empty: none), mixed in by `setFlowBlend` or `setFlowWeights`
    #[wasm_bindgen(js_name = setFlowNext)]
    pub fn set_flow_next(&mut self, id: u32, u: Vec<f32>, v: Vec<f32>) {
        if let Some((layer, _)) = self.layer_mut::<FlowLayer>(id) {
            layer.flow.set_next(u, v);
        }
    }

    /// How far a flow layer's field has gone towards its next one, 0 to 1 (the time between the model's two hours)
    #[wasm_bindgen(js_name = setFlowBlend)]
    pub fn set_flow_blend(&mut self, id: u32, blend: f64) {
        if let Some((layer, _)) = self.layer_mut::<FlowLayer>(id) {
            layer.flow.set_blend(blend);
        }
    }

    /// A flow layer's velocity as `a` times its field plus `b` times its second one (a wind of `a` m/s towards the east
    /// and `b` towards the north, from the flows of 1 m/s each way): nothing sent again but two numbers
    #[wasm_bindgen(js_name = setFlowWeights)]
    pub fn set_flow_weights(&mut self, id: u32, a: f64, b: f64) {
        if let Some((layer, _)) = self.layer_mut::<FlowLayer>(id) {
            layer.flow.set_weights(a, b);
        }
    }

    /// A flow layer's second field becomes its field (the model's next hour reached): only the hour after it is then
    /// sent (`setFlowNext`)
    #[wasm_bindgen(js_name = promoteFlowNext)]
    pub fn promote_flow_next(&mut self, id: u32) {
        if let Some((layer, _)) = self.layer_mut::<FlowLayer>(id) {
            layer.flow.promote_next();
        }
    }

    /// The look of a flow layer's trails: speeds (m/s) and their colors (RGBA 0-1, four numbers each), up to 8;
    /// width (CSS pixels), opacity, height over the ground (metres), speed on screen (pixels a second for 10 m/s),
    /// particles moving for each 100 × 100 CSS pixels of the view (at most the layer's)
    #[wasm_bindgen(js_name = setFlowStyle)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn set_flow_style(
        &mut self,
        id: u32,
        speeds: &[f32],
        colors: &[f32],
        width: f32,
        opacity: f32,
        height: f32,
        speed: f64,
        density: f64,
    ) {
        if let Some((layer, _)) = self.layer_mut::<FlowLayer>(id) {
            layer
                .flow
                .set_style(speeds, colors, [width, opacity, height], speed, density);
        }
    }

    /// Moves a flow layer's particles by `seconds` of the page's time (one animation frame), in the current view;
    /// whether they moved (none in view, or no field: the map need not be drawn again)
    #[wasm_bindgen(js_name = stepFlow)]
    pub fn step_flow(&mut self, id: u32, seconds: f64) -> bool {
        let spawn = Spawn::new(&self.camera, self.view_bounds());

        self.layer_mut::<FlowLayer>(id)
            .is_some_and(|(layer, gl)| layer.step(gl, seconds, &spawn))
    }
}
