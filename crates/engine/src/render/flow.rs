//! Flow layer: particles carried by a field of velocities (the wind's east and north components on a grid of
//! longitudes and latitudes, metres a second), their trails drawn on the globe and the relief, animated: wind maps,
//! currents.
//!
//! The particles live on the CPU: each step (`step`, as many as the page asks, one per animation frame) moves them by
//! the field at their position (bilinear), at a speed on screen that does not depend on the zoom (`speed` pixels a
//! second for 10 m/s), and gives a new life to those too old, out of the field or out of the view, somewhere in the
//! view: the screen keeps its density at any zoom. Their last `trail` positions are a ring of slots in a table
//! texture (one slot uploaded per step), drawn as segments from the oldest to the newest, fading with their age,
//! colored by the speed through the layer's ramp. Drawn in 3D, the trails stay where they are as the camera moves.

use crate::engine::Engine;
use crate::layer::{Frame, Layer};
use crate::render::drape::Drape;
use crate::render::gl::{self, DepthState, Objects, TABLE_WIDTH, unit};
use crate::render::overlay::Overlay;
use geo::view::camera;
use glam::DVec2;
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
/// Most particles and slots of a trail
const MAX_PARTICLES: usize = 1 << 18;
const MAX_SLOTS: usize = 64;
/// Texture unit of the history
const HISTORY_UNIT: u32 = unit::OWN[0];
/// Steps a particle lives, at least and at most (each one drawn between them)
const LIFE: (u32, u32) = (40, 160);
/// Longest step, seconds: a page held up (a hidden tab) does not throw the particles across the map
const MAX_STEP: f64 = 0.1;
/// Seconds of a step of the particles, a slot of their trails: the trails as long (in time) at any frame rate
const SLOT_SECONDS: f64 = 1.0 / 60.0;
/// Tries at a birth place in view where the field has a value before one anywhere in the view's bounds (on the globe,
/// half of them are past its horizon; in a city, a third in the buildings)
const BIRTH_TRIES: usize = 8;

/// A field of velocities on a grid of longitudes and latitudes: its points from west to east, rows from north to
/// south, the corner points' longitudes and latitudes given (the grid's points at the bounds, not cells)
#[derive(Default)]
struct Field {
    width: usize,
    height: usize,
    /// West, south, east, north (degrees)
    bounds: [f64; 4],
    /// East and north components (m/s), row after row; not a number where there is none
    u: Vec<f32>,
    v: Vec<f32>,
    /// Round the world: the column after the east one is the west one again
    wraps: bool,
    /// A second field on the same grid (the model's next hour, or the flow of a wind towards the north) and the
    /// weights of the two: the velocity is `weights[0]` times this field's plus `weights[1]` times the second's
    /// (between two hours, 1 - blend and blend)
    next: Option<(Vec<f32>, Vec<f32>)>,
    weights: [f64; 2],
}

impl Field {
    /// Its north-west and south-east corners in Mercator, its latitudes within Web Mercator's
    fn mercator_bounds(&self) -> (DVec2, DVec2) {
        let [west, south, east, north] = self.bounds;

        (
            camera::mercator(west, north.min(camera::MAX_LAT)),
            camera::mercator(east, south.max(-camera::MAX_LAT)),
        )
    }

    /// The field of `width` × `height` points over `bounds`, or None if the arrays do not hold them
    fn new(width: usize, height: usize, mut u: Vec<f32>, mut v: Vec<f32>, bounds: &[f64]) -> Option<Self> {
        let [west, south, east, north] = *bounds else {
            return None;
        };
        let n = width.checked_mul(height)?;

        if width < 2 || height < 2 || u.len() < n || v.len() < n || !(east > west && north > south) {
            return None;
        }

        // A last column one step short of a whole turn: round the world
        let step = (east - west) / (width - 1) as f64;

        u.truncate(n);
        v.truncate(n);

        Some(Self {
            width,
            height,
            bounds: [west, south, east, north],
            u,
            v,
            wraps: (east - west + step - 360.0).abs() < step * 0.5,
            next: None,
            weights: [1.0, 0.0],
        })
    }

