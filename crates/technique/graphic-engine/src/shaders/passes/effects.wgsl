// An effect over the frame (`renderer::effects`), after `view.wgsl`: its uniforms and inputs, the helpers its `effect`
// function calls, the fullscreen triangle and the fragment calling it. The page's WGSL follows.

struct Effect {
  // Clip space (WebGL's, z from -1 to 1) to the local frame
  inverse: mat4x4<f32>,
  // The canvas (device pixels), the time (seconds), the device pixel ratio
  size: vec4<f32>,
  // Metres per unit of the local frame, 1 when the scene's depth is bound, 1 when the features' ids are
  frame: vec4<f32>,
  // The page's numbers (`setValues`)
  values: array<vec4<f32>, 12>,
}

@group(1) @binding(0) var<uniform> fx: Effect;
// The frame so far: the frame's image, or the effect before's
@group(1) @binding(1) var effect_input: texture_2d<f32>;
// The scene's depth (the relief and the solid layers) in a color: 24 bits, alpha 0 where nothing was drawn
@group(1) @binding(2) var effect_depth: texture_2d<f32>;
@group(1) @binding(3) var effect_sampler: sampler;
// The layers' ids by their ordinal in the picking pass (4 a vec4), and that pass: each feature in the color of its
// number + 1, its layer's ordinal in alpha (`pick_color`)
@group(1) @binding(4) var<uniform> effect_layers: array<vec4<u32>, 64>;
@group(1) @binding(5) var effect_ids: texture_2d<f32>;

// The color of the frame so far at a device pixel (clamped to the canvas)
fn color_at(p: vec2<i32>) -> vec4<f32> {
  let size = vec2<i32>(fx.size.xy);

  return textureLoad(effect_input, clamp(p, vec2<i32>(0), size - 1), 0);
}

// The color of the frame so far at a place of the canvas (`uv` from 0 to 1), filtered
fn color(uv: vec2<f32>) -> vec4<f32> {
  return textureSampleLevel(effect_input, effect_sampler, uv, 0.0);
}

// The scene's depth at a device pixel, 0 (near) to 1 (far); 1 where nothing solid was drawn, or without `depth`
fn depth_at(p: vec2<i32>) -> f32 {
  if (fx.frame.y < 0.5) {
    return 1.0;
  }

  let size = vec2<i32>(fx.size.xy);
  let packed = textureLoad(effect_depth, clamp(p, vec2<i32>(0), size - 1), 0);

  if (packed.a < 0.5) {
    return 1.0;
  }

  let bytes = vec3<u32>(round(packed.rgb * 255.0));

  return f32(bytes.x | (bytes.y << 8u) | (bytes.z << 16u)) / 16777215.0;
}

// Where the scene stands at a device pixel: metres from the view's center (x east, y south, z up on the plane)
fn position_at(p: vec2<i32>) -> vec3<f32> {
  let uv = (vec2<f32>(p) + 0.5) / fx.size.xy;
  let q = fx.inverse * vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth_at(p) * 2.0 - 1.0, 1.0);

  return q.xyz / q.w * fx.frame.x;
}

// The distance from the eye to the scene at a device pixel (metres)
fn distance_at(p: vec2<i32>) -> f32 {
  return distance(position_at(p), view.eye.xyz * fx.frame.x);
}

// The picking pass's pixel at a device pixel, as bytes; zeros without `ids`
fn effect_id_bytes(p: vec2<i32>) -> vec4<u32> {
  if (fx.frame.z < 0.5) {
    return vec4<u32>(0u);
  }

  let size = vec2<i32>(fx.size.xy);

  return vec4<u32>(round(textureLoad(effect_ids, clamp(p, vec2<i32>(0), size - 1), 0) * 255.0));
}

// The id of the layer drawn at a device pixel (`layer.id`), 0 for none (the ground, the sky, or without `ids`)
fn layer_at(p: vec2<i32>) -> u32 {
  let ordinal = effect_id_bytes(p).a;

  if (ordinal == 0u) {
    return 0u;
  }

  let k = ordinal - 1u;

  return effect_layers[k / 4u][k % 4u];
}

// The index of the feature drawn at a device pixel in its layer (a hit's `index`), 0xffffffff for none
fn feature_at(p: vec2<i32>) -> u32 {
  let b = effect_id_bytes(p);
  let n = b.r | (b.g << 8u) | (b.b << 16u);

  return select(n - 1u, 0xffffffffu, n == 0u || b.a == 0u);
}

struct EffectOut {
  @builtin(position) position: vec4<f32>,
  @location(0) uv: vec2<f32>,
}

@vertex
fn effect_vertex(@builtin(vertex_index) i: u32) -> EffectOut {
  // One triangle covering the screen (`common.wgsl`'s `fullscreen`, not taken here: this prelude is the page's, its
  // names kept for the page's own WGSL)
  let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;

  return EffectOut(vec4<f32>(p, 0.0, 1.0), vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5));
}

@fragment
fn effect_fragment(in: EffectOut) -> @location(0) vec4<f32> {
  return effect(in.position.xy, in.uv);
}
