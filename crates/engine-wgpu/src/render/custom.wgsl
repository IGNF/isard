// A custom layer (`render::custom`): its depth filled from the scene's before the page draws, then what the page drew
// laid over the frame at the layer's place; or what the page drew in a canvas of its own, its depth beside its color,
// laid over the frame where the scene does not hide it

struct Screen {
  @builtin(position) position: vec4<f32>,
}

@vertex
fn vertex(@builtin(vertex_index) i: u32) -> Screen {
  let p = fullscreen(i);
  var out: Screen;

  out.position = vec4<f32>(p, 0.0, 1.0);

  return out;
}

// The camera's depth of the solid scene in a color (24 bits, alpha 0 where nothing was drawn: `fragment_depth`)
@group(0) @binding(0) var scene_depth: texture_2d<f32>;

// Into the layer's depth: the scene's, its color left
@fragment
fn fragment_fill(in: Screen) -> @builtin(frag_depth) f32 {
  return unpack(textureLoad(scene_depth, vec2<i32>(in.position.xy), 0));
}

// What the page drew (premultiplied), laid over the frame
@group(0) @binding(1) var drawn: texture_2d<f32>;

@fragment
fn fragment_over(in: Screen) -> @location(0) vec4<f32> {
  return textureLoad(drawn, vec2<i32>(in.position.xy), 0);
}

// What the page drew in its canvas (premultiplied), its depth packed on the right half: laid over the frame where it
// drew and the scene stands behind
@fragment
fn fragment_canvas(in: Screen) -> @location(0) vec4<f32> {
  let p = vec2<i32>(in.position.xy);
  let depth = textureLoad(drawn, p + vec2<i32>(i32(textureDimensions(drawn).x / 2u), 0), 0);

  if depth.a < 0.5 || unpack(depth) > unpack(textureLoad(scene_depth, p, 0)) {
    discard;
  }

  return textureLoad(drawn, p, 0);
}
