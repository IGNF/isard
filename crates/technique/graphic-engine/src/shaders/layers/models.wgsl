// A model layer (after `view.wgsl` and `overlay.wgsl`): a vertex of the mesh at an instance, in the instance's
// east-north-up frame where the view shows it (`View::enu_matrix` on the GPU, the instance's offset taken relative to
// the camera: exact at street level, on the plane and the globe). Textured surfaces drawn unlit as the 3D Tiles are;
// surfaces without texture take their material's base color, lit from above so that their shape reads; a raster draped
// on the faces looking up, or every face (`raster_drape`)

const DEPTH_BIAS: f32 = 0.0;

struct Primitive {
  // Its material's base color
  color: vec4<f32>,
  // The feature highlighted (-1: none) and its color
  highlight: vec4<f32>,
  // 1 when picked by feature (a model with features: its elements), else by instance; how dark the night is
  pick: vec4<f32>,
  // The glow at night (`setModelGlow`): its light, and the height (metres above the model's foot) it lights from
  glow: vec4<f32>,
}

// The pipeline of the textured primitives (else the untextured ones)
override TEXTURED: bool = true;

@group(2) @binding(0) var<uniform> primitive: Primitive;
// A model with animations: the matrices its vertices follow, three rows each (`Rig::pose`)
@group(2) @binding(2) var<uniform> palette: array<vec4<f32>, 768>;
@group(3) @binding(1) var image: texture_2d<f32>;
// Linear, wrapping past the image's edges as the model says
@group(3) @binding(2) var image_sampler: sampler;

struct Vertex {
  @location(0) position: vec3<f32>,
  @location(1) uv: vec2<f32>,
}

// An instance (`crate::renderer::models::INSTANCE_FLOATS`): its Mercator offset from the origin and altitude (metres),
// its model matrix, what `at.xy` (f32) leaves of the offset, the cosine and sine of its latitude and longitude, its
// index among the layer's instances (the buffer holds them in another order, by blocks of neighbours)
struct Instance {
  @location(3) at: vec3<f32>,
  @location(4) model_x: vec3<f32>,
  @location(5) model_y: vec3<f32>,
  @location(6) model_z: vec3<f32>,
  @location(7) model_t: vec3<f32>,
  @location(8) lo: vec2<f32>,
  @location(9) trig: vec4<f32>,
  @location(12) index: f32,
}

struct ModelOut {
  // The same depth in the lights' pass (added on the very faces drawn)
  @invariant @builtin(position) position: vec4<f32>,
  @location(0) uv: vec2<f32>,
  @location(1) local: vec3<f32>,
  // The vertex's feature, for the feature highlighted
  @location(2) @interpolate(flat) feature: f32,
  // Its handle in the picking pass: its feature or its instance
  @location(3) @interpolate(flat) id: u32,
  // Metres above the instance's foot (the glow's part of the model)
  @location(4) up: f32,
  // Where it stands in cells of the draped raster's table
  @location(5) drape: vec2<f32>,
}

fn local_of(v: vec3<f32>) -> vec3<f32> {
  return vec3<f32>(dot(v, view.east.xyz), -dot(v, view.north.xyz), dot(v, view.up.xyz));
}

// The radius of the parallel at a latitude (its cosine and sine) of the body's ellipsoid of eccentricity `e`, metres
fn parallel_radius(cos_lat: f32, sin_lat: f32, e: f32) -> f32 {
  return view.body.y * cos_lat / sqrt(1.0 - e * e * sin_lat * sin_lat);
}

// The east, north and up axes at the instance (its latitude's and longitude's cosine and sine; `d` its Mercator offset
// to the view's center), local units per metre, as `isard_map::camera::View::enu_matrix`: a change goes to both. On a
// projected plane, the east and the north are turned by the meridians' convergence there and stretched by the
// projection's scale; the up is the plane's
fn enu_at(trig: vec4<f32>, d: vec2<f32>) -> mat3x3<f32> {
  let cos_lat = trig.x;
  let sin_lat = trig.y;
  let cos_lon = trig.z;
  let sin_lon = trig.w;
  let globe = view.east.w;
  var e = vec3<f32>(1.0, 0.0, 0.0);
  var n = vec3<f32>(0.0, -1.0, 0.0);
  var u = vec3<f32>(0.0, 0.0, 1.0);

  // A transverse plane: the east and the north from the series' slope there (`isard_series_slope`, northing + i easting
  // a unit of the isometric offset), its length over the parallel's radius the pixels a metre of the ground spans
  if (view.plane[1].z > 1.5) {
    let a = isard_series_slope(d, atan2(sin_lat, cos_lat));
    let parallel = parallel_radius(cos_lat, sin_lat, view.plane[1].w);

    e = vec3<f32>(a.x, a.y, 0.0) / parallel;
    n = vec3<f32>(a.y, -a.x, 0.0) / parallel;

    return mat3x3<f32>(e, n, u * view.plane[1].y);
  }

  // A conic plane: a radian of longitude spans n ρ pixels there, and the parallel's radius on the ground
  if (view.plane[1].z > 0.5) {
    let theta = view.plane[0].z + view.plane[0].x * 6.2831853 * d.x;
    let rho = view.plane[0].y * (1.0 + isard_conic_growth(d, sin_lat));
    let parallel = parallel_radius(cos_lat, sin_lat, view.plane[0].w);
    // Within some 600 m of a pole both are nothing in 32 bits: the plane's own scale, 3 % off at most
    let k = select(abs(view.plane[0].x * rho) / parallel, view.plane[1].y, cos_lat < 1e-4);

    e = vec3<f32>(cos(theta), -sin(theta), 0.0);
    n = vec3<f32>(-sin(theta), -cos(theta), 0.0);

    return mat3x3<f32>(e * k, n * k, u * view.plane[1].y);
  }

  // Web Mercator's scale at this latitude on the plane, the globe's over the whole sphere (`View::pixels_per_metre`)
  let k = mix(view.up.w / (view.body.x * max(cos_lat, 1e-6)), view.north.w / view.body.y, globe);

  if (globe > 0.0) {
    e = mix(e, local_of(vec3<f32>(-sin_lon, cos_lon, 0.0)), globe);
    n = mix(n, local_of(vec3<f32>(-sin_lat * cos_lon, -sin_lat * sin_lon, cos_lat)), globe);
    u = mix(u, local_of(vec3<f32>(cos_lat * cos_lon, cos_lat * sin_lon, sin_lat)), globe);
  }

  return mat3x3<f32>(e * k, n * k, u * k);
}

