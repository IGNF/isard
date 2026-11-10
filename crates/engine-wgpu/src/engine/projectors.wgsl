// A projector's image laid over the frame (`engine::projectors`, after the viewshed's `screen.wgsl`): each pixel put
// back in the local frame from the camera's depth of the solid scene (the plane z = 0 where nothing was drawn, without
// relief), projected with the projector's view; within its angles of view and its range, and where the projector's
// depth of the solid scene shows it (nothing nearer that way, compared as the viewshed does), the image's color there,
// blended over the frame

struct Project {
  // Clip space (WebGL's, z from -1 to 1) to the local frame
  inverse: mat4x4<f32>,
  // The local frame to the projector's clip space (z from 0 to 1), mirrored across as the viewshed's faces
  matrix: mat4x4<f32>,
  // The projector's eye, 1 when the ground is the plane z = 0 where nothing was drawn (no relief)
  eye: vec4<f32>,
  // Its range, its near plane (local frame), the local frame's units per metre there
  range: vec4<f32>,
  // The canvas (device pixels), the side of the projector's depth (pixels), the opacity
  size: vec4<f32>,
}

@group(0) @binding(0) var<uniform> project: Project;
// The camera's depth of the solid scene in a color (24 bits, alpha 0 where nothing was drawn: `fragment_depth`)
@group(0) @binding(1) var camera_depth: texture_2d<f32>;
// The projector's, alike
@group(0) @binding(2) var projector_depth: texture_2d<f32>;
@group(0) @binding(3) var image: texture_2d<f32>;
@group(0) @binding(4) var linear: sampler;

// A depth (0 to 1) packed in a color, 1 where nothing was drawn
fn unpack(packed: vec4<f32>) -> f32 {
  let bytes = vec3<u32>(round(packed.rgb * 255.0));

  return select(1.0, f32(bytes.x | (bytes.y << 8u) | (bytes.z << 16u)) / 16777215.0, packed.a > 0.5);
}

fn depth_at(texel: vec2<i32>) -> f32 {
  let side = i32(project.size.z) - 1;

  return unpack(textureLoad(projector_depth, clamp(texel, vec2<i32>(0), vec2<i32>(side)), 0));
}

// How much of the point at `uv` of the projector's depth, its depth `reference`, the projector sees: the four texels
// round it, each seeing it when it holds a depth as far or farther, weighted by how near they are
fn seen_from(uv: vec2<f32>, reference: f32) -> f32 {
  let p = uv * project.size.z - 0.5;
  let i = vec2<i32>(floor(p));
  let f = p - floor(p);
  let s = vec4<f32>(
    select(0.0, 1.0, reference <= depth_at(i)),

    select(0.0, 1.0, reference <= depth_at(i + vec2<i32>(1, 0))),
    select(0.0, 1.0, reference <= depth_at(i + vec2<i32>(0, 1))),
    select(0.0, 1.0, reference <= depth_at(i + vec2<i32>(1, 1)))
  );

  return mix(mix(s.x, s.y, f.x), mix(s.z, s.w, f.x), f.y);
}

fn unproject(ndc: vec2<f32>, z: f32) -> vec3<f32> {
  let p = project.inverse * vec4<f32>(ndc, z, 1.0);

  return p.xyz / p.w;
}

// A point of the local frame in the projector's clip space, and whether it is in front of it
fn projected(p: vec3<f32>) -> vec4<f32> {
  let c = project.matrix * vec4<f32>(p, 1.0);

  return vec4<f32>(c.xyz / max(c.w, 1e-9), c.w);
}

@fragment
fn fragment_project(in: Screen) -> @location(0) vec4<f32> {
  // The surface on this pixel; its normal from the screen derivatives, before any branch
  let uv = in.position.xy / project.size.xy;
  let ndc = vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
  let depth = unpack(textureLoad(camera_depth, vec2<i32>(in.position.xy), 0));
  let a = unproject(ndc, -1.0);
  let b = unproject(ndc, 1.0);
  let on_plane = project.eye.w > 0.5 && a.z > b.z && a.z * b.z <= 0.0;
  let p = select(mix(a, b, a.z / (a.z - b.z)), unproject(ndc, depth * 2.0 - 1.0), depth < 1.0);
  let v = p - project.eye.xyz;
  let distance = length(v);
  let normal = normalize(cross(dpdx(p), dpdy(p)));
  let s = projected(p);

  // The depth the projector holds that way against this point's, less a margin growing with the slope (a texel of its
  // depth covers more of a surface seen at a grazing angle)
  let facing = abs(dot(normal, v / max(distance, 1e-6)));
  let texel = distance * 2.0 / project.size.z;
  let slope = min(sqrt(max(1.0 - facing * facing, 0.0)) / max(facing, 0.02), 24.0);
  let margin = 0.5 * project.range.w + texel * (1.5 + slope) + 0.002 * distance;
  let q = projected(project.eye.xyz + v * (max(distance - margin, project.range.y) / max(distance, 1e-6)));
  let seen = seen_from(vec2<f32>(q.x * 0.5 + 0.5, 0.5 - q.y * 0.5), q.z);
  // The image's u mirrored back (its right at x = -1); a photo's mipmaps by the screen derivatives
  let color = textureSample(image, linear, vec2<f32>(0.5 - s.x * 0.5, 0.5 - s.y * 0.5));

  let inside = s.w > 0.0 && abs(s.x) <= 1.0 && abs(s.y) <= 1.0 && s.z >= 0.0 && s.z <= 1.0;

  if (!(depth < 1.0 || on_plane) || distance > project.range.x || !inside) {
    discard;
  }

  // Fading out at the edge of the range and over the image's last hundredth
  let range = 1.0 - smoothstep(0.92 * project.range.x, project.range.x, distance);
  let border = smoothstep(0.0, 0.02, min(1.0 - abs(s.x), 1.0 - abs(s.y)));

  return vec4<f32>(color.rgb, color.a * seen * range * border * project.size.w);
}
