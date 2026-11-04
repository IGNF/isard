// The projection of a tile's Gaussian splats on WebGPU (after `tiles3d.wgsl`): each splat projected once a frame
// rather than at each corner of its quad, written in the order they are drawn (back to front) for `vertex_projected`.
// Its group (2) bound past the bindings of the tiles' group in the same module

@group(2) @binding(2) var<storage, read> splat_order: array<u32>;
// 32 bytes a splat: its center (clip), its axes (device pixels, two half floats each), its color and opacity (RGBA8),
// its extent (`PROJECTED_STRIDE`)
@group(2) @binding(3) var<storage, read_write> projected: array<vec4<u32>>;

@compute @workgroup_size(256)
fn project(@builtin(global_invocation_id) id: vec3<u32>) {
  if (id.x >= arrayLength(&splat_order)) {
    return;
  }
  let p = project_splat(splat_order[id.x]);
  projected[id.x * 2u] = bitcast<vec4<u32>>(p.clip);
  projected[id.x * 2u + 1u] = vec4<u32>(pack2x16float(p.u), pack2x16float(p.v), pack4x8unorm(p.color), bitcast<u32>(p.extent));
}