fn model_out(v: Vertex, i: Instance, feature: f32) -> ModelOut {
  var out: ModelOut;

  out.id = select(u32(i.index + 0.5), u32(max(feature, 0.0) + 0.5), primitive.pick.x > 0.5);
  let merc = anchor.origin + i.at.xy;
  let plane = plane_of_parts(i.at.xy, i.lo);
  let ground = project_up(plane, merc, 0.0);

  out.uv = v.uv;
  out.feature = feature;

  // Past the horizon of the globe: left out
  if (view.east.w > 0.0 && behind_globe(ground)) {
    out.position = HIDDEN;

    return out;
  }

  let model = mat3x3<f32>(i.model_x, i.model_y, i.model_z) * v.position + i.model_t;

  out.up = model.z;
  // Metres east and north to Mercator (y down) at the instance's latitude
  out.drape = raster_cells(i.at.xy + vec2<f32>(model.x, -model.y) / (view.body.x * i.trig.x));
  let p = ground + enu_at(i.trig, plane / view.up.w) * (model + vec3<f32>(0.0, 0.0, i.at.z));

  out.local = p;
  out.position = view.matrix * vec4<f32>(p, 1.0);

  return out;
}

@vertex
fn vertex(v: Vertex, i: Instance, @location(2) feature: f32) -> ModelOut {
  return model_out(v, i, feature);
}

// A primitive without features: its vertices the feature 0
@vertex
fn vertex_plain(v: Vertex, i: Instance) -> ModelOut {
  return model_out(v, i, 0.0);
}

// The skin of a vertex of a model with animations: its four palette entries, their weights, its feature
struct Skin {
  @location(2) feature: f32,
  @location(10) joints: vec4<u32>,
  @location(11) weights: vec4<f32>,
}

// A vertex of a model with animations: moved by its palette entries, weighted
@vertex
fn vertex_skinned(v: Vertex, i: Instance, s: Skin) -> ModelOut {
  var x = vec4<f32>(0.0);
  var y = vec4<f32>(0.0);
  var z = vec4<f32>(0.0);

  for (var k = 0u; k < 4u; k++) {
    let j = s.joints[k] * 3u;
    let w = s.weights[k];

    x += palette[j] * w;
    y += palette[j + 1u] * w;
    z += palette[j + 2u] * w;
  }

  let p = vec4<f32>(v.position, 1.0);

  return model_out(Vertex(vec3<f32>(dot(x, p), dot(y, p), dot(z, p)), v.uv), i, s.feature);
}

@fragment
fn fragment(in: ModelOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
  // Before any branch: the derivatives and the texture's sampling need every pixel of the quad
  let sampled = textureSample(image, image_sampler, in.uv);
  // The face's normal from the screen derivatives, turned towards the eye; light from above, the south-east
  // (the direction and the share of ambient light are chosen by eye)
  var n = normalize(cross(dpdx(in.local), dpdy(in.local)));

  n = select(n, -n, dot(n, view.eye.xyz - in.local) < 0.0);

  if (clipped(in.local)) {
    discard;
  }

  let light = 0.55 + 0.45 * max(dot(n, normalize(vec3<f32>(0.4, 0.5, 1.0))), 0.0);
  var c = select(vec4<f32>(primitive.color.rgb * light, primitive.color.a), sampled * primitive.color, TEXTURED);

  // The raster draped on the faces looking up (their normal along the vertical), or every face: its light in its
  // pixels
  if (raster_draped() && (raster_on_all_faces() || !is_wall(vec3<f32>(0.0, 0.0, dot(n, vertical_at(in.local)))))) {
    let d = raster_drape(in.drape);

    c = vec4<f32>(mix(c.rgb, d.rgb, d.a), c.a);
  }

  // The feature highlighted: tinted, opaque
  if (abs(in.feature - primitive.highlight.x) < 0.5) {
    c = vec4<f32>(mix(c.rgb, primitive.highlight.yzw, 0.6), 1.0);
  }

  if (section(front)) {
    return section_color(n, in.local);
  }

  return c;
}

// The picking pass: the feature's or the instance's handle
@fragment
fn fragment_pick(in: ModelOut) -> @location(0) vec4<f32> {
  if (clipped(in.local)) {
    discard;
  }

  return pick_color(in.id);
}

// The depth alone (the sun's map, the camera's), cut by the clipping volume
@fragment
fn fragment_clip_depth(in: ModelOut) -> @location(0) vec4<f32> {
  if (clipped(in.local)) {
    discard;
  }

  return depth_color(in.position);
}

// The glow at night: the part of the model from a height up, added in its light (a street lamp's head)
@fragment
fn fragment_lights(in: ModelOut) -> @location(0) vec4<f32> {
  if (primitive.pick.y <= 0.0 || in.up < primitive.glow.w || clipped(in.local)) {
    discard;
  }

  return vec4<f32>(primitive.glow.rgb * primitive.pick.y, 0.0);
}
