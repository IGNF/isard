// The picking pass of a custom layer the page can pick (`render::custom`): where what the page drew shows, the layer
// (its feature 0) at the depth it drew at, before the scene in the '3d' mode; over everything else otherwise. After
// `view.wgsl` (the layer's ordinal)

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

// The scene's depth in a color (a canvas layer's '3d' mode), what the page drew (a canvas: its depth packed on the
// right half in the '3d' mode), the depth it drew at (a layer drawing on the device, '3d')
@group(1) @binding(0) var scene_depth: texture_2d<f32>;
@group(1) @binding(1) var drawn: texture_2d<f32>;
@group(1) @binding(2) var drawn_depth: texture_depth_2d;

struct Picked {
  @location(0) color: vec4<f32>,
  @builtin(frag_depth) depth: f32,
}

// A depth in a color (24 bits, the low byte in red), 1 where nothing was drawn (alpha 0), as `custom.wgsl`
fn unpack(packed: vec4<f32>) -> f32 {
  let bytes = vec3<u32>(round(packed.rgb * 255.0));

  return select(1.0, f32(bytes.x | (bytes.y << 8u) | (bytes.z << 16u)) / 16777215.0, packed.a > 0.5);
}

// Laid over the frame without depth: where it drew, in front
@fragment
fn fragment_pick_over(in: Screen) -> Picked {
  if textureLoad(drawn, vec2<i32>(in.position.xy), 0).a <= 0.0 {
    discard;
  }

  return Picked(pick_color(0u), 0.0);
}

// Drawn on the device against the scene's depth: where it drew, at its depth
@fragment
fn fragment_pick_deep(in: Screen) -> Picked {
  let p = vec2<i32>(in.position.xy);

  if textureLoad(drawn, p, 0).a <= 0.0 {
    discard;
  }

  return Picked(pick_color(0u), textureLoad(drawn_depth, p, 0));
}

// A canvas with its depth packed beside its color: where it drew before the scene, at its depth
@fragment
fn fragment_pick_canvas(in: Screen) -> Picked {
  let p = vec2<i32>(in.position.xy);
  let depth = unpack(textureLoad(drawn, p + vec2<i32>(i32(textureDimensions(drawn).x / 2u), 0), 0));

  if depth >= 1.0 || depth > unpack(textureLoad(scene_depth, p, 0)) {
    discard;
  }

  return Picked(pick_color(0u), depth);
}