    /// Whether another field lies on the same grid
    fn same_grid(&self, other: &Self) -> bool {
        self.width == other.width
            && self.height == other.height
            && self.bounds.iter().zip(other.bounds).all(|(a, b)| (a - b).abs() < 1e-9)
    }

    /// The velocity at a longitude and latitude (bilinear, m/s), None outside the field or where it has none
    fn at(&self, lon: f64, lat: f64) -> Option<(f64, f64)> {
        let [west, south, east, north] = self.bounds;
        let columns = (self.width - 1) as f64;
        let mut x = (lon - west) / (east - west) * columns;

        if self.wraps {
            x = x.rem_euclid(self.width as f64);
        }

        let y = (north - lat) / (north - south) * (self.height - 1) as f64;

        if !(0.0..=columns + f64::from(u8::from(self.wraps))).contains(&x)
            || !(0.0..=(self.height - 1) as f64).contains(&y)
        {
            return None;
        }

        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (fx, fy) = (x - x0 as f64, y - y0 as f64);
        let column = |c: usize| {
            if self.wraps {
                c % self.width
            } else {
                c.min(self.width - 1)
            }
        };
        let (c0, c1) = (column(x0), column(x0 + 1));
        let (r0, r1) = (y0.min(self.height - 1), (y0 + 1).min(self.height - 1));
        // The four points around, weighed; one of no weight is not read (none there does not matter)
        let sample = |grid: &[f32]| {
            [
                (r0, c0, (1.0 - fx) * (1.0 - fy)),
                (r0, c1, fx * (1.0 - fy)),
                (r1, c0, (1.0 - fx) * fy),
                (r1, c1, fx * fy),
            ]
            .iter()
            .filter(|&&(.., w)| w > 0.0)
            .map(|&(r, c, w)| f64::from(grid[r * self.width + c]) * w)
            .sum::<f64>()
        };
        let (mut u, mut v) = (sample(&self.u), sample(&self.v));

        // With the second field, as much of each as their weights say (the second not read at no weight)
        if let Some((u2, v2)) = self.next.as_ref() {
            let [a, b] = self.weights;

            (u, v) = (u * a, v * a);
            if b != 0.0 {
                u += sample(u2) * b;
                v += sample(v2) * b;
            }
        }

        (u.is_finite() && v.is_finite()).then_some((u, v))
    }
}

/// A particle: where it is (degrees), how many steps it has lived and will live
#[derive(Clone, Copy, Default)]
struct Particle {
    lon: f64,
    lat: f64,
    age: u32,
    life: u32,
}

/// What a step needs of the view and the body: where particles are born (west, south, east, north, degrees), metres a
/// CSS pixel at the view's center, the view's area (CSS pixels²), the body's radius (metres), the view and its
/// center's Mercator x (whether a place is on screen)
pub struct Spawn {
    pub bounds: [f64; 4],
    pub metres_per_pixel: f64,
    pub area: f64,
    pub radius: f64,
    pub view: camera::View,
    pub center_x: f64,
}

impl Spawn {
    /// Whether a place (degrees) is on screen: in front of the camera, within the viewport, this side of the globe
    fn sees(&self, lon: f64, lat: f64) -> bool {
        let m = camera::mercator(lon, lat);
        let p = self.view.position(m, -(m.x - self.center_x).round());

        if self.view.globe.factor > 0.0 && !self.view.faces_camera(p) {
            return false;
        }

        let clip = self.view.view_proj * glam::DVec4::new(p.x, p.y, p.z, 1.0);

        clip.w > 0.0 && (clip.x / clip.w).abs() <= 1.05 && (clip.y / clip.w).abs() <= 1.05
    }
}

/// The look of the trails: the colors of the speeds (m/s, RGBA), width (CSS pixels), opacity, height over the ground
/// (metres), speed on screen (pixels a second for 10 m/s), particles moving for each 100 × 100 CSS pixels of the view
struct Style {
    speeds: Vec<f32>,
    colors: Vec<f32>,
    width: f32,
    opacity: f32,
    height: f32,
    speed: f64,
    density: f64,
}

