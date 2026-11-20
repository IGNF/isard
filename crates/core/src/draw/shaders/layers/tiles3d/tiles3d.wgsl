// A 3D Tiles layer's meshes and points (after `view.wgsl` and `table.rs`'s WGSL): positions around the tile's anchor,
// in f32, the matrix worked out in f64 (`Tile`, a slot of uniforms a tile, bound with a dynamic offset). An untextured
// face lit as the blocks are (`extrusions.wgsl`), its walls' windows by day when the layer has facades; a raster layer
// draped on the roofs or on every face, read through the tile's page table. An untextured mesh tells nothing of its
// buildings (no foot, no top): its walls are its faces near vertical, their bays counted along the wall in the tile
// anchor's frame, their floors up from the ellipsoid

struct Tile {
  matrix: mat4x4<f32>,
  // Its anchor's frame in the views' local frame (`View::ecef_matrix`): another view than the camera's (`off_camera`)
  // multiplies it by its own
  local: mat4x4<f32>,
  // Its anchor's up (ECEF axes, unit) and height over the ellipsoid (metres); a number of the tile's own (the windows'
  // hash), its drape's table (its level + 1, 0 without; its first cell); the drape's rows: the anchor's cells in the
  // table (w) and their change by metre along the ECEF axes (xyz), x then y
  frame: array<vec4<f32>, 4>,
  // 1 when it reads its features' colors; its first handle in the picking pass (the features of the tiles before), its
  // features (at least 1); its fade (`fade.rs`: 0 none, t fading in, -t fading out)
  own: vec4<f32>,
  // The box and range its vertices are quantized in (`tiles3d::vertices::Quantization`): min x, y, z; the steps; min
  // u, v and their range
  quantized: array<vec4<f32>, 3>,
}

// Whether a pixel of a tile fading in or out is left out (`fade.rs`): each pixel drawn or not by a noise the same from
// frame to frame and tile to tile (interleaved gradient noise), a tile fading in drawn where it is under t, one fading
// out where it is t or more: the two levels of a change over complementary pixels
fn faded(position: vec4<f32>) -> bool {
  let fade = tile.own.w;

  if (fade == 0.0) {
    return false;
  }

  let noise = fract(52.9829189 * fract(dot(floor(position.xy), vec2<f32>(0.06711056, 0.00583715))));

  return select(noise >= fade, noise < -fade, fade < 0.0);
}

// The pipeline of the textured primitives (else the untextured ones)
override TEXTURED: bool = true;

struct Layer {
  // The layer's color (alpha 1 when it has one): it tints the textures and is the color of the untextured meshes
  color: vec4<f32>,
  // Opacity, 1 with facades, 1 with the drape on every face (else the roofs only), the points' size (device pixels)
  style: vec4<f32>,
  // The draped raster's opacity (times the layer's) and saturation; half the viewport (device pixels)
  drape: vec4<f32>,
  // How dark the night is (0 to 1: the lit windows, `fragment_lights`)
  night: vec4<f32>,
}

@group(1) @binding(0) var<uniform> tile: Tile;
@group(1) @binding(1) var<uniform> layer: Layer;
// The draped raster's pool, and the sampler of the textures and the drape (linear, mipmapped)
@group(1) @binding(2) var drape_pool: texture_2d_array<f32>;
@group(1) @binding(3) var linear: sampler;
// The tile's features' colors (RGBA8 by feature, alpha 0: the layer's color) and its drape's page table (a group of
// tables, binding 0 unused: `Group::tables`)
@group(2) @binding(1) var feature_colors: texture_2d<f32>;
@group(2) @binding(2) var drape_page: texture_2d<u32>;
// The primitive's texture (white for an untextured one; binding 0 unused, the splats' data there)
@group(3) @binding(1) var image: texture_2d<f32>;

// Quantized in the tile's box and range: x and the low 11 bits of y, the high 10 bits of y and z (21 bits an axis);
// u and v in unorm16
struct Mesh {
  @location(0) position: vec2<u32>,
  @location(1) uv: vec2<f32>,
}

const AXIS: u32 = 0x1fffffu;

// Its position around the tile's anchor (metres) and its texture coordinates
fn mesh_position(m: Mesh) -> vec3<f32> {
  let q = vec3<u32>(m.position.x & AXIS, (m.position.x >> 21u) | ((m.position.y << 11u) & AXIS), m.position.y >> 10u);

  return tile.quantized[0].xyz + vec3<f32>(q) * tile.quantized[1].xyz;
}

fn mesh_uv(m: Mesh) -> vec2<f32> {
  return tile.quantized[2].xy + m.uv * tile.quantized[2].zw;
}

