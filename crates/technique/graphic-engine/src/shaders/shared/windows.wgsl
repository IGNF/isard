// The windows drawn on the walls without a photo, the same on the blocks (`extrusions.wgsl`) and on the 3D Tiles'
// untextured meshes (`tiles3d.wgsl`), after `common.wgsl` (`hash`): glass by day, a third of them lit at night

// A bay along the wall and a floor (metres), chosen by eye
const BAY: f32 = 3.0;
const FLOOR: f32 = 3.2;
// Half the bays a pixel covers from which the windows start to fade, to which they are gone: smaller, they would
// shimmer as the view moves. By day; at night, bright points on dark walls sparkle sooner (bays of 6 pixels to 2)
const GLASS_FADE: vec2<f32> = vec2<f32>(0.25, 0.5);
const LIGHTS_FADE: vec2<f32> = vec2<f32>(0.08, 0.25);

struct Window {
  // How much of a window covers the point, its edges smoothed over a pixel
  cover: f32,
  // Its bay and floor
  id: vec2<f32>,
  // 1 near, 0 where the windows have faded
  near: f32,
}

// The window at `cell` (bays along the wall, floors up it), `edge` half its change over a pixel (worked out before any
// branch: the derivatives need every pixel of the quad), fading as `fade` says
fn window_at(cell: vec2<f32>, edge: f32, fade: vec2<f32>) -> Window {
  let f = fract(cell);
  var w: Window;

  w.id = floor(cell);
  w.near = 1.0 - smoothstep(fade.x, fade.y, edge);
  w.cover = smoothstep(0.25 - edge, 0.25 + edge, f.x) * smoothstep(0.75 + edge, 0.75 - edge, f.x)
    * smoothstep(0.3 - edge, 0.3 + edge, f.y) * smoothstep(0.8 + edge, 0.8 - edge, f.y);

  return w;
}

// A wall's color `rgb` with its windows by day: glass, some panes lighter (the sky in them) or darker (blinds), told
// apart by `wall` (a number of the wall's own), lit by the side the wall faces (`shade`); far away, the quarter of the
// wall the windows cover as an even tone
fn glazed(rgb: vec3<f32>, w: Window, wall: f32, shade: f32) -> vec3<f32> {
  let glass = mix(vec3<f32>(0.2, 0.25, 0.32), vec3<f32>(0.45, 0.52, 0.62), hash(vec3<f32>(w.id.yx + 3.0, wall)));

  return mix(rgb, glass * (0.55 + 0.45 * shade), 0.8 * mix(0.25, w.cover, w.near));
}

// The light a window adds at `night` (0 to 1): about one in three lit, by the first of two `chances` (0 to 1, the same
// from frame to frame), warm, some bluer (screens) by the second; farther, a faint even glow where they are (thousands
// of windows would add up into a glare). `windows` and `glow`: 0 where the wall has none of the one or of the other
fn window_light(w: Window, chances: vec2<f32>, windows: f32, glow: f32, night: f32) -> vec3<f32> {
  let warm = vec3<f32>(1.0, 0.78, 0.45);
  let tint = mix(warm, vec3<f32>(0.75, 0.85, 1.0), step(0.85, chances.y));
  let a = w.cover * windows * step(0.66, chances.x) * w.near * night;
  let far = 0.035 * glow * (1.0 - w.near) * night;

  if (a + far <= 0.01) {
    discard;
  }

  return (tint * a + warm * far) * 0.85;
}