/// A flow layer: its field, its particles, the ring of their positions on the GPU
pub struct FlowLayer {
    field: Field,
    particles: Vec<Particle>,
    /// Slots of the ring, the newest, how many are written
    slots: usize,
    /// The particles moving in each slot of the ring: the trails drawn are those of the most
    moving: Vec<usize>,
    /// The particles of each slot of the ring whose rows may hold anything (past them, all still): a slot's upload
    /// goes as far as the more of these and the particles moving now, not the whole table (4 MB at the most)
    written: Vec<usize>,
    /// The particles (and their staging) that may be anything, the others all still and empty
    staged: usize,
    head: usize,
    filled: usize,
    history: glow::Texture,
    /// One slot, ready to upload: Mercator offset, speed, whether it goes on (RGBA32F)
    staging: Vec<f32>,
    origin: DVec2,
    overlay: Overlay,
    uniforms: FlowUniforms,
    vao: glow::VertexArray,
    buffer: glow::Buffer,
    drape: Drape,
    style: Style,
    /// The random numbers of the births (xorshift), the same from one run to the next
    seed: u64,
    /// Seconds of the page's time not stepped yet (less than `SLOT_SECONDS`)
    pending: f64,
}

impl FlowLayer {
    /// A layer of `particles` particles (rounded up to whole rows of the table) with trails of `slots` positions
    pub fn new(gl: &glow::Context, particles: usize, slots: usize) -> Result<Self, String> {
        let particles = particles.clamp(1, MAX_PARTICLES).div_ceil(TABLE_WIDTH) * TABLE_WIDTH;
        let slots = slots.clamp(2, MAX_SLOTS);
        let mut objects = Objects::new(gl);
        let width = format!("const int TABLE_WIDTH = {TABLE_WIDTH};\n");
        let overlay = Overlay::new(&mut objects, gl, &[&width, VERTEX], &[FRAGMENT])?;
        let vao = objects.vertex_array()?;
        // An empty buffer: the overlay's `delete` takes one
        let buffer = objects.buffer()?;
        let history = gl::table_texture(gl, glow::RGBA32F, particles * slots)?;

        objects.keep();

        let uniforms = FlowUniforms::locate(gl, overlay.program);

        gl::sampler_units(gl, overlay.program, &[(uniforms.history.as_ref(), HISTORY_UNIT)]);

        Ok(Self {
            field: Field::default(),
            particles: vec![Particle::default(); particles],
            slots,
            moving: vec![0; slots],
            written: vec![0; slots],
            staged: 0,
            head: 0,
            filled: 0,
            history,
            staging: vec![0.0; particles * 4],
            origin: DVec2::splat(0.5),
            overlay,
            uniforms,
            vao,
            buffer,
            drape: Drape::new(),
            style: Style {
                speeds: vec![0.0, 25.0],
                colors: vec![0.6, 0.8, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0],
                width: 1.5,
                opacity: 0.9,
                height: 0.0,
                speed: 60.0,
                density: 60.0,
            },
            seed: 0x9e37_79b9_7f4a_7c15,
            pending: 0.0,
        })
    }

    /// A new field (`width` × `height` points over `bounds`, west, south, east, north); the trails start again
    pub fn set_field(
        &mut self,
        gl: &glow::Context,
        width: usize,
        height: usize,
        u: Vec<f32>,
        v: Vec<f32>,
        bounds: &[f64],
    ) {
        let field = Field::new(width, height, u, v, bounds).unwrap_or_default();

        // On the same grid (the model's next hour), the particles go on; on another one they start again
        if field.width > 0 && field.same_grid(&self.field) {
            self.field = Field {
                next: self.field.next.take(),
                weights: self.field.weights,
                ..field
            };

            return;
        }
        self.field = field;
        self.particles.fill(Particle::default());
        self.filled = 0;
        self.moving.fill(0);

        let (a, b) = self.field.mercator_bounds();

        self.origin = if self.field.wraps || self.field.width == 0 {
            DVec2::splat(0.5)
        } else {
            (a + b) / 2.0
        };
        self.drape.delete(gl);
        self.drape = Drape::new();
    }

