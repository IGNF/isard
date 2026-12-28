// A flow layer's trails (after `view.wgsl`, `overlay.wgsl` and `table.rs`'s WGSL): each segment of a particle's trail,
// from one slot of the ring to the next, an instanced quad facing the screen, fading towards the oldest end, colored by
// the speed

// Trails in relief are pulled towards the camera by this fraction of their distance
const DEPTH_BIAS: f32 = 0.003;

struct Flow {
  // Slots of the ring, the newest one, how many are written, table rows of a slot
  ring: vec4<u32>,
  // The particles drawn (those that moved in any slot of the ring), the speeds' stops
  counts: vec4<u32>,
  // Width of a trail (device pixels), height over the ground (metres), opacity
  look: vec4<f32>,
  // The colors of the speeds: up to 8 stops (m/s), linear between them
  speeds: array<vec4<f32>, 2>,
  colors: array<vec4<f32>, 8>,
}

@group(2) @binding(0) var<uniform> flow: Flow;
// The ring of the particles' positions: Mercator offset, speed (m/s), whether it goes on from the slot before (1)
@group(2) @binding(1) var history: texture_2d<f32>;

struct TrailOut {
  @builtin(position) position: vec4<f32>,
  @location(0) @interpolate(flat) color: vec4<f32>,
  @location(1) @interpolate(flat) half_width: f32,
  @location(2) across: f32,
}

fn slot(particle: u32, s: u32) -> vec4<f32> {
  return textureLoad(history, table_texel(s * flow.ring.w * 4096u + particle), 0);
}

fn clip_of(offset: vec2<f32>) -> vec4<f32> {
  let merc = anchor.origin + offset;
  var c = view.matrix * vec4<f32>(project_up(plane_of(offset), merc, altitude(merc) + flow.look.y), 1.0);

  c.z -= depth_bias();

  return c;
}

fn speed_stop(i: u32) -> f32 {
  return flow.speeds[i / 4u][i % 4u];
}

fn speed_color(speed: f32) -> vec4<f32> {
  var c = flow.colors[0];

  for (var i = 1u; i < min(flow.counts.y, 8u); i += 1u) {
    let lo = speed_stop(i - 1u);
    let hi = speed_stop(i);
    let t = clamp((speed - lo) / max(hi - lo, 1e-6), 0.0, 1.0);

    if (speed >= lo) {
      c = mix(flow.colors[i - 1u], flow.colors[i], t);
    }
  }

  return c;
}

@vertex
fn vertex(@builtin(vertex_index) index: u32, @builtin(instance_index) instance: u32) -> TrailOut {
  var out: TrailOut;

  out.position = HIDDEN;
  let slots = flow.ring.x;
  let drawn = flow.counts.x;
  let particle = instance % drawn;
  // The segment's age: 0 the oldest
  let j = instance / drawn;

  if (j < slots - flow.ring.z) {
    return out;
  }

  let a = (flow.ring.y + 1u + j) % slots;
  let b = (a + 1u) % slots;
  let older = slot(particle, a);
  let newer = slot(particle, b);

  // Born again at the newer end: no segment
  if (newer.w < 0.5) {
    return out;
  }

  if (behind_globe(project_up(plane_of(newer.xy), anchor.origin + newer.xy, 0.0))) {
    return out;
  }

  var ca = clip_of(older.xy);
  var cb = clip_of(newer.xy);
  // A segment passing under the camera, cut in front of the eye
  let span = eye_span(ca.w, cb.w);

  if (span.y <= span.x) {
    return out;
  }

  if (span.x > 0.0) {
    ca = clip_of(mix(older.xy, newer.xy, span.x));
  }

  if (span.y < 1.0) {
    cb = clip_of(mix(older.xy, newer.xy, span.y));
  }

  if (ca.w <= 0.0 || cb.w <= 0.0) {
    return out;
  }

  let half_width = flow.look.x * 0.5 + 1.0;
  let side = select(1.0, -1.0, (index & 1u) == 0u);
  let c = select(cb, ca, (index >> 1u) == 0u);

  out.position = strip_position(c, ca, cb, vec3<f32>(side, 0.0, 0.0), half_width);
  out.across = side * half_width;
  out.half_width = flow.look.x * 0.5;
  out.color = speed_color(newer.z);
  // Fading towards the oldest end
  out.color.a *= flow.look.z * f32(j + 1u) / f32(slots - 1u);

  return out;
}

@fragment
fn fragment(in: TrailOut) -> @location(0) vec4<f32> {
  let a = in.color.a * clamp(in.half_width - abs(in.across) + 0.5, 0.0, 1.0);

  if (a <= 0.0) {
    discard;
  }

  return vec4<f32>(in.color.rgb, a);
}
