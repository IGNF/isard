// A custom layer (`render::custom`): its depth filled from the scene's before the page draws, then what the page drew
// laid over the frame at the layer's place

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

// The camera's depth of the solid scene in a color (24 bits, alpha 0 where nothing was drawn: `fragment_depth`)
@group(0) @binding(0) var scene_depth: texture_2d<f32>;

// Into the layer's depth: the scene's (1 where nothing was drawn), its color left
@fragment
fn fragment_fill(in: Screen) -> @builtin(frag_depth) f32 {
  let packed = textureLoad(scene_depth, vec2<i32>(in.position.xy), 0);
  let bytes = vec3<u32>(round(packed.rgb * 255.0));
  return select(1.0, f32(bytes.x | (bytes.y << 8u) | (bytes.z << 16u)) / 16777215.0, packed.a > 0.5);
}

// What the page drew (premultiplied), laid over the frame
@group(0) @binding(1) var drawn: texture_2d<f32>;

@fragment
fn fragment_over(in: Screen) -> @location(0) vec4<f32> {
  return textureLoad(drawn, vec2<i32>(in.position.xy), 0);
}
