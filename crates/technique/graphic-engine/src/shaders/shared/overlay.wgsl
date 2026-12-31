// What the layers drawn over the ground share (group 1), after `view.wgsl`: their anchor (the origin of their offsets
// and the camera relative to it, in two parts), the horizon of the globe, the depth bias, the relief under them
// (`altitude`: a page table over their extent into the relief's pool, as the ground reads it), and the raster draped
// on them (`raster_drape`: a page table of its own over the same extent)

struct Anchor {
  // The layer's origin (Mercator, f32: for the altitudes and the sphere, which need no more) and the camera center's
  // offset from it (Mercator, on the copy of the world nearest to it) in two parts
  origin: vec2<f32>,
  camera_hi: vec2<f32>,
  camera_lo: vec2<f32>,
  // Half the viewport, device pixels
  viewport: vec2<f32>,
  // The eye from the sphere's center (local frame) and the horizon's bound, as `View::faces_camera`; w < 0 off the
  // globe
  horizon: vec4<f32>,
  // The page table: its first cell (x, y), cells per world (2^level), the vertical exaggeration (0: flat)
  page: vec4<f32>,
  // What a clip depth moves by for a thing to come nearer by its whole distance (the near plane's distance in
  // perspective): a layer pulls what it draws towards the camera by `DEPTH_BIAS` (its shader's) times it, so that it wins over the ground it lies on in relief; in y, the first handle of its features
  // in the picking pass (`pick_base`)
  bias: vec4<f32>,
  // The raster draped on the layer: its page table's first cell from the origin (Mercator), cells per Mercator unit,
  // its level + 1 (0: none); the first cell (tile x and y at its level), 1 on every face (else the faces looking up);
  // its opacity and saturation
  raster: vec4<f32>,
  raster_first: vec4<f32>,
  raster_style: vec4<f32>,
}

@group(1) @binding(0) var<uniform> anchor: Anchor;
@group(1) @binding(1) var drape_page: texture_2d<u32>;
@group(1) @binding(2) var drape_heights: texture_2d_array<f32>;
@group(1) @binding(3) var raster_page: texture_2d<u32>;
@group(1) @binding(4) var raster_pool: texture_2d_array<f32>;
@group(1) @binding(5) var raster_sampler: sampler;

// Position on the plane (pixels from the camera center) of a Mercator offset from the layer's origin. The two parts of
// the camera's offset are scaled one by one: Metal's compiler adds them first in `(offset - hi) - lo`, and the low one
// is lost
fn plane_of(offset: vec2<f32>) -> vec2<f32> {
  return (offset - anchor.camera_hi) * view.up.w - anchor.camera_lo * view.up.w;
}

// The same on the copy of the world nearest to the camera's center, whatever the layer's: for a point (a label) of a
// layer as large as the world, the copy the placement put it on
fn plane_of_nearest(offset: vec2<f32>) -> vec2<f32> {
  let d = offset - anchor.camera_hi;

  return vec2<f32>(d.x - round(d.x), d.y) * view.up.w - anchor.camera_lo * view.up.w;
}

// The same of an offset in two parts (`scene::split`): exact for a layer as large as the world
fn plane_of_parts(hi: vec2<f32>, lo: vec2<f32>) -> vec2<f32> {
  return (hi - anchor.camera_hi) * view.up.w + (lo - anchor.camera_lo) * view.up.w;
}

// A ground position (`project_up` at 0) past the horizon of the globe, hidden by the body
fn behind_globe(ground: vec3<f32>) -> bool {
  return dot(ground - vec3<f32>(0.0, 0.0, -view.north.w), anchor.horizon.xyz) <= anchor.horizon.w;
}

// The first handle of the features in the picking pass: those of a layer's batches or tiles before
fn pick_base() -> u32 {
  return u32(anchor.bias.y);
}

// Device pixels from the center of the screen of a clip position
fn screen(c: vec4<f32>) -> vec2<f32> {
  return c.xy / c.w * anchor.viewport;
}

// A vertex of a strip facing the screen (a line's piece), at clip position `c` between `prev` and `next` along its
// line: pushed `half_width` (device pixels) to its side (`at.x`: -1, 1), and at an end (`at.y`: -1 its start, 1 its
// end, else 0) `at.z` half widths further along
fn strip_position(c: vec4<f32>, prev: vec4<f32>, next: vec4<f32>, at: vec3<f32>, half_width: f32) -> vec4<f32> {
  var dir = screen(next) - screen(prev);

  dir = select(vec2<f32>(1.0, 0.0), normalize(dir), length(dir) > 1e-6);
  let normal = vec2<f32>(-dir.y, dir.x);
  let s = screen(c) + (normal * at.x + dir * at.y * at.z) * half_width;

  return vec4<f32>(s / anchor.viewport * c.w, c.z, c.w);
}

