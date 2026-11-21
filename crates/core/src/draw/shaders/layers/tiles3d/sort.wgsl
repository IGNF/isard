// The order of a tile's Gaussian splats on WebGPU, back to front (after `tiles3d.wgsl`'s splat data): a counting sort
// of their depths on 65 536 bins between the tile's nearest and farthest (`splats.rs`). Its group (2) bound past the
// bindings of the tiles' group and of the projection's in the same module. Four dispatches in one compute
// pass, each seeing the last one's writes: the bins cleared, each splat's bin counted, the counts summed into the
// bins' first places, each splat placed at its bin's next one. Two splats in one bin keep no order between them: a
// bin is a 65 536th of the tile's depth

struct Sort {
  // The view's direction in the tile's frame (unit), and the depth along it of the farthest corner of the tile's box
  direction: vec4<f32>,
  // The depth of the nearest corner less the farthest's (negative: the farthest first), the splats
  span: f32,
  count: u32,
}

@group(2) @binding(3) var<uniform> sort: Sort;
@group(2) @binding(4) var<storage, read_write> bins: array<atomic<u32>, 65536>;
@group(2) @binding(5) var<storage, read_write> keys: array<u32>;
@group(2) @binding(6) var<storage, read_write> sorted: array<u32>;

const BINS: u32 = 65536u;

@compute @workgroup_size(256)
fn clear(@builtin(global_invocation_id) id: vec3<u32>) {
  atomicStore(&bins[id.x], 0u);
}

// The splat's bin, 0 for the farthest, counted
@compute @workgroup_size(256)
fn count(@builtin(global_invocation_id) id: vec3<u32>) {
  let i = id.x + id.y * 65535u * 256u;

  if (i >= sort.count) {
    return;
  }

  let center = bitcast<vec3<f32>>(splat_texel(i * 2u).xyz);
  let depth = dot(center, sort.direction.xyz);
  let t = clamp((depth - sort.direction.w) / sort.span, 0.0, 1.0);
  let bin = min(u32(t * f32(BINS)), BINS - 1u);

  keys[i] = bin;
  atomicAdd(&bins[bin], 1u);
}

var<workgroup> totals: array<u32, 256>;

// The bins' counts turned into their first places: each of 256 invocations sums 256 bins, the totals scanned in the
// workgroup, then each writes its bins' places
@compute @workgroup_size(256)
fn scan(@builtin(local_invocation_index) t: u32) {
  var sum = 0u;

  for (var k = 0u; k < 256u; k++) {
    sum += atomicLoad(&bins[t * 256u + k]);
  }

  totals[t] = sum;
  workgroupBarrier();

  // Hillis-Steele over the 256 totals, inclusive
  for (var step = 1u; step < 256u; step *= 2u) {
    var add = 0u;

    if (t >= step) {
      add = totals[t - step];
    }

    workgroupBarrier();
    totals[t] += add;
    workgroupBarrier();
  }

  var place = totals[t] - sum;

  for (var k = 0u; k < 256u; k++) {
    let n = atomicLoad(&bins[t * 256u + k]);

    atomicStore(&bins[t * 256u + k], place);
    place += n;
  }
}

// Each splat at its bin's next place
@compute @workgroup_size(256)
fn place(@builtin(global_invocation_id) id: vec3<u32>) {
  let i = id.x + id.y * 65535u * 256u;

  if (i >= sort.count) {
    return;
  }

  sorted[atomicAdd(&bins[keys[i]], 1u)] = i;
}