struct MeshOut {
  // The same depth in the lights' pass (added on the very faces drawn)
  @invariant @builtin(position) position: vec4<f32>,
  @location(0) uv: vec2<f32>,
  @location(1) local: vec3<f32>,
  @location(2) drape: vec2<f32>,
  // The same over a face: never a blend of two features' numbers
  @location(3) @interpolate(flat) feature: f32,
  // In the views' local frame (the clipping volume's)
  @location(4) world: vec3<f32>,
}

fn mesh_out(m: Mesh, feature: f32) -> MeshOut {
  var out: MeshOut;
  var matrix = tile.matrix;
  let position = mesh_position(m);

  if (off_camera()) {
    matrix = view.matrix * tile.local;
  }

  out.position = matrix * vec4<f32>(position, 1.0);
  out.uv = mesh_uv(m);
  out.local = position;
  out.world = (tile.local * vec4<f32>(position, 1.0)).xyz;
  out.drape = vec2<f32>(dot(tile.frame[2].xyz, position) + tile.frame[2].w, dot(tile.frame[3].xyz, position) + tile.frame[3].w);
  out.feature = feature;

  // A feature the page hides (its color's alpha 1/255: not at the map's time): its triangles out of view, in every
  // pass (the frame, the shadows, the picking)
  if (tile.own.x > 0.5) {
    let own = textureLoad(feature_colors, table_texel(u32(max(feature, 0.0) + 0.5)), 0);

    if (own.a > 0.0 && own.a < 1.5 / 255.0) {
      out.position = HIDDEN;
    }
  }

  return out;
}

@vertex
fn vertex(m: Mesh, @location(2) feature: f32) -> MeshOut {
  return mesh_out(m, feature);
}

// A primitive without features: its vertices the tile's first feature
@vertex
fn vertex_plain(m: Mesh) -> MeshOut {
  return mesh_out(m, 0.0);
}

// The anchor's east, north and up (ECEF axes): east and north follow from up, east level (`geodesy::enu`)
fn anchor_axes() -> mat3x3<f32> {
  let up = tile.frame[0].xyz;
  let level = vec3<f32>(-up.y, up.x, 0.0);
  let east = select(vec3<f32>(1.0, 0.0, 0.0), normalize(level), length(level) > 1e-6);

  return mat3x3<f32>(east, cross(up, east), up);
}

// The light on a face as on the blocks: a wall 0.72 to 0.92, the brightest facing the north-west; a roof 0.6 to 1
fn face_shade(n: vec3<f32>) -> f32 {
  let light = vec2<f32>(-0.7071, 0.7071);
  let h = n.xy / max(length(n.xy), 1e-6);

  if (is_wall(n)) {
    return 0.72 + 0.2 * max(dot(h, light), 0.0);
  }

  return clamp(0.8 + 0.2 * abs(n.z) + 0.15 * dot(n.xy, light), 0.6, 1.0);
}

// A wall's windows at a point: bays of 3 m along the wall, floors of 3.2 m; `cell` its place in them, `edge` half
// their change over a pixel (worked out before any branch: the derivatives need every pixel of the quad)
struct Window {
  // How much of a window covers the point, its edges smoothed over a pixel
  cover: f32,
  // Its bay and floor, its wall (its plane, for the hash), how near (0 as the windows shrink to `fade.y` of a bay a
  // pixel, from `fade.x`, where they would shimmer)
  id: vec2<f32>,
  wall: f32,
  near: f32,
}

fn window_cell(n: vec3<f32>, local: vec3<f32>) -> vec2<f32> {
  let p = local * anchor_axes();
  let h = n.xy / max(length(n.xy), 1e-6);

  return vec2<f32>(dot(p.xy, vec2<f32>(-h.y, h.x)) / 3.0, (p.z + tile.frame[0].w) / 3.2);
}

fn window_at(n: vec3<f32>, local: vec3<f32>, cell: vec2<f32>, edge: f32, fade: vec2<f32>) -> Window {
  let p = local * anchor_axes();
  let h = n.xy / max(length(n.xy), 1e-6);
  var w: Window;

  w.id = floor(cell);
  w.wall = floor(dot(p.xy, h) + 0.5) + tile.frame[1].x;
  let f = fract(cell);

  w.near = 1.0 - smoothstep(fade.x, fade.y, edge);
  w.cover = smoothstep(0.25 - edge, 0.25 + edge, f.x) * smoothstep(0.75 + edge, 0.75 - edge, f.x)
    * smoothstep(0.3 - edge, 0.3 + edge, f.y) * smoothstep(0.8 + edge, 0.8 - edge, f.y);

  return w;
}

