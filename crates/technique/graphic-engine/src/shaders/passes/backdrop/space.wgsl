// Space behind the globe: a deep blue to black sky, stars fixed to the body's frame, the atmosphere's halo

struct Space {
  inverse: mat4x4<f32>,
  // The eye, then the body's radius
  eye: vec4<f32>,
  // The body's axes in the local frame; w: how far under the datum the lowest ground lies (pixels), the globe factor
  east: vec4<f32>,
  north: vec4<f32>,
  up: vec4<f32>,
  // The atmosphere's halo: its color and strength (0 around an airless body)
  halo: vec4<f32>,
}

@group(0) @binding(0) var<uniform> space: Space;

// A number from 0 to 1 of a cell: `hash13` of Dave Hoskins' "Hash without Sine"
fn star_hash(q: vec3<f32>) -> f32 {
  var p = fract(q * 0.1031);

  p += dot(p, p.zyx + 31.32);

  return fract((p.x + p.y) * p.z);
}

// Stars of one layer: at most one per cell of a grid on the direction sphere. A star is never drawn smaller than a
// pixel (`px`, cells per pixel), its light spread over the wider disc: a star narrower than a pixel lit only the
// pixels whose centre it crossed, and twinkled as the globe turned. A layer too fine for the screen fades out.
fn stars(dir: vec3<f32>, cells: f32, density: f32, size: f32, px: f32) -> f32 {
  let p = dir * cells;
  let cell = floor(p);
  let h = star_hash(cell);
  let star = cell + 0.5 + 0.2 * vec3<f32>(star_hash(cell + 1.7) - 0.5, star_hash(cell + 3.1) - 0.5, star_hash(cell + 5.3) - 0.5);
  let d = length(p - star);
  let brightness = 0.35 + 0.65 * star_hash(cell + 9.2);
  let r = max(size, px * cells);
  let light = min(1.0, 2.0 * (size * size) / (r * r));
  let s = brightness * light * (1.0 - smoothstep(0.25, 0.45, px * cells)) * exp(-2.5 * (d * d) / (r * r));

  return select(s, 0.0, h > density);
}

@fragment
fn space_color(in: Out) -> @location(0) vec4<f32> {
  let dir = ray(space.inverse, in.ndc);
  // Local frame (x east, y south, z up) to the body's frame: the sky turns with the globe
  let earth = normalize(space.east.xyz * dir.x - space.north.xyz * dir.y + space.up.xyz * dir.z);
  // Radians of the sky per pixel (the grids' cells per pixel are this times their count)
  let px = length(fwidth(earth));
  let s = stars(earth, 140.0, 0.08, 0.10, px) + stars(earth, 320.0, 0.05, 0.12, px) * 0.7
    + stars(earth, 60.0, 0.03, 0.06, px);
  var color = mix(vec3<f32>(0.003, 0.006, 0.02), vec3<f32>(0.015, 0.03, 0.08), 0.5 + 0.5 * earth.z) + vec3<f32>(s);

  // Atmosphere: glow where the ray passes close to the sphere without hitting it
  let radius = space.eye.w;
  let to_center = vec3<f32>(0.0, 0.0, -radius) - space.eye.xyz;
  let along = max(dot(to_center, dir), 0.0);
  let miss = length(to_center - dir * along) / (radius - space.east.w);
  // Thin and bright at the limb, fading fast into space
  let glow = step(1.0, miss) * exp(-(miss - 1.0) * 28.0);

  color = mix(color, space.halo.rgb, glow * 0.9 * space.halo.a);

  return vec4<f32>(color, space.north.w);
}

