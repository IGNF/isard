// A raster layer's polar caps (`raster::caps`), after the globe base's uniforms (`globe.wgsl`): past Web Mercator's
// last latitude, each pole's image (an azimuthal view of it, as `grid.ts`'s `capLonLat` draws it) on a disc of the
// sphere at the datum, fading with the globe

struct Cap {
  // Opacity, saturation
  style: vec4<f32>,
}

@group(1) @binding(0) var<uniform> cap: Cap;
@group(1) @binding(1) var images: texture_2d_array<f32>;
@group(1) @binding(2) var images_sampler: sampler;

// From Web Mercator's last latitude to the pole (radians)
const CAP: f32 = 0.08637409704956406;

struct CapOut {
  @builtin(position) position: vec4<f32>,
  @location(0) uv: vec2<f32>,
  @location(1) @interpolate(flat) pole: u32,
}

@vertex
fn vertex_cap(
  @location(0) grid: vec2<f32>,
  // Longitude min, latitude max, longitude max, latitude min (radians)
  @location(1) bounds: vec4<f32>,
) -> CapOut {
  var out: CapOut;
  let lon = mix(bounds.x, bounds.z, grid.x);
  let lat = mix(bounds.y, bounds.w, grid.y);
  let n = vec3<f32>(cos(lat) * cos(lon), cos(lat) * sin(lon), sin(lat));
  let radius = globe.east.w;
  let p = radius * vec3<f32>(dot(n, globe.east.xyz), -dot(n, globe.north.xyz), dot(n, globe.up.xyz))
    - vec3<f32>(0.0, 0.0, radius);
  // Its place in the pole's image: how far from the pole (1 at the disc's edge), towards its longitude
  let south = lat < 0.0;
  let r = (1.5707963 - abs(lat)) / CAP;
  out.uv = 0.5 + 0.5 * r * vec2<f32>(sin(lon), select(cos(lon), -cos(lon), south));
  out.pole = select(0u, 1u, south);
  out.position = globe.matrix * vec4<f32>(p, 1.0);
  return out;
}

@fragment
fn fragment_cap(in: CapOut) -> @location(0) vec4<f32> {
  let c = textureSample(images, images_sampler, in.uv, in.pole);
  let grey = dot(c.rgb, vec3<f32>(0.299, 0.587, 0.114));

  return vec4<f32>(mix(vec3<f32>(grey), c.rgb, cap.style.y), c.a * cap.style.x * globe.color.a);
}
