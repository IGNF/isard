// A raster layer drawn into a page of the ground composed off the frame (`renderer::draping`): its tile fading in
// over its stand-in, its saturation and opacity, premultiplied; the blending lays it over the layers drawn before it

struct Layer {
  // The uv rect of the tile in its slot, of its stand-in in its own
  front: vec4<f32>,
  back: vec4<f32>,
  // The slot of the tile, of its stand-in (< 0: none), the fade-in (0 to 1)
  slots: vec4<f32>,
  // Opacity, saturation
  look: vec4<f32>,
}

@group(0) @binding(0) var<uniform> layer: Layer;
@group(0) @binding(1) var tiles_sampler: sampler;
@group(0) @binding(2) var tiles: texture_2d_array<f32>;

struct Out {
  @builtin(position) position: vec4<f32>,
  // Where in the page, from its north-west corner
  @location(0) page: vec2<f32>,
}

// A triangle over the page, from its vertices' numbers
@vertex
fn vertex(@builtin(vertex_index) i: u32) -> Out {
  let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
  var out: Out;

  out.position = vec4<f32>(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, 0.0, 1.0);
  out.page = p;

  return out;
}

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
  let front = textureSampleLevel(tiles, tiles_sampler, mix(layer.front.xy, layer.front.zw, in.page), i32(max(layer.slots.x, 0.0)), 0.0);
  let back = textureSampleLevel(tiles, tiles_sampler, mix(layer.back.xy, layer.back.zw, in.page), i32(max(layer.slots.y, 0.0)), 0.0);
  let fade = layer.slots.z;
  var c = front;

  if (fade < 1.0) {
    c = select(vec4<f32>(c.rgb, c.a * fade), mix(back, c, fade), layer.slots.y >= 0.0);
  }

  let grey = dot(c.rgb, vec3<f32>(0.299, 0.587, 0.114));
  let a = c.a * layer.look.x;

  return vec4<f32>(mix(vec3<f32>(grey), c.rgb, layer.look.y) * a, a);
}