    /// The second field, on the layer's grid (east and north components; empty or of another size: none)
    pub fn set_next(&mut self, mut u: Vec<f32>, mut v: Vec<f32>) {
        let n = self.field.width * self.field.height;

        self.field.next = (n > 0 && u.len() >= n && v.len() >= n).then(|| {
            u.truncate(n);
            v.truncate(n);

            (u, v)
        });
    }

    /// The second field becomes the field (the model's next hour reached), none after it; the particles go on
    pub fn promote_next(&mut self) {
        if let Some((u, v)) = self.field.next.take() {
            self.field.u = u;
            self.field.v = v;
        }
        self.field.weights = [1.0, 0.0];
    }

    /// How far towards the second field, 0 to 1 (between two of the model's hours)
    pub fn set_blend(&mut self, blend: f64) {
        let blend = if blend.is_finite() { blend.clamp(0.0, 1.0) } else { 0.0 };

        self.field.weights = [1.0 - blend, blend];
    }

    /// The weights of the field and the second one, any numbers (a wind of `a` towards the east and `b` towards the
    /// north from the flows of a wind of 1 m/s each way)
    pub fn set_weights(&mut self, a: f64, b: f64) {
        self.field.weights = [a, b].map(|w| if w.is_finite() { w } else { 0.0 });
    }

    /// A random number in [0, 1)
    fn random(&mut self) -> f64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;

