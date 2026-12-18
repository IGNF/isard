// An outline in space (a viewshed's cones, the lines of sight): each segment a band a few pixels wide on screen, drawn
// twice over the frame's depth, faint behind the scene (`fragment_outline_faint`) and solid where nothing hides it
// (`fragment_outline`)

struct Outline {
  // The local frame to clip space (z from 0 to 1)
  matrix: mat4x4<f32>,
  // Its color; the canvas (device pixels) and the band's width
  color: vec4<f32>,
  size: vec4<f32>,
}

@group(0) @binding(0) var<uniform> outline: Outline;

struct Band {
  @location(0) start: vec3<f32>,
  @location(1) end: vec3<f32>,
  // Along the segment (0, 1) and across it (-1, 1)
  @location(2) corner: vec2<f32>,
}

@vertex
fn vertex_outline(band: Band) -> Screen {
  var out: Screen;
  var a = outline.matrix * vec4<f32>(band.start, 1.0);
  var b = outline.matrix * vec4<f32>(band.end, 1.0);
  // Clipped to just before the camera: an end behind it would turn the band around
  let near = 1e-4;

  if (a.w < near && b.w < near) {
    out.position = vec4<f32>(0.0, 0.0, 2.0, 1.0);

    return out;
  }

  if (a.w < near) {
    a = mix(a, b, (near - a.w) / (b.w - a.w));
  }

  if (b.w < near) {
    b = mix(b, a, (near - b.w) / (a.w - b.w));
  }

  let half_size = 0.5 * outline.size.xy;
  let along = b.xy / b.w * half_size - a.xy / a.w * half_size;
  let across = select(vec2<f32>(0.0, 1.0), normalize(vec2<f32>(-along.y, along.x)), length(along) > 1e-6);
  var p = mix(a, b, band.corner.x);

  p = vec4<f32>(p.xy + across * band.corner.y * 0.5 * outline.size.z / half_size * p.w, p.zw);
  out.position = p;

  return out;
}

@fragment
fn fragment_outline() -> @location(0) vec4<f32> {
  return vec4<f32>(outline.color.rgb, 1.0);
}

@fragment
fn fragment_outline_faint() -> @location(0) vec4<f32> {
  return vec4<f32>(outline.color.rgb, 0.3);
}
