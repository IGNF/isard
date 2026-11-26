// A viewshed's comparison (`engine::viewshed`, after `screen.wgsl`): each pixel put back in the local frame from the
// camera's depth of the solid scene (the plane z = 0 where nothing was drawn, without relief), its distance to the
// observer compared with what the observer's cube of depths holds that way: nearer or as near, it is seen. The cube is
// six layers drawn with the six faces' views, their depths in colors (`fragment_depth`): the face is the major axis of
// the way to the pixel, the point projected with that face's matrix (no cube sampling: the faces' orientations are
// those of the matrices), compared with the four texels round it, weighted as a linear filter would (no comparison
// sampler, kept from the WebGL2 era; simpler under WebGPU, to measure). Seen (red) and within reach (green), blended by
// maximum with the other observers'. A coverage at an altitude (`size.w`) compares in place of the surface the point
// where the camera's ray meets that altitude (a plane, or the shell round the globe), where it lies before the scene.
// A coverage volume (`cone.w`): the camera's ray marched through the observer's sphere of reach up to the scene, each
// step within the cone compared as a surface is; how far it goes seen (blue) and hidden (alpha), beside the surfaces'

struct Compare {
  // Clip space (WebGL's, z from -1 to 1) to the local frame
  inverse: mat4x4<f32>,
  // The cube's faces: the local frame to their clip space (z from 0 to 1), +x, -x, +y, -y, +z, -z
  faces: array<mat4x4<f32>, 6>,
  // The observer's eye, 1 when the ground is the plane z = 0 where nothing was drawn (no relief)
  observer: vec4<f32>,
  // Its range, the cube's near and far planes (local frame), the local frame's units per metre there
  range: vec4<f32>,
  // The cone: its axes (right, up, forward), the tangents of its half angles across and up, 1 if there is one, 1 for
  // the coverage volume
  axes: array<vec4<f32>, 3>,
  cone: vec4<f32>,
  // The canvas (device pixels), the cube's side (pixels), the coverage: 0 none, 1 the plane, 2 the shell
  size: vec4<f32>,
  // The coverage's plane height (w), or its shell's center (xyz) and radius (w), local frame
  plane: vec4<f32>,
}

@group(0) @binding(0) var<uniform> compare: Compare;
// The camera's depth of the solid scene in a color (24 bits, alpha 0 where nothing was drawn: `fragment_depth`)
@group(0) @binding(1) var camera_depth: texture_2d<f32>;
@group(0) @binding(2) var cube: texture_2d_array<f32>;

// A texel of a face of the cube: its depth (0 to 1), 1 where nothing was drawn
fn cube_depth(texel: vec2<i32>, face: u32) -> f32 {
  let side = i32(compare.size.z) - 1;
  let packed = textureLoad(cube, clamp(texel, vec2<i32>(0), vec2<i32>(side)), face, 0);
  let bytes = vec3<u32>(round(packed.rgb * 255.0));

  return select(1.0, f32(bytes.x | (bytes.y << 8u) | (bytes.z << 16u)) / 16777215.0, packed.a > 0.5);
}

// How much of the point at `uv` of a face, its depth `reference`, the cube sees: the four texels round it, each
// seeing it when it holds a depth as far or farther, weighted by how near they are
fn seen_from(uv: vec2<f32>, face: u32, reference: f32) -> f32 {
  let p = uv * compare.size.z - 0.5;
  let i = vec2<i32>(floor(p));
  let f = p - floor(p);
  let s = vec4<f32>(
    select(0.0, 1.0, reference <= cube_depth(i, face)),

    select(0.0, 1.0, reference <= cube_depth(i + vec2<i32>(1, 0), face)),
    select(0.0, 1.0, reference <= cube_depth(i + vec2<i32>(0, 1), face)),
    select(0.0, 1.0, reference <= cube_depth(i + vec2<i32>(1, 1), face))
  );

  return mix(mix(s.x, s.y, f.x), mix(s.z, s.w, f.x), f.y);
}

