// The ground's colors: the page of each tile (a raster layer's own tile fading in over its stand-in, its saturation and
// opacity; or a group's page, composed and premultiplied: `renderer::draping`), in the columns of the canvas it shows
// in, then the fog; premultiplied out. After `vertex.wgsl`

@group(1) @binding(1) var tiles_sampler: sampler;
@group(1) @binding(2) var tiles: texture_2d_array<f32>;

// The mip level read, one sharper than the derivatives give: a page keeps its first level down to two texels a pixel
// (a linear sample covers them: what a screen of one pixel a point shows of a page made for two), and its smaller
// levels only past that, towards the horizon
const SHARPER_LEVEL: f32 = -1.0;

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
  let x = in.position.x;
  // Sampled first, whatever the slot (then dropped; slot < 0 = none), as the derivatives that choose the mip level ask:
  // between the levels of a composed page (its mipmaps), at the only level of a layer's own pool
  let front = textureSampleBias(tiles, tiles_sampler, in.uv.xy, i32(max(in.slot.x, 0.0)), SHARPER_LEVEL);
  let back = textureSampleBias(tiles, tiles_sampler, in.uv.zw, i32(max(in.slot.y, 0.0)), SHARPER_LEVEL);

  // The ground alone (no raster layer): its depth, no color; and nothing out of its columns
  if (ground_draw.range.z == 0.0 || x < ground_draw.look.z || x > ground_draw.look.w) {
    return vec4<f32>(0.0);
  }

  var c = select(vec4<f32>(0.0), front, in.slot.x >= 0.0);

  // A composed page: premultiplied already, shown as it is, at the opacity of the layers drawn into it as a whole
  // (1 over raster layers: theirs is in the page)
  if (ground_draw.range.w > 0.0) {
    return fog(c * ground_draw.look.x, in.distance);
  }

  if (in.slot.z < 1.0) {
    c = select(vec4<f32>(c.rgb, c.a * in.slot.z), mix(back, c, in.slot.z), in.slot.y >= 0.0);
  }

  let grey = dot(c.rgb, vec3<f32>(0.299, 0.587, 0.114));
  let a = c.a * ground_draw.look.x;

  return fog(vec4<f32>(mix(vec3<f32>(grey), c.rgb, ground_draw.look.y) * a, a), in.distance);
}

// The fog of the atmosphere over `c` (premultiplied) at `distance` from the eye
fn fog(c: vec4<f32>, distance: f32) -> vec4<f32> {
  if (ground_draw.range.y > 0.0) {
    return vec4<f32>(mix(c.rgb, ground_draw.fog.rgb * c.a, smoothstep(ground_draw.range.x, ground_draw.range.y, distance)), c.a);
  }

  return c;
}
