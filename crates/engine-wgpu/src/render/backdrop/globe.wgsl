// The globe base: a plain sphere under the tiles, patches of the tile mesh drawn instanced

struct Globe {
  matrix: mat4x4<f32>,
  // The body's axes in the local frame; w: its radius (pixels), how far under the datum the base lies (pixels)
  east: vec4<f32>,
  north: vec4<f32>,
  up: vec4<f32>,
  // Its color, its alpha the globe factor
  color: vec4<f32>,
}

@group(0) @binding(0) var<uniform> globe: Globe;

@vertex
fn vertex(
  @location(0) grid: vec2<f32>,
  // Longitude min, latitude max, longitude max, latitude min (radians)
  @location(1) bounds: vec4<f32>,
) -> @builtin(position) vec4<f32> {
  let lon = mix(bounds.x, bounds.z, grid.x);
  let lat = mix(bounds.y, bounds.w, grid.y);
  let n = vec3<f32>(cos(lat) * cos(lon), cos(lat) * sin(lon), sin(lat));
  let radius = globe.east.w;
  let p = (radius - globe.north.w) * vec3<f32>(dot(n, globe.east.xyz), -dot(n, globe.north.xyz), dot(n, globe.up.xyz))
    - vec3<f32>(0.0, 0.0, radius);

  return globe.matrix * vec4<f32>(p, 1.0);
}

@fragment
fn fragment() -> @location(0) vec4<f32> {
  return globe.color;
}
