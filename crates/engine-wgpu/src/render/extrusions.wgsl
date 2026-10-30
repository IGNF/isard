// An extrusion layer's blocks (after `view.wgsl`, `overlay.wgsl`, the feature styles and `block_value`: the value a
// block is colored by, `extrusions::LINKED` or the vector tiles' own): polygons raised into blocks, lit by the side
// they face and darker towards their foot; their walls' windows by day (`facades`). In relief a wall's foot stands on
// the ground under it, the roof at its height over the ground at the block's centroid

// The blocks are not pulled towards the camera
const DEPTH_BIAS: f32 = 0.0;

struct Blocks {
  // 1 when the walls show their windows; 1 when colored by a linked network's values, its highest value shown
  params: vec4<f32>,
}

@group(3) @binding(0) var<uniform> blocks: Blocks;

struct Block {
  @location(0) offset: vec2<f32>,
  @location(1) centroid: vec2<f32>,
  @location(2) feature: u32,
  // 0: foot of a wall, 1: top of a wall, 2: roof, 3: gable wall
  @location(3) level: f32,
  @location(4) shade: f32,
  @location(5) along: f32,
  // How far under its roof's top the vertex lies, how high its roof stands (metres; 0, 0: flat)
  @location(6) roof: vec2<f32>,
}

struct BlockOut {
  // The same depth in the depth pass and the color pass of a translucent layer
  @invariant @builtin(position) position: vec4<f32>,
  @location(0) @interpolate(flat) color: vec4<f32>,
  @location(1) shade: f32,
  // 0 at the foot of the walls, 1 at their top and over the roof
  @location(2) level: f32,
  // 1 on the roof, 0 on the walls
  @location(3) roof: f32,
  // Where the building stands (a cell of some 40 m), its base and height (metres)
  @location(4) @interpolate(flat) place: vec2<f32>,
  @location(5) @interpolate(flat) heights: vec2<f32>,
  // The distance along its wall (metres)
  @location(6) along: f32,
  // Its feature (the picking pass)
  @location(7) @interpolate(flat) feature: u32,
}

@vertex
fn vertex(v: Block) -> BlockOut {
  var out: BlockOut;
  out.position = HIDDEN;
  let f = v.feature;
  let height = feature_size(f, 0u);
  let base = feature_size(f, 1u);
  // Through the ramp by its value, else its color
  let own = select(feature_color(f, 0u), style_texel(f, 0u), feature_layer.ramp.z > 0.5);
  out.color = ramp_color(own, block_value(f, textureLoad(feature_values, table_texel(f), 0).r));
  out.color.a *= layer_opacity();
  if (!feature_visible(f) || height <= 0.0) {
    return out;
  }
  let merc = anchor.origin + v.offset;
  // The roof within the building, at most half of its height over its base; the walls up to it
  let roof = min(v.roof.y, 0.5 * max(height - base, 0.0));
  let squeeze = select(0.0, roof / v.roof.y, v.roof.y > 0.0);
  let top = height - roof;
  let over = select(select(base, top, v.level > 0.5), height - v.roof.x * squeeze, v.level > 1.5);
  // The foot on the ground under it, the walls' top and the roof over the ground at the centroid
  let h = select(altitude(merc) + base, altitude(anchor.origin + v.centroid) + over, v.level > 0.5);
  out.position = view.matrix * vec4<f32>(project_up(plane_of(v.offset), merc, h), 1.0);
  out.shade = v.shade;
  out.level = min(v.level, 1.0);
  out.roof = select(0.0, 1.0, v.level > 1.5 && v.level < 2.5);
  let cell = floor((anchor.origin + v.centroid) * 1048576.0);
  out.place = cell - 4096.0 * floor(cell / 4096.0);
  out.heights = vec2<f32>(base, top);
  // Mercator to metres at its latitude
  out.along = v.along * view.body.x * cos(latitude(merc));
  out.feature = f;
  return out;
}

fn hash(q: vec3<f32>) -> f32 {
  var p = fract(q * vec3<f32>(0.1031, 0.1030, 0.0973));
  p += dot(p, p.yxz + 33.33);
  return fract((p.x + p.y) * p.z);
}

@fragment
fn fragment(in: BlockOut) -> @location(0) vec4<f32> {
  // A wall's windows, a grid of bays (3 m) and floors (3.2 m) along the wall and up from its foot; worked out before
  // any branch (its derivatives need every pixel of the quad): how much of a window covers this point, its edges
  // smoothed over a pixel, faded where the windows shrink to half a bay a pixel, from a quarter, where they would
  // shimmer
  let metres = mix(in.heights.x, in.heights.y, in.level) - in.heights.x;
  let cell = vec2<f32>(in.along / 3.0, metres / 3.2);
  let id = floor(cell);
  let f = fract(cell);
  let edge = 0.5 * max(fwidth(cell.x), fwidth(cell.y));
  let near = 1.0 - smoothstep(0.25, 0.5, edge);
  // None past the top of the wall
  let window = select(
    smoothstep(0.25 - edge, 0.25 + edge, f.x) * smoothstep(0.75 + edge, 0.75 - edge, f.x)
      * smoothstep(0.3 - edge, 0.3 + edge, f.y) * smoothstep(0.8 + edge, 0.8 - edge, f.y),
    0.0,
    metres > in.heights.y - in.heights.x - 0.5
  );
  // Darker towards the foot of the walls (the roofs, at level 1 all over, are not)
  let gradient = mix(0.82, 1.0, clamp(in.level, 0.0, 1.0));
  var rgb = in.color.rgb * in.shade * gradient;
  if (blocks.params.x > 0.5 && in.roof < 0.5 && in.level < 0.999) {
    // Glass, some panes lighter (the sky in them) or darker (blinds), lit by the side the wall faces; far away, the
    // quarter of the wall the windows cover as an even tone
    let glass = mix(vec3<f32>(0.2, 0.25, 0.32), vec3<f32>(0.45, 0.52, 0.62), hash(vec3<f32>(id.yx + 3.0, in.place.x + in.place.y)));
    rgb = mix(rgb, glass * (0.55 + 0.45 * in.shade), 0.8 * mix(0.25, window, near));
  }
  return vec4<f32>(rgb, in.color.a);
}

// The picking pass: the feature's color, numbered after the batches or tiles before
@fragment
fn fragment_pick(in: BlockOut) -> @location(0) vec4<f32> {
  return pick_color(pick_base() + in.feature);
}
