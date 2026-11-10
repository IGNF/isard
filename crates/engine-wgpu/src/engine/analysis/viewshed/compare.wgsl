// A viewshed's comparison (`engine::viewshed`, after `screen.wgsl`): each pixel put back in the local frame from the
// camera's depth of the solid scene (the plane z = 0 where nothing was drawn, without relief), its distance to the
// observer compared with what the observer's cube of depths holds that way: nearer or as near, it is seen. The cube is
// six layers drawn with the six faces' views, their depths in colors (`fragment_depth`): the face is the major axis of
// the way to the pixel, the point projected with that face's matrix (no cube sampling: the faces' orientations are
// those of the matrices), compared with the four texels round it, weighted as a linear filter would (no comparison
// sampler: the WebGL2 fallback takes a depth array for a mismatch). Seen (red) and within reach (green), blended by
// maximum with the other observers'. A coverage at an altitude (`size.w`) compares in place of the surface the point
// where the camera's ray meets that altitude (a plane, or the shell round the globe), where it lies before the scene

struct Compare {
  // Clip space (WebGL's, z from -1 to 1) to the local frame
  inverse: mat4x4<f32>,
  // The cube's faces: the local frame to their clip space (z from 0 to 1), +x, -x, +y, -y, +z, -z
  faces: array<mat4x4<f32>, 6>,
  // The observer's eye, 1 when the ground is the plane z = 0 where nothing was drawn (no relief)
  observer: vec4<f32>,
  // Its range, the cube's near and far planes (local frame), the local frame's units per metre there
  range: vec4<f32>,
  // The cone: its axes (right, up, forward), the tangents of its half angles across and up, 1 if there is one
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

  // The depth the cube holds along v against this point's, less a margin: a texel of the cube covers more of a
  // surface seen at a grazing angle (the far ground from an eye a few metres up), the margin grows with the slope
  let facing = abs(dot(normal, v / max(distance, 1e-6)));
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
  let seen = seen_from(vec2<f32>(s.x * 0.5 + 0.5, 0.5 - s.y * 0.5), face, s.z);

  let range = compare.range.x;
  let along = vec3<f32>(dot(v, compare.axes[0].xyz), dot(v, compare.axes[1].xyz), dot(v, compare.axes[2].xyz));
  let outside = compare.cone.z > 0.5
    && (along.z <= 0.0 || abs(along.x) > along.z * compare.cone.x || abs(along.y) > along.z * compare.cone.y);
  let shown = select(depth < 1.0 || on_plane, before, covering);

  if (!shown || distance > range || outside) {
    discard;
  }

  // Fading out at the edge of the range
  let edge = 1.0 - smoothstep(0.92 * range, range, distance);

  return vec4<f32>(seen * edge, edge, 0.0, 0.0);
}
