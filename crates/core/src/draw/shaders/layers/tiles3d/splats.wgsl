// The projection of a tile's Gaussian splats on WebGPU (after `tiles3d.wgsl`): each splat projected once a frame
// rather than at each corner of its quad, written in the order they are drawn (back to front) for `vertex_projected`.
// Its group (2) bound past the bindings of the tiles' group in the same module (and of the sort's)

@group(2) @binding(7) var<storage, read> splat_order: array<u32>;
// 32 bytes a splat: its center (clip), its axes (device pixels, two half floats each), its color and opacity (RGBA8),
// its extent (`PROJECTED_STRIDE`)
@group(2) @binding(8) var<storage, read_write> projected: array<vec4<u32>>;

@compute @workgroup_size(256)
fn project(@builtin(global_invocation_id) id: vec3<u32>) {
  // Dispatched in rows of 65 535 workgroups past that many (`splats::dispatch_size`)
  let i = id.x + id.y * 65535u * 256u;

  if (i >= arrayLength(&splat_order)) {
    return;
  }

  let p = project_splat(splat_order[i]);

  projected[i * 2u] = bitcast<vec4<u32>>(p.clip);
  projected[i * 2u + 1u] = vec4<u32>(pack2x16float(p.u), pack2x16float(p.v), pack4x8unorm(p.color), bitcast<u32>(p.extent));
}

// The splats drawn off the frame's pass, single-sampled (`Material::SplatsAlone`): hidden where the scene's depth
// (24 bits in a color) is nearer than their center's. At group 3 binding 2, the module's group 2 all taken
@group(3) @binding(2) var splat_scene_depth: texture_2d<f32>;

@fragment
fn fragment_splat_alone(in: SplatOut) -> @location(0) vec4<f32> {
  let packed = textureLoad(splat_scene_depth, vec2<i32>(in.position.xy), 0);

  if (packed.a > 0.5) {
    let bytes = vec3<u32>(round(packed.rgb * 255.0));

    if (in.position.z > f32(bytes.x | (bytes.y << 8u) | (bytes.z << 16u)) / 16777215.0) {
      discard;
    }
  }

  return splat_gaussian(in);
}