// Textured or tinted, by the layer or by its feature; the untextured faces lit as the blocks are, their walls'
// windows by day when the layer has facades; the drape over them
@fragment
fn fragment(in: MeshOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
  // Before any branch: the derivatives and the texture's sampling need every pixel of the quad
  let sampled = textureSample(image, linear, in.uv);
  // The face's normal toward the camera, in the anchor's east, north and up: from the screen derivatives (flat faces)
  let n = normalize(cross(dpdx(in.local), dpdy(in.local))) * anchor_axes();
  // The same in the views' local frame, for a section's shade
  let seen = normalize(cross(dpdx(in.world), dpdy(in.world)));
  let cell = window_cell(n, in.local);
  let fw = fwidth(cell);
  let edge = 0.5 * max(fw.x, fw.y);
  let textured = TEXTURED;

  if (clipped(in.world) || faded(in.position)) {
    discard;
  }

  var tint = select(vec3<f32>(1.0), layer.color.rgb, layer.color.a > 0.5);
  var plain = select(vec4<f32>(0.8, 0.8, 0.8, 1.0), vec4<f32>(layer.color.rgb, 1.0), layer.color.a > 0.5);

  if (tile.own.x > 0.5) {
    let own = textureLoad(feature_colors, table_texel(u32(max(in.feature, 0.0) + 0.5)), 0);

    if (own.a > 1.5 / 255.0) {
      tint = own.rgb;
      plain = vec4<f32>(own.rgb, 1.0);
    }
  }

  var c = select(plain, sampled * vec4<f32>(tint, 1.0), textured);

  // Untextured (buildings without their photos): each face lit as the blocks are; a textured mesh has its light in
  // its photos
  if (!textured) {
    let shade = face_shade(n);

    c = vec4<f32>(c.rgb * shade, c.a);

    if (layer.style.y > 0.5 && is_wall(n)) {
      let w = window_at(n, in.local, cell, edge, vec2<f32>(0.25, 0.5));
      // Glass, some panes lighter (the sky in them) or darker (blinds); far away, the quarter of the wall the windows
      // cover as an even tone
      let glass = mix(vec3<f32>(0.2, 0.25, 0.32), vec3<f32>(0.45, 0.52, 0.62), hash(vec3<f32>(w.id.yx + 3.0, w.wall)));

      c = vec4<f32>(mix(c.rgb, glass * (0.55 + 0.45 * shade), 0.8 * mix(0.25, w.cover, w.near)), c.a);
    }
  }

  // The raster layer draped on the tile, over its faces looking up (the roofs) or all of them: its light in its pixels
  let level = tile.frame[1].y;

  if (level > 0.5 && (layer.style.z > 0.5 || !is_wall(n))) {
    let d = draped_color(in.drape, vec2<u32>(tile.frame[1].zw), u32(level - 1.0), layer.drape.xy);

    c = vec4<f32>(mix(c.rgb, d.rgb, d.a), c.a);
  }

  if (section(front)) {
    return section_color(seen, in.world);
  }

  return vec4<f32>(c.rgb, c.a * layer.style.x);
}

// The lit windows at night, added over the untextured meshes' walls once the night has darkened the frame: about one
// in three lit, the same ones from frame to frame, warm, some bluer (screens); far away, a faint even glow where they
// are (thousands of windows would add up into a glare)
@fragment
fn fragment_lights(in: MeshOut) -> @location(0) vec4<f32> {
  // Before any branch: the derivatives need every pixel of the quad
  let n = normalize(cross(dpdx(in.local), dpdy(in.local))) * anchor_axes();
  let cell = window_cell(n, in.local);
  let fw = fwidth(cell);
  let night = layer.night.x;

  if (night <= 0.0 || !is_wall(n) || clipped(in.world) || faded(in.position)) {
    discard;
  }

  let w = window_at(n, in.local, cell, 0.5 * max(fw.x, fw.y), vec2<f32>(0.08, 0.25));
  let lit = step(0.66, hash(vec3<f32>(w.id.x + 0.37 * w.wall, w.id.y, w.wall + 11.0)));
  let a = w.cover * lit * w.near * night;
  let glow = 0.035 * (1.0 - w.near) * night;

  if (a + glow <= 0.01) {
    discard;
  }

  let warm = vec3<f32>(1.0, 0.78, 0.45);
  let tint = mix(warm, vec3<f32>(0.75, 0.85, 1.0), step(0.85, hash(vec3<f32>(w.id.yx, w.wall + 7.0))));

  return vec4<f32>((tint * a + warm * glow) * 0.85, 0.0);
}

