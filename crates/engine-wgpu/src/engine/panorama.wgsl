// A panorama's images over the frame (`engine::panorama`, after `const CAMERAS`): each pixel put back in the local
// frame from the camera's depth of the solid scene, taken into each camera of the panorama (its rotation and position,
// its intrinsics and its radial distortion), the camera's image sampled there, weighted down toward the image's
// borders. Beyond the reach, and where nothing was drawn (the sky), the pixel is taken on a sphere of the backdrop's
// radius around the panorama when the eye is within it: the images as a backdrop

struct Panorama {
  // Clip space (WebGL's, z from -1 to 1) to the local frame
  inverse: mat4x4<f32>,
  // The panorama in the local frame, and the radius of its backdrop sphere (local frame)
  center: vec4<f32>,
  // How far from the panorama the scene takes its images (local frame), 1 when the backdrop shows, the cameras, the
  // opacity
  reach: vec4<f32>,
  // The canvas (device pixels)
  size: vec4<f32>,
  // Local frame to each camera (x right, y down, z forward, metres)
  cameras: array<mat4x4<f32>, CAMERAS>,
  // Focal x, y, center x, y (pixels): no focal for a 360° camera
  intrinsics: array<vec4<f32>, CAMERAS>,
  // Skew, width, height of the image (pixels), its layer in `images` (-1 while it has not arrived)
  sizes: array<vec4<f32>, CAMERAS>,
  // Principal point of the distortion x, y; its coefficients r^3, r^5
  distortions: array<vec4<f32>, CAMERAS>,
  // Its coefficient r^7 and the square of its limit
  limits: array<vec4<f32>, CAMERAS>,
}

@group(0) @binding(0) var<uniform> panorama: Panorama;
// The camera's depth of the solid scene in a color (24 bits, alpha 0 where nothing was drawn: `fragment_depth`)
@group(0) @binding(1) var camera_depth: texture_2d<f32>;
@group(0) @binding(2) var images: texture_2d_array<f32>;
@group(0) @binding(3) var linear: sampler;

struct Screen {
  @builtin(position) position: vec4<f32>,
}

@vertex
fn vertex(@builtin(vertex_index) i: u32) -> Screen {
  let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
  var out: Screen;

  out.position = vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);

  return out;
}

fn unproject(ndc: vec2<f32>, z: f32) -> vec3<f32> {
  let p = panorama.inverse * vec4<f32>(ndc, z, 1.0);

  return p.xyz / p.w;
}

@fragment
fn fragment(in: Screen) -> @location(0) vec4<f32> {
  let uv = in.position.xy / panorama.size.xy;
  let ndc = vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
  let packed = textureLoad(camera_depth, vec2<i32>(in.position.xy), 0);
  let bytes = vec3<u32>(round(packed.rgb * 255.0));
  let depth = select(1.0, f32(bytes.x | (bytes.y << 8u) | (bytes.z << 16u)) / 16777215.0, packed.a > 0.5);
  let near = unproject(ndc, -1.0);
  let ray = normalize(unproject(ndc, 1.0) - near);
  var p = select(near + ray * 1e9, unproject(ndc, depth * 2.0 - 1.0), depth < 1.0);
  // Beyond the backdrop, or the sky: the point of the sphere around the panorama on the ray from the eye, when the eye
  // is within it (from outside, only what stands within it)
  let o = near - panorama.center.xyz;
  let radius = panorama.center.w;

  if (length(p - panorama.center.xyz) > panorama.reach.x) {
    if (panorama.reach.y < 0.5 || dot(o, o) > radius * radius) {
      discard;
    }

    let b = dot(o, ray);
    let c = dot(o, o) - radius * radius;

    p = near + ray * (-b + sqrt(max(b * b - c, 0.0)));
  }

  var sum = vec4<f32>(0.0);

  for (var i = 0; i < CAMERAS; i += 1) {
    if (f32(i) >= panorama.reach.z) {
      break;
    }

    let c = panorama.cameras[i] * vec4<f32>(p - panorama.center.xyz, 1.0);
    let k = panorama.intrinsics[i];
    let s = panorama.sizes[i];

    if (s.w < 0.0) {
      continue;
    }

    var at: vec2<f32>;
    var w = 1.0;

    if (k.x == 0.0) {
      // A 360° camera (no focal): the image equirectangular, its middle straight ahead, its top straight up
      let d = normalize(c.xyz);

      at = vec2<f32>(0.5 + atan2(d.x, d.z) / 6.2831853, 0.5 - asin(clamp(-d.y, -1.0, 1.0)) / 3.1415927);
    } else {
      if (c.z <= 0.0) {
        continue;
      }

      var px = vec2<f32>(k.x * c.x / c.z + s.x * c.y / c.z + k.z, k.y * c.y / c.z + k.w);
      // MicMac's radial distortion (poly357), within its limit
      let d = panorama.distortions[i];
      let v = px - d.xy;
      let v2 = dot(v, v);

      if (v2 > panorama.limits[i].y) {
        continue;
      }

      px += (v2 * (d.z + v2 * (d.w + v2 * panorama.limits[i].x))) * v;
      at = px / s.yz;
      let edge = clamp(20.0 * min(at, 1.0 - at), vec2<f32>(0.0), vec2<f32>(1.0));

      w = min(edge.x, edge.y);

      if (w <= 0.0) {
        continue;
      }
    }

    // Its level given: sampled in a loop that branches on the pixel
    let image = textureSampleLevel(images, linear, at, i32(s.w), 0.0).rgb;

    sum += vec4<f32>(image * w, w);
  }

  if (sum.a <= 0.0) {
    discard;
  }

  return vec4<f32>(sum.rgb / sum.a, panorama.reach.w * min(sum.a, 1.0));
}