fn unproject(ndc: vec2<f32>, z: f32) -> vec3<f32> {
  let p = compare.inverse * vec4<f32>(ndc, z, 1.0);

  return p.xyz / p.w;
}

// Where the ray from `a` to `b` meets the coverage's altitude, as a fraction of it (the plane, or the shell's nearer
// side, its farther from inside); negative where it does not
fn coverage_at(a: vec3<f32>, b: vec3<f32>) -> f32 {
  let d = b - a;

  if (compare.size.w < 1.5) {
    return select(-1.0, (compare.plane.w - a.z) / d.z, abs(d.z) > 1e-12);
  }

  let o = a - compare.plane.xyz;
  let qa = dot(d, d);
  let qb = 2.0 * dot(o, d);
  let qc = dot(o, o) - compare.plane.w * compare.plane.w;
  let disc = qb * qb - 4.0 * qa * qc;

  if (disc < 0.0) {
    return -1.0;
  }

  let root = sqrt(disc);
  let near = (-qb - root) / (2.0 * qa);

  return select((-qb + root) / (2.0 * qa), near, near >= 0.0);
}

// How much the observer sees of the point `v` from its eye, `distance` away, on a surface of `normal` (zero: a point in
// space): the depth the cube holds that way against the point's, less a margin. A texel of the cube covers more of a
// surface seen at a grazing angle (the far ground from an eye a few metres up): the margin grows with the slope
fn seen_along(v: vec3<f32>, distance: f32, normal: vec3<f32>) -> f32 {
  let facing = select(1.0, abs(dot(normal, v / max(distance, 1e-6))), dot(normal, normal) > 0.0);
  let texel = distance * 2.0 / compare.size.z;
  let slope = min(sqrt(max(1.0 - facing * facing, 0.0)) / max(facing, 0.02), 24.0);
  let m = abs(v);
  let major = max(max(m.x, m.y), m.z);
  let margin = 0.5 * compare.range.w + texel * (1.5 + slope) + 0.002 * distance;
  let q = compare.observer.xyz + v * (max(major - margin, compare.range.y) / max(major, 1e-6));
  var face = select(1u, 0u, v.x > 0.0);

  if (m.y >= m.x && m.y >= m.z) {
    face = select(3u, 2u, v.y > 0.0);
  } else if (m.z >= m.x && m.z >= m.y) {
    face = select(5u, 4u, v.z > 0.0);
  }

  let c = compare.faces[face] * vec4<f32>(q, 1.0);
  let s = c.xyz / c.w;

  return seen_from(vec2<f32>(s.x * 0.5 + 0.5, 0.5 - s.y * 0.5), face, s.z);
}

// Whether `v` from the eye lies outside the cone (always within without one)
fn outside_cone(v: vec3<f32>) -> bool {
  let along = vec3<f32>(dot(v, compare.axes[0].xyz), dot(v, compare.axes[1].xyz), dot(v, compare.axes[2].xyz));

  return compare.cone.z > 0.5
    && (along.z <= 0.0 || abs(along.x) > along.z * compare.cone.x || abs(along.y) > along.z * compare.cone.y);
}

// Steps of the march through the volume
const STEPS: i32 = 40;