struct Point {
  @builtin(vertex_index) index: u32,
  @location(0) position: vec3<f32>,
  @location(1) color: vec4<f32>,
  // The normal oct-encoded (two bytes), and whether it has one (the returns' first byte)
  @location(2) normal: vec2<u32>,
}

struct PointOut {
  @builtin(position) position: vec4<f32>,
  @location(0) color: vec3<f32>,
  @location(1) corner: vec2<f32>,
}

// A point, a quad facing the screen `style.w` device pixels across: its color, lit from above by its normal when it
// has one
@vertex
fn vertex_point(p: Point) -> PointOut {
  var out: PointOut;

  if (clipped((tile.local * vec4<f32>(p.position, 1.0)).xyz)) {
    out.position = HIDDEN;

    return out;
  }

  let c = tile.matrix * vec4<f32>(p.position, 1.0);

  out.corner = vec2<f32>(f32(p.index & 1u), f32(p.index >> 1u)) * 2.0 - 1.0;
  out.position = c + vec4<f32>(out.corner * layer.style.w * 0.5 / layer.drape.zw * c.w, 0.0, 0.0);
  var rgb = p.color.rgb;

  if ((p.normal.y & 0xffu) > 0u) {
    let o = vec2<f32>(f32(p.normal.x & 0xffu), f32(p.normal.x >> 8u)) / 255.0 * 2.0 - 1.0;
    var n = vec3<f32>(o, 1.0 - abs(o.x) - abs(o.y));

    if (n.z < 0.0) {
      n = vec3<f32>((1.0 - abs(n.yx)) * sign(n.xy), n.z);
    }

    rgb *= 0.55 + 0.45 * max(dot(normalize(n), tile.frame[0].xyz), 0.0);
  }

  out.color = rgb;

  return out;
}

@fragment
fn fragment_point(in: PointOut) -> @location(0) vec4<f32> {
  if (dot(in.corner, in.corner) > 1.0 || faded(in.position)) {
    discard;
  }

  return vec4<f32>(in.color, layer.style.x);
}

// Gaussian splats: their data two texels of four u32 a splat, as many a row as the texture is wide (`gpu.rs`'s
// `splat_row`): the center (f32), the color and opacity (RGBA8), the 3D covariance in six half floats (xx, xy | xz,
// yy | yz, zz)
@group(3) @binding(0) var splat_data: texture_2d<u32>;

// The quad of a splat reaches this many standard deviations at most (√8, as the reference renderer); less for a
// fainter one, where its Gaussian fades under 1/255 (fewer pixels blended)
const SPLAT_EXTENT: f32 = 2.828427;
// The longest axis of a splat on the screen (device pixels): a splat at the camera fills no more
const SPLAT_LONGEST: f32 = 1024.0;

struct SplatOut {
  @builtin(position) position: vec4<f32>,
  @location(0) color: vec4<f32>,
  // Where in the quad, in standard deviations along its axes
  @location(1) offset: vec2<f32>,
}

// A splat projected on the screen: its center (clip), the half axes of its ellipse (device pixels), its color and
// opacity, the standard deviations its quad reaches (0: hidden)
struct Projected {
  clip: vec4<f32>,
  u: vec2<f32>,
  v: vec2<f32>,
  color: vec4<f32>,
  extent: f32,
}

fn splat_texel(t: u32) -> vec4<u32> {
  let row = textureDimensions(splat_data).x;

  return textureLoad(splat_data, vec2<u32>(t % row, t / row), 0);
}