// How far in front of the eye a line's piece is cut, against its farther end's depth (clip w)
const EYE_MARGIN: f32 = 1e-3;

// The span in front of the eye of a piece whose ends are at the depths `w0` and `w1` (clip w), 0 to 1 along it: all of
// it, or cut where it goes behind, its depth taken as linear along it; none (`x` past `y`) if it lies wholly behind
fn eye_span(w0: f32, w1: f32) -> vec2<f32> {
  let near = EYE_MARGIN * max(w0, w1);

  if (min(w0, w1) >= near) {
    return vec2<f32>(0.0, 1.0);
  }

  if (max(w0, w1) <= 0.0) {
    return vec2<f32>(1.0, 0.0);
  }

  // From the end in front toward the one behind, where the depth meets the margin
  let t = (max(w0, w1) - near) / (max(w0, w1) - min(w0, w1));

  return select(vec2<f32>(0.0, t), vec2<f32>(1.0 - t, 1.0), w0 < w1);
}

// A `span` cut (`eye_span`) worked out again from the depth `w` found where it was cut: the ground's heights, or the
// globe, make the depth not quite linear along the piece
fn eye_span_settled(span: vec2<f32>, w0: f32, w1: f32, w: f32) -> vec2<f32> {
  let front = max(w0, w1);
  let kept = clamp((front - EYE_MARGIN * front) / max(front - w, 1e-6), 0.0, 1.0);

  return select(vec2<f32>(0.0, span.y * kept), vec2<f32>(1.0 - (1.0 - span.x) * kept, 1.0), w0 < w1);
}

// How far to pull a clip position towards the camera: `DEPTH_BIAS` (a fraction of the distance, the shader's own)
// times the view's (`Anchor.bias`)
fn depth_bias() -> f32 {
  return anchor.bias.x * DEPTH_BIAS;
}

// Altitude (metres, exaggeration included) of the relief at a Mercator point: 0 off the table or before any tile
fn altitude(merc: vec2<f32>) -> f32 {
  let relief = anchor.page.w;

  if (relief <= 0.0) {
    return 0.0;
  }

  let cell = vec2<i32>(floor(merc * anchor.page.z - anchor.page.xy));
  let size = vec2<i32>(textureDimensions(drape_page));

  if (any(cell < vec2<i32>(0)) || any(cell >= size)) {
    return 0.0;
  }

  let entry = textureLoad(drape_page, cell, 0);

  if (entry.b == 0u) {
    return 0.0;
  }

  // Position in the elevation tile, samples at the texel centers
  let uv = fract(merc * exp2(f32(entry.g)));
  let p = clamp(uv * 256.0 - 0.5, vec2<f32>(0.0), vec2<f32>(255.0));
  let i = vec2<i32>(floor(p));
  let j = min(i + 1, vec2<i32>(255));
  let f = p - vec2<f32>(i);
  let s = i32(entry.r);
  let h00 = textureLoad(drape_heights, vec2<i32>(i.x, i.y), s, 0).r;
  let h10 = textureLoad(drape_heights, vec2<i32>(j.x, i.y), s, 0).r;
  let h01 = textureLoad(drape_heights, vec2<i32>(i.x, j.y), s, 0).r;
  let h11 = textureLoad(drape_heights, vec2<i32>(j.x, j.y), s, 0).r;

  return mix(mix(h00, h10, f.x), mix(h01, h11, f.x), f.y) * relief;
}

// Whether a raster is draped on the layer, on every face (else on the faces looking up: the roofs)
fn raster_draped() -> bool {
  return anchor.raster.w > 0.5;
}

fn raster_on_all_faces() -> bool {
  return anchor.raster_first.z > 0.5;
}

// Where a point at `offset` from the origin (Mercator) stands in cells of the draped raster's table: small numbers,
// exact to the millimetre in f32
fn raster_cells(offset: vec2<f32>) -> vec2<f32> {
  return (offset - anchor.raster.xy) * anchor.raster.z;
}

// The draped raster's color at `at` (`raster_cells`, interpolated): straight alpha, its opacity and saturation applied
fn raster_drape(at: vec2<f32>) -> vec4<f32> {
  return draped_color(at, vec2<u32>(anchor.raster_first.xy), u32(anchor.raster.w - 1.0), anchor.raster_style.xy);
}
