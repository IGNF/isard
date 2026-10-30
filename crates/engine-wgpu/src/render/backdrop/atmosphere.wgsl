// The sky over the plane (`MapLibre`'s): from the horizon up to the sky, fog below it; after the camera's field of
// view (`FOV`, `HALF_FOV`, set by the engine)

struct Atmosphere {
  inverse: mat4x4<f32>,
  // Colors (RGB); w: the globe factor, then the sky-horizon and horizon-fog blends
  sky: vec4<f32>,
  horizon: vec4<f32>,
  fog: vec4<f32>,
}

@group(0) @binding(0) var<uniform> atmosphere: Atmosphere;

@fragment
fn atmosphere_color(in: Out) -> @location(0) vec4<f32> {
  let dir = ray(atmosphere.inverse, in.ndc);
  // Elevation of the ray over the horizon, radians (local frame: z up)
  let elevation = asin(clamp(dir.z, -1.0, 1.0));
  let up = mix(atmosphere.horizon.rgb, atmosphere.sky.rgb, smoothstep(0.0, max(atmosphere.horizon.w, 1e-3) * FOV, elevation));
  let down = mix(atmosphere.horizon.rgb, atmosphere.fog.rgb, smoothstep(0.0, max(atmosphere.fog.w, 1e-3) * HALF_FOV, -elevation));

  return vec4<f32>(select(down, up, elevation >= 0.0), 1.0 - atmosphere.sky.w);
}