// The coverage volume along the camera's ray from `a` to `end` (the scene's surface, or the far plane): its stretch
// within the sphere of reach marched in steps (shifted by `jitter`, 0-1, between pixels), each within the cone
// compared with the cube. How much of the sphere's diameter it crosses seen and hidden, as opacities
fn volume(a: vec3<f32>, end: vec3<f32>, jitter: f32) -> vec2<f32> {
  let d = end - a;
  let o = a - compare.observer.xyz;
  let range = compare.range.x;
  let qa = max(dot(d, d), 1e-12);
  let qb = 2.0 * dot(o, d);
  let qc = dot(o, o) - range * range;
  let disc = qb * qb - 4.0 * qa * qc;

  if (disc <= 0.0) {
    return vec2<f32>(0.0);
  }

  let root = sqrt(disc);
  let t0 = clamp((-qb - root) / (2.0 * qa), 0.0, 1.0);
  let t1 = clamp((-qb + root) / (2.0 * qa), 0.0, 1.0);

  if (t1 <= t0) {
    return vec2<f32>(0.0);
  }

  let step = (t1 - t0) / f32(STEPS);
  let length_step = step * sqrt(qa) / (2.0 * range);
  var seen = 0.0;
  var hidden = 0.0;

  for (var i = 0; i < STEPS; i++) {
    let v = o + d * (t0 + (f32(i) + jitter) * step);
    let distance = length(v);

    if (!outside_cone(v)) {
      let s = seen_along(v, distance, vec3<f32>(0.0));

      seen += s * length_step;
      hidden += (1.0 - s) * length_step;
    }
  }

  // The sphere's shell where the ray enters it from outside, seen and within the cone: lit by a light from above, so
  // that the dome reads in 3D over the haze
  var shell = 0.0;
  let entry = o + d * t0;

  if (t0 > 0.0 && !outside_cone(entry)) {
    let normal = entry / range;
    let light = 0.3 + 0.7 * max(dot(normal, normalize(vec3<f32>(-0.4, -0.5, 0.75))), 0.0);

    shell = 0.45 * light * seen_along(entry, range, normal);
  }

  // A haze: through the whole diameter seen, some two thirds opaque
  let haze = 1.0 - exp(-1.2 * seen);

  return vec2<f32>(1.0 - (1.0 - haze) * (1.0 - shell), 1.0 - exp(-1.2 * hidden));
}

@fragment
fn fragment_compare(in: Screen) -> @location(0) vec4<f32> {
  // The surface on this pixel; its normal from the screen derivatives, before any branch
  let uv = in.position.xy / compare.size.xy;
  let ndc = vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
  let packed = textureLoad(camera_depth, vec2<i32>(in.position.xy), 0);
  let bytes = vec3<u32>(round(packed.rgb * 255.0));
  let depth = select(1.0, f32(bytes.x | (bytes.y << 8u) | (bytes.z << 16u)) / 16777215.0, packed.a > 0.5);
  let a = unproject(ndc, -1.0);
  let b = unproject(ndc, 1.0);
  let on_plane = compare.observer.w > 0.5 && a.z > b.z && a.z * b.z <= 0.0;
  let surface = select(mix(a, b, a.z / (a.z - b.z)), unproject(ndc, depth * 2.0 - 1.0), depth < 1.0);
  // A coverage: the ray's point at the altitude, kept where it lies before the scene's surface (above the relief)
  let covering = compare.size.w > 0.5;
  let t = coverage_at(a, b);
  let at_altitude = mix(a, b, t);
  let before = t >= 0.0 && t <= 1.0
    && (!(depth < 1.0 || on_plane) || length(at_altitude - a) < length(surface - a));
  let p = select(surface, at_altitude, covering);
  let v = p - compare.observer.xyz;
  let distance = length(v);
  let up = select(vec3<f32>(0.0, 0.0, 1.0), normalize(p - compare.plane.xyz), compare.size.w > 1.5);
  let normal = select(normalize(cross(dpdx(surface), dpdy(surface))), up, covering);

  let seen = seen_along(v, distance, normal);

  let range = compare.range.x;
  let shown = select(depth < 1.0 || on_plane, before, covering) && distance <= range && !outside_cone(v);
  // Fading out at the edge of the range
  let edge = select(0.0, 1.0 - smoothstep(0.92 * range, range, distance), shown);
  // The volume up to the scene's surface (the far plane over the sky), its steps shifted from pixel to pixel
  let end = select(b, surface, depth < 1.0 || on_plane);
  let jitter = fract(52.9829189 * fract(dot(in.position.xy, vec2<f32>(0.06711056, 0.00583715))));
  let space = select(vec2<f32>(0.0), volume(a, end, jitter), compare.cone.w > 0.5);

  if (edge <= 0.0 && space.x <= 0.0 && space.y <= 0.0) {
    discard;
  }

  return vec4<f32>(seen * edge, edge, space.x, space.y);
}