        (self.seed >> 11) as f64 / (1u64 << 53) as f64
    }

    /// A new life somewhere on screen in `bounds` where the field has a value (in a street, not in a building), a
    /// while to live
    fn born(&mut self, bounds: [f64; 4], spawn: &Spawn) -> Particle {
        let [west, south, east, north] = bounds;
        // Even over the sphere: by the sine of the latitude
        let (s0, s1) = (south.to_radians().sin(), north.to_radians().sin());
        let mut at = None;

        for _ in 0..BIRTH_TRIES {
            let lon = west + self.random() * (east - west);
            let place = (lon, (s0 + self.random() * (s1 - s0)).asin().to_degrees());

            if spawn.sees(place.0, place.1) && self.field.at(place.0, place.1).is_some() {
                at = Some(place);

                break;
            }
        }

        let life = LIFE.0 + (self.random() * f64::from(LIFE.1 - LIFE.0)) as u32;

        // No place found: born dead, to try again the next step (kept off screen, it lived its whole life there)
        at.map_or_else(Particle::default, |(lon, lat)| Particle {
            lon: if self.field.wraps {
                (lon + 180.0).rem_euclid(360.0) - 180.0
            } else {
                lon
            },
            lat,
            age: 0,
            life,
        })
    }

    /// Moves the particles by `seconds` of the page's time: a step and a slot of their trails for each `SLOT_SECONDS`
    /// gone by (the rest kept for the next time); whether they moved (none with no field or none in view: nothing to
    /// draw again)
    pub fn step(&mut self, gl: &glow::Context, seconds: f64, spawn: &Spawn) -> bool {
        let mut moved = false;

        // Not a number (a page's first frame with no time before): no time gone by, else `pending` would stay NaN
        if seconds.is_finite() {
            self.pending += seconds.clamp(0.0, MAX_STEP);
        }
        while self.pending >= SLOT_SECONDS - 1e-9 {
            self.pending -= SLOT_SECONDS;
            moved |= self.advance(gl, spawn);
        }

        moved
    }

    /// One step of the particles (`SLOT_SECONDS`), their new slot uploaded; whether the field carried any
    fn advance(&mut self, gl: &glow::Context, spawn: &Spawn) -> bool {
        if self.field.width == 0 {
            return false;
        }

        let dt = SLOT_SECONDS;
        let [fw, fs, fe, fn_] = self.field.bounds;
        let [vw, vs, ve, vn] = spawn.bounds;
        // Born in the view, within the field (anywhere around the world for a field round it)
        let bounds = if self.field.wraps {
            [vw, vs.max(fs), ve, vn.min(fn_)]
        } else {
            [vw.max(fw), vs.max(fs), ve.min(fe), vn.min(fn_)]
        };

        if bounds[0] >= bounds[2] || bounds[1] >= bounds[3] {
            return false;
        }

        // Metres moved a second for each m/s: `speed` pixels a second at 10 m/s, whatever the zoom
        let scale = spawn.metres_per_pixel * self.style.speed / 10.0 * dt;
        let radius = spawn.radius;
        // Its longitude on the bounds' copy of the world (past ±180° across the antimeridian) for a field round it
        let wraps = self.field.wraps;
        let inside = move |p: &Particle| {
            let lon = if wraps {
                bounds[0] + (p.lon - bounds[0]).rem_euclid(360.0)
            } else {
                p.lon
            };

            lon >= bounds[0] && lon <= bounds[2] && p.lat >= bounds[1] && p.lat <= bounds[3]
        };

        // As many moving as the view's area takes (the screen as dense at any zoom), the others still and not drawn
        let active = ((spawn.area / 10_000.0 * self.style.density).ceil() as usize).min(self.particles.len());

        // Those still now that moved before: still and empty (those past them already are)
        if self.staged > active {
            self.staging[active * 4..self.staged * 4]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .for_each(|t| t[3] = 0.0);
            self.particles[active..self.staged].fill(Particle::default());
        }
        self.staged = active;

        // Those carried by the field this step (none: a field with no value in view, nothing to draw again)
        let mut carried = 0;

        for i in 0..active {
            let mut p = self.particles[i];
            let moved = (p.life > 0 && p.age < p.life && inside(&p))
                .then(|| self.field.at(p.lon, p.lat))
                .flatten();
            let (goes_on, speed) = if let Some((u, v)) = moved {
                let lat = p.lat.to_radians();

                p.lon += (u * scale / (radius * lat.cos().max(1e-3))).to_degrees();
                p.lat = (p.lat + (v * scale / radius).to_degrees()).clamp(-85.0, 85.0);
                if self.field.wraps {
                    p.lon = (p.lon + 180.0).rem_euclid(360.0) - 180.0;
                }
                p.age += 1;
                carried += 1;

                (true, u.hypot(v))
            } else {
                p = self.born(bounds, spawn);

                (false, 0.0)
            };
            let m = camera::mercator(p.lon, p.lat) - self.origin;
            // Across the antimeridian: no segment between the two copies of the world
            let jumps = (f64::from(self.staging[i * 4]) - m.x).abs() > 0.25;

            self.particles[i] = p;
            self.staging[i * 4..i * 4 + 4].copy_from_slice(&[
                m.x as f32,
                m.y as f32,
                speed as f32,
                f32::from(u8::from(goes_on && !jumps && self.filled > 0)),
            ]);
        }

        self.head = (self.head + 1) % self.slots;
        self.filled = (self.filled + 1).min(self.slots);
        self.moving[self.head] = active;

        // The rows of the particles moving now and of those this slot held before (still now: their rows made empty)
        let rows = self.particles.len() / TABLE_WIDTH;
        let upload = active.max(self.written[self.head]).div_ceil(TABLE_WIDTH);

        self.written[self.head] = active;
        if upload == 0 {
            return carried > 0;
        }

        // SAFETY: upload of one slot's rows into the history owned by this layer, within its storage
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(self.history));
            gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                0,
                (self.head * rows) as i32,
                TABLE_WIDTH as i32,
                upload as i32,
                glow::RGBA,
                glow::FLOAT,
                glow::PixelUnpackData::Slice(Some(gl::bytes(&self.staging[..upload * TABLE_WIDTH * 4]))),
            );
        }

        carried > 0
    }

    /// The look of the trails: speeds (m/s) and their colors (RGBA 0-1, four each), up to 8; width (CSS pixels),
    /// opacity, height over the ground (metres), speed on screen (pixels a second for 10 m/s)
    pub fn set_style(&mut self, speeds: &[f32], colors: &[f32], look: [f32; 3], speed: f64, density: f64) {
        let [width, opacity, height] = look;
        let n = speeds.len().min(colors.len() / 4).min(8);

        if n > 0 {
            self.style.speeds = speeds[..n].to_vec();
            self.style.colors = colors[..n * 4].to_vec();
        }
        self.style.width = width.max(0.0);
        self.style.opacity = opacity.clamp(0.0, 1.0);
        self.style.height = height;
        self.style.speed = speed.max(0.0);
        self.style.density = density.max(0.0);
    }
}

