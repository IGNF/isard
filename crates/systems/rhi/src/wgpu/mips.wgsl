// A level of an array's layers computed from the level above it: each texel the mean of the four above it. The last row
// or column of an odd level above is left out, as a level is half the one above rounded down; a side of one texel is
// read twice

@group(0) @binding(0) var above: texture_2d_array<f32>;
@group(0) @binding(1) var level: texture_storage_2d_array<rgba8unorm, write>;
// The layers made, one a workgroup's z
@group(0) @binding(2) var<storage, read> layers: array<u32>;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
  if (any(id.xy >= textureDimensions(level))) {
    return;
  }

  let layer = layers[id.z];
  let last = vec2<i32>(textureDimensions(above)) - 1;
  let corner = vec2<i32>(id.xy) * 2;
  let sum = textureLoad(above, corner, layer, 0)
    + textureLoad(above, min(corner + vec2<i32>(1, 0), last), layer, 0)
    + textureLoad(above, min(corner + vec2<i32>(0, 1), last), layer, 0)
    + textureLoad(above, min(corner + vec2<i32>(1, 1), last), layer, 0);

  textureStore(level, id.xy, layer, sum * 0.25);
}
