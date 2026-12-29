// A projector's image laid over the frame (after the viewshed's `screen.wgsl`, and `seen.wgsl`): each pixel put
// back in the local frame from the camera's depth of the solid scene (the plane z = 0 where nothing was drawn, without
// relief), projected with the projector's view; within its angles of view and its range, and where the projector's
// depth of the solid scene shows it (nothing nearer that way, compared as the viewshed does), the image's color there,
// blended over the frame

struct Project {
  // The camera's clip space (z from -1 to 1) to the local frame
  inverse: mat4x4<f32>,
  // The local frame to the projector's clip space (z from 0 to 1), mirrored across as the viewshed's faces
  matrix: mat4x4<f32>,
  // The projector's eye, 1 when the ground is the plane z = 0 where nothing was drawn (no relief)
  eye: vec4<f32>,
  // Its range, its near and far planes (local frame), the local frame's units per metre there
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

// How far in from the image's edges it fades (of a half: its places go from -1 to 1), its last hundredth on each side:
// a soft edge rather than a stair of the scene's pixels
const BORDER_FADE: f32 = 0.02;

fn depth_at(texel: vec2<i32>) -> f32 {
  let side = i32(project.size.z) - 1;

  return unpack_depth(textureLoad(projector_depth, clamp(texel, vec2<i32>(0), vec2<i32>(side)), 0));
}

// How much of the point at `uv` of the projector's depth, its depth `reference`, the projector sees (`seen_between`)
fn seen_from(uv: vec2<f32>, reference: f32) -> f32 {
  let p = uv * project.size.z - 0.5;
  let i = vec2<i32>(floor(p));
  let depths = vec4<f32>(
    depth_at(i),
    depth_at(i + vec2<i32>(1, 0)),
    depth_at(i + vec2<i32>(0, 1)),
    depth_at(i + vec2<i32>(1, 1))
  );

  return seen_between(depths, p - floor(p), reference);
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
  let depth = unpack_depth(textureLoad(camera_depth, vec2<i32>(in.position.xy), 0));
  let a = unprojected(project.inverse, ndc, -1.0);
  let b = unprojected(project.inverse, ndc, 1.0);
  let on_plane = project.eye.w > 0.5 && a.z > b.z && a.z * b.z <= 0.0;
  let p = select(mix(a, b, a.z / (a.z - b.z)), unprojected(project.inverse, ndc, depth * 2.0 - 1.0), depth < 1.0);
  let v = p - project.eye.xyz;
  let distance = length(v);
  let normal = normalize(cross(dpdx(p), dpdy(p)));
  let s = projected(p);

  // The depth the projector holds that way against this point's, less a margin
  let facing = abs(dot(normal, v / max(distance, 1e-6)));
  let margin = seen_margin(distance, facing, project.size.z, project.range.w);
  let q = projected(project.eye.xyz + v * (max(distance - margin, project.range.y) / max(distance, 1e-6)));
  let seen = seen_from(vec2<f32>(q.x * 0.5 + 0.5, 0.5 - q.y * 0.5), q.z);
  // The image's u mirrored back (its right at x = -1); a photo's mipmaps by the screen derivatives
  let color = textureSample(image, linear, vec2<f32>(0.5 - s.x * 0.5, 0.5 - s.y * 0.5));

  let inside = s.w > 0.0 && abs(s.x) <= 1.0 && abs(s.y) <= 1.0 && s.z >= 0.0 && s.z <= 1.0;

  if (!(depth < 1.0 || on_plane) || distance > project.range.x || !inside) {
    discard;
  }

  // Fading out at the end of the range and at the image's edges
  let range = seen_in_range(distance, project.range.x);
  let border = smoothstep(0.0, BORDER_FADE, min(1.0 - abs(s.x), 1.0 - abs(s.y)));

  return vec4<f32>(color.rgb, color.a * seen * range * border * project.size.w);
}