// A splat (its index in the tile) projected: its covariance projected on the screen by the derivative of the tile's
// clip matrix at its center (EWA, a little blur against aliasing), the axes of that ellipse
fn project_splat(index: u32) -> Projected {
  var out: Projected;
  let a = splat_texel(index * 2u);
  let b = splat_texel(index * 2u + 1u);
  let center = bitcast<vec3<f32>>(a.xyz);
  let clip = tile.matrix * vec4<f32>(center, 1.0);

  if (clip.w <= 0.0 || clipped((tile.local * vec4<f32>(center, 1.0)).xyz)) {
    return out;
  }

  let color = unpack4x8unorm(a.w);
  let opacity = color.a * layer.style.x;

  if (opacity < 1.0 / 255.0) {
    return out;
  }

  let c0 = unpack2x16float(b.x);
  let c1 = unpack2x16float(b.y);
  let c2 = unpack2x16float(b.z);
  let sigma = mat3x3<f32>(vec3<f32>(c0.x, c0.y, c1.x), vec3<f32>(c0.y, c1.y, c2.x), vec3<f32>(c1.x, c2.x, c2.y));
  let m = tile.matrix;
  let ndc = clip.xy / clip.w;
  let half_size = layer.drape.zw;
  // The rows of the derivative of the device pixels by the position
  let w_row = vec3<f32>(m[0].w, m[1].w, m[2].w);
  let jx = (vec3<f32>(m[0].x, m[1].x, m[2].x) - ndc.x * w_row) / clip.w * half_size.x;
  let jy = (vec3<f32>(m[0].y, m[1].y, m[2].y) - ndc.y * w_row) / clip.w * half_size.y;
  let xx = dot(jx, sigma * jx) + 0.3;
  let xy = dot(jx, sigma * jy);
  let yy = dot(jy, sigma * jy) + 0.3;
  // Its axes: the eigenvectors of the 2D covariance
  let mid = 0.5 * (xx + yy);
  let radius = length(vec2<f32>(0.5 * (xx - yy), xy));
  let major = mid + radius;
  let minor = max(mid - radius, 0.1);
  var axis = vec2<f32>(1.0, 0.0);

  if (abs(xy) > 1e-12) {
    axis = normalize(vec2<f32>(xy, major - xx));
  } else if (yy > xx) {
    axis = vec2<f32>(0.0, 1.0);
  }

  out.clip = clip;
  out.u = axis * min(sqrt(major), SPLAT_LONGEST);
  out.v = vec2<f32>(-axis.y, axis.x) * min(sqrt(minor), SPLAT_LONGEST);
  out.color = vec4<f32>(color.rgb, opacity);
  out.extent = min(SPLAT_EXTENT, sqrt(2.0 * log(255.0 * opacity)));

  return out;
}

// A corner of a projected splat's quad (`vertex`: 0 to 3, a strip)
fn splat_corner(vertex: u32, clip: vec4<f32>, u: vec2<f32>, v: vec2<f32>, color: vec4<f32>, extent: f32) -> SplatOut {
  var out: SplatOut;

  if (extent <= 0.0) {
    out.position = HIDDEN;

    return out;
  }

  let corner = vec2<f32>(f32(vertex & 1u), f32(vertex >> 1u)) * 2.0 - 1.0;
  let pixels = (corner.x * u + corner.y * v) * extent;

  out.position = vec4<f32>(clip.xy + pixels / layer.drape.zw * clip.w, clip.z, clip.w);
  out.offset = corner * extent;
  out.color = color;

  return out;
}

// A splat (its index in the tile, the order drawn back to front) projected at each corner of its quad: the WebGL2
// fallback's, which has no compute
@vertex
fn vertex_splat(@builtin(vertex_index) vertex: u32, @location(0) index: u32) -> SplatOut {
  let p = project_splat(index);

  return splat_corner(vertex, p.clip, p.u, p.v, p.color, p.extent);
}

// A splat projected once by the compute (`splats.wgsl`), in the order drawn: its quad's corner
@vertex
fn vertex_projected(
  @builtin(vertex_index) vertex: u32,
  @location(0) clip: vec4<f32>,
  @location(1) u: vec2<f32>,
  @location(2) v: vec2<f32>,
  @location(3) color: vec4<f32>,
  @location(4) extent: f32,
) -> SplatOut {
  return splat_corner(vertex, clip, u, v, color, extent);
}

// The splat's Gaussian, premultiplied (discarded where it fades under 1/255)
fn splat_gaussian(in: SplatOut) -> vec4<f32> {
  let d = dot(in.offset, in.offset);
  let alpha = in.color.a * exp(-0.5 * d);

  if (alpha < 1.0 / 255.0) {
    discard;
  }

  return vec4<f32>(in.color.rgb * alpha, alpha);
}

@fragment
fn fragment_splat(in: SplatOut) -> @location(0) vec4<f32> {
  return splat_gaussian(in);
}

// The picking pass: each feature of a tile its handle, the tile's first one plus the feature (24 bits in all)
@fragment
fn fragment_pick(in: MeshOut) -> @location(0) vec4<f32> {
  if (clipped(in.world) || faded(in.position)) {
    discard;
  }

  let feature = u32(clamp(floor(in.feature + 0.5), 0.0, max(tile.own.z - 1.0, 0.0)));

  return pick_color(u32(tile.own.y) + feature);
}

// The depth alone (the sun's map, the camera's), cut by the clipping volume
@fragment
fn fragment_clip_depth(in: MeshOut) -> @location(0) vec4<f32> {
  if (clipped(in.world) || faded(in.position)) {
    discard;
  }

  return depth_color(in.position);
}
