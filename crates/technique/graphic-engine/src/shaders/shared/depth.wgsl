// A depth of the scene (0 to 1) kept in a color: 24 bits, the low byte in red, alpha 1 where something was drawn. A
// depth texture can be read directly under WebGPU, which could replace this packing: not measured

fn isard_pack_depth(depth: f32) -> vec4<f32> {
  let d = u32(clamp(depth, 0.0, 1.0) * 16777215.0);

  return vec4<f32>(f32(d & 0xffu), f32((d >> 8u) & 0xffu), f32(d >> 16u), 255.0) / 255.0;
}

// The depth packed in a color, 1 where nothing was drawn
fn unpack_depth(packed: vec4<f32>) -> f32 {
  let bytes = vec3<u32>(round(packed.rgb * 255.0));

  return select(1.0, f32(bytes.x | (bytes.y << 8u) | (bytes.z << 16u)) / 16777215.0, packed.a > 0.5);
}