impl Layer for FlowLayer {
    fn draw(&mut self, frame: &Frame) -> bool {
        // The trails of the particles that moved in any slot of the ring: the others have none
        let drawn = self.moving.iter().copied().max().unwrap_or(0);

        if self.filled < 2 || self.style.opacity <= 0.0 || drawn == 0 {
            return false;
        }

        let gl = frame.gl;

        if let Some((source, _)) = frame.relief {
            let (north_west, south_east) = self.field.mercator_bounds();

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
        let n = self.style.speeds.len();
        let mut padded = [0f32; 32];

        padded[..n * 4].copy_from_slice(&self.style.colors);

        let mut levels = [0f32; 8];

        levels[..n].copy_from_slice(&self.style.speeds);
        self.overlay.begin(frame, self.origin, DEPTH_BIAS, &self.drape);
        // SAFETY: uniforms of the program in use, the history bound to its unit, a draw of this layer's objects
        unsafe {
            gl.uniform_1_i32(slots.as_ref(), self.slots as i32);
            gl.uniform_1_i32(head.as_ref(), self.head as i32);
            gl.uniform_1_i32(filled.as_ref(), self.filled as i32);
            gl.uniform_1_i32(rows.as_ref(), (self.particles.len() / TABLE_WIDTH) as i32);
            gl.uniform_1_i32(drawn_at.as_ref(), drawn as i32);
            gl.uniform_1_f32(width.as_ref(), self.style.width * frame.pixel_ratio as f32);
            gl.uniform_1_f32(height.as_ref(), self.style.height);
            gl.uniform_1_f32(opacity.as_ref(), self.style.opacity);
            gl.uniform_1_i32(stops.as_ref(), n as i32);
            gl.uniform_1_f32_slice(speeds.as_ref(), &levels);
            gl.uniform_4_f32_slice(colors.as_ref(), &padded);
            gl.active_texture(glow::TEXTURE0 + HISTORY_UNIT);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.history));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, (drawn * (self.slots - 1)) as i32);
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
        if let Some((layer, gl)) = self.layer_mut::<FlowLayer>(id) {
            layer.set_field(gl, width, height, u, v, bounds);
        }
    }

    /// A flow layer's second field, on its grid (the model's next hour, or the flow of a wind towards the north: east
    /// and north components, row after row; empty: none), mixed in by `setFlowBlend` or `setFlowWeights`
    #[wasm_bindgen(js_name = setFlowNext)]
    pub fn set_flow_next(&mut self, id: u32, u: Vec<f32>, v: Vec<f32>) {
        if let Some((layer, _)) = self.layer_mut::<FlowLayer>(id) {
            layer.set_next(u, v);
        }
    }

    /// How far a flow layer's field has gone towards its next one, 0 to 1 (the time between the model's two hours)
    #[wasm_bindgen(js_name = setFlowBlend)]
    pub fn set_flow_blend(&mut self, id: u32, blend: f64) {
        if let Some((layer, _)) = self.layer_mut::<FlowLayer>(id) {
            layer.set_blend(blend);
        }
    }

    /// A flow layer's velocity as `a` times its field plus `b` times its second one (a wind of `a` m/s towards the east
    /// and `b` towards the north, from the flows of 1 m/s each way): nothing sent again but two numbers
    #[wasm_bindgen(js_name = setFlowWeights)]
    pub fn set_flow_weights(&mut self, id: u32, a: f64, b: f64) {
        if let Some((layer, _)) = self.layer_mut::<FlowLayer>(id) {
            layer.set_weights(a, b);
        }
    }

    /// A flow layer's second field becomes its field (the model's next hour reached): only the hour after it is then
    /// sent (`setFlowNext`)
    #[wasm_bindgen(js_name = promoteFlowNext)]
    pub fn promote_flow_next(&mut self, id: u32) {
        if let Some((layer, _)) = self.layer_mut::<FlowLayer>(id) {
            layer.promote_next();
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
            layer.set_style(speeds, colors, [width, opacity, height], speed, density);
        }
    }

    /// Moves a flow layer's particles by `seconds` of the page's time (one animation frame), in the current view;
    /// whether they moved (none in view, or no field: the map need not be drawn again)
    #[wasm_bindgen(js_name = stepFlow)]
    pub fn step_flow(&mut self, id: u32, seconds: f64) -> bool {
        let bounds = self.view_bounds();
        let metres_per_pixel = self.metres_per_pixel();
        let spawn = Spawn {
            bounds: [bounds[0], bounds[1], bounds[2], bounds[3]],
            metres_per_pixel,
            area: self.css_area(),
            radius: self.body().radius,
            view: self.view_now(),
            center_x: self.center_x(),
        };

        self.layer_mut::<FlowLayer>(id)
            .is_some_and(|(layer, gl)| layer.step(gl, seconds, &spawn))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_field_is_read_between_its_points_and_round_the_world() {
        // 4 × 3 points round the world (0°, 90°, 180°, 270°), from 60° N to 60° S: u = the column, v = the row
        let u: Vec<f32> = (0..12).map(|i| (i % 4) as f32).collect();
        let v: Vec<f32> = (0..12).map(|i| (i / 4) as f32).collect();
        let field = Field::new(4, 3, u, v, &[0.0, -60.0, 270.0, 60.0]).unwrap();

        assert!(field.wraps);
        assert_eq!(field.at(45.0, 60.0), Some((0.5, 0.0)));
        assert_eq!(field.at(0.0, 0.0), Some((0.0, 1.0)));
        // Past the last column: towards the first again, and west of 0° the same as east of 270°
        assert_eq!(field.at(315.0, 60.0), Some((1.5, 0.0)));
        assert_eq!(field.at(-45.0, 60.0), field.at(315.0, 60.0));
        // Outside its latitudes: none
        assert_eq!(field.at(0.0, 70.0), None);

        // A field of a region: none outside, not a number is none
        let mut region = Field::new(
            2,
            2,
            vec![1.0, 1.0, 1.0, f32::NAN],
            vec![0.0; 4],
            &[2.0, 48.0, 3.0, 49.0],
        )
        .unwrap();

        assert!(!region.wraps);
        assert_eq!(region.at(2.0, 49.0), Some((1.0, 0.0)));
        assert_eq!(region.at(1.9, 48.5), None);
        assert_eq!(region.at(2.9, 48.1), None);
        region.u[3] = 1.0;
        assert_eq!(region.at(2.9, 48.1), Some((1.0, 0.0)));
        // Halfway to a next field
        region.next = Some((vec![3.0; 4], vec![2.0; 4]));
        region.weights = [0.5, 0.5];
        assert_eq!(region.at(2.0, 49.0), Some((2.0, 1.0)));
        // Any weights: 2 times the first plus 3 times the second (a wind from the flows of two of 1 m/s)
        region.weights = [2.0, 3.0];
        assert_eq!(region.at(2.0, 49.0), Some((11.0, 6.0)));
        // Arrays too short or bounds upside down: no field
        assert!(Field::new(3, 3, vec![0.0; 8], vec![0.0; 9], &[0.0, 0.0, 1.0, 1.0]).is_none());
        assert!(Field::new(2, 2, vec![0.0; 4], vec![0.0; 4], &[1.0, 0.0, 0.0, 1.0]).is_none());
    }
}
