// An extrusion layer's blocks (after `view.wgsl`, `overlay.wgsl`, the feature styles, `block_value`: the value a
// block is colored by, `extrusions::LINKED` or the vector tiles' own, `block_landmark`: 1 for a landmark, a vector
// tile's building holding a theatre, a museum, a church…, floodlit at night, and `block_pattern_texel`: a texel of the
// patterns' atlas, the vector tiles' icons): polygons raised into blocks, lit by the side they face and darker towards
// their foot; their walls' windows by day (`facades`); a vector tile's block's pattern (`fill-extrusion-pattern`) on
// its roof as on the ground, on its walls along them and up; a raster draped on the roofs, or every face
// (`raster_drape`). In relief a wall's foot stands on the ground under it, the roof at its height over the ground at
// the block's centroid

// The blocks are not pulled towards the camera
const DEPTH_BIAS: f32 = 0.0;

struct Blocks {
  // 1 when the walls show their windows; 1 when colored by a linked network's values, its highest value shown; how
  // dark the night is (0 to 1: the lit windows, `fragment_lights`)
  params: vec4<f32>,
  // The camera center in CSS pixels of the world at the whole zoom under the camera's and at the next (modulo 65536:
  // the patterns anchored to the world)
  pattern: vec4<f32>,
  // The whole zoom, the fraction past it, the patterns' atlas's size (0: no pattern)
  zoom: vec4<f32>,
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
  // Where the building stands (a cell of some 40 m); 1 for a landmark (no office windows, floodlit at night); its
  // pattern's image pixels per CSS pixel (0: none)
  @location(4) @interpolate(flat) place: vec4<f32>,
  // Its base and height (metres)
  @location(5) @interpolate(flat) heights: vec2<f32>,
  // The distance along its wall (metres)
  @location(6) along: f32,
  // Its feature (the picking pass)
  @location(7) @interpolate(flat) feature: u32,
  // In the local frame (the clipping volume's)
  @location(8) local: vec3<f32>,
  // Its pattern's place in the atlas (texels: x, y, width, height)
  @location(9) @interpolate(flat) pattern: vec4<f32>,
  // Where the pixel lies in CSS pixels of the world at the two zooms: on the ground (the roofs), along the wall and up
  @location(10) at: vec4<f32>,
  @location(11) wall_at: vec4<f32>,
  // Where it stands in cells of the draped raster's table
  @location(12) drape: vec2<f32>,
}

// The pattern's pixel at a place (CSS pixels of the world at a whole zoom), repeated
fn pattern_at(at: vec2<f32>, pattern: vec4<f32>, ratio: f32) -> vec4<f32> {
  let p = at * ratio;
  let texel = p - pattern.zw * floor(p / pattern.zw);

  return block_pattern_texel(vec2<i32>(pattern.xy + texel));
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
  // A pattern: the alpha of its color alone
  let ratio = select(0.0, style_texel(f, 5u).w, blocks.zoom.z > 0.0);

  out.pattern = style_texel(f, STYLE_TEXELS - 1u);

  if (ratio > 0.0) {
    out.color = vec4<f32>(1.0, 1.0, 1.0, style_texel(f, 0u).a * layer_opacity());
  }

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

  out.local = project_up(plane_of(v.offset), merc, h);
  out.position = view.matrix * vec4<f32>(out.local, 1.0);
  out.shade = v.shade;
  out.level = min(v.level, 1.0);
  out.roof = select(0.0, 1.0, v.level > 1.5 && v.level < 2.5);
  let cell = floor((anchor.origin + v.centroid) * 1048576.0);

  out.place = vec4<f32>(cell - 4096.0 * floor(cell / 4096.0), block_landmark(f), ratio);
  out.heights = vec2<f32>(base, top);
  // Mercator to metres at its latitude
  let metres = view.body.x * cos(latitude(merc));

  out.along = v.along * metres;
  // The pattern: on the roof where the ground's would be (the offset from the camera center), on a wall along it and
  // up from its foot, in the same pixels
  let world = 512.0 * exp2(blocks.zoom.x);
  let d = plane_of(v.offset) / view.up.w;

  out.at = vec4<f32>(d * world, d * world * 2.0) + blocks.pattern;
  let wall = vec2<f32>(v.along, (over - base) / metres) * world;

  out.wall_at = vec4<f32>(wall, wall * 2.0);
  out.drape = raster_cells(v.offset);
  out.feature = f;

  return out;
}

fn hash(q: vec3<f32>) -> f32 {
  var p = fract(q * vec3<f32>(0.1031, 0.1030, 0.0973));

  p += dot(p, p.yxz + 33.33);

  return fract((p.x + p.y) * p.z);
}

@fragment
fn fragment(in: BlockOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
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
  let n = cross(dpdx(in.local), dpdy(in.local));

  if (clipped(in.local)) {
    discard;
  }

  var color = in.color;

  if (in.place.w > 0.0) {
    // As MapLibre: the pattern of the whole zoom under the camera's fading into the next's, twice as fine
    let at = select(in.wall_at, in.at, in.roof > 0.5);
    let p = mix(pattern_at(at.xy, in.pattern, in.place.w), pattern_at(at.zw, in.pattern, in.place.w), blocks.zoom.y);

    color = vec4<f32>(p.rgb / max(p.a, 1e-4), p.a * in.color.a);
  }

  // Darker towards the foot of the walls (the roofs, at level 1 all over, are not)
  let gradient = mix(0.82, 1.0, clamp(in.level, 0.0, 1.0));
  var rgb = color.rgb * in.shade * gradient;

  if (blocks.params.x > 0.5 && in.place.z < 0.5 && in.roof < 0.5 && in.level < 0.999) {
    // Glass, some panes lighter (the sky in them) or darker (blinds), lit by the side the wall faces; far away, the
    // quarter of the wall the windows cover as an even tone
    let glass = mix(vec3<f32>(0.2, 0.25, 0.32), vec3<f32>(0.45, 0.52, 0.62), hash(vec3<f32>(id.yx + 3.0, in.place.x + in.place.y)));

    rgb = mix(rgb, glass * (0.55 + 0.45 * in.shade), 0.8 * mix(0.25, window, near));
  }

  // The raster draped on the roofs, or on every face (stretched down the walls): its light in its pixels
  if (raster_draped() && (in.roof > 0.5 || raster_on_all_faces())) {
    let d = raster_drape(in.drape);

    rgb = mix(rgb, d.rgb, d.a);
  }

  if (section(front)) {
    return section_color(normalize(n), in.local);
  }

  return vec4<f32>(rgb, color.a);
}

// The picking pass: the feature's color, numbered after the batches or tiles before
@fragment
fn fragment_pick(in: BlockOut) -> @location(0) vec4<f32> {
  if (clipped(in.local)) {
    discard;
  }

  return pick_color(pick_base() + in.feature);
}

// The depth alone (the sun's map, the camera's), cut by the clipping volume
@fragment
fn fragment_clip_depth(in: BlockOut) -> @location(0) vec4<f32> {
  if (clipped(in.local)) {
    discard;
  }

  return depth_color(in.position);
}

// The lit windows at night, added over the very faces drawn once the night has darkened the frame: floors of 3.2 m,
// bays of 3 m along each wall, about one window in three lit, the same ones from frame to frame (a hash of the floor,
// the bay and where the building stands); a landmark floodlit
@fragment
fn fragment_lights(in: BlockOut) -> @location(0) vec4<f32> {
  // Before any branch: the derivatives need every pixel of the quad. Bright points on the dark walls, faded sooner than
  // the glass by day (from bays of 6 pixels to 2): smaller they would sparkle as the view moves; farther, a faint even
  // glow where they are (thousands of windows would add up into a glare)
  let night = blocks.params.w;
  let metres = mix(in.heights.x, in.heights.y, in.level) - in.heights.x;
  let cell = vec2<f32>(in.along / 3.0, metres / 3.2);
  let id = floor(cell);
  let f = fract(cell);
  let edge = 0.5 * max(fwidth(cell.x), fwidth(cell.y));
  let near = 1.0 - smoothstep(0.08, 0.25, edge);
  let window = select(
    smoothstep(0.25 - edge, 0.25 + edge, f.x) * smoothstep(0.75 + edge, 0.75 - edge, f.x)
      * smoothstep(0.3 - edge, 0.3 + edge, f.y) * smoothstep(0.8 + edge, 0.8 - edge, f.y),

    0.0,
    metres > in.heights.y - in.heights.x - 0.5
  );

  if (night <= 0.0 || clipped(in.local)) {
    discard;
  }

  // A landmark floodlit: warm light from the foot of its walls fading up them, each face as lit as it faces the
  // lights (its shade), its roof in their glow
  if (in.place.z > 0.5) {
    let up = clamp(in.level, 0.0, 1.0);
    let light = select(mix(1.5, 0.35, sqrt(up)) * (0.55 + (in.shade - 0.72) * 2.5), 0.2, in.roof > 0.5);

    return vec4<f32>(vec3<f32>(1.0, 0.74, 0.4) * light * night, 0.0);
  }

  // The roofs and the gables have none
  if (in.roof > 0.5 || in.level > 0.999) {
    discard;
  }

  let lit = step(0.66, hash(vec3<f32>(id.x + 0.37 * in.place.y, id.y, in.place.x)));
  // Not the ground floor's shop fronts, none past the top of the wall
  let floors = step(3.2, metres) * step(metres, in.heights.y - in.heights.x - 0.5);
  let a = window * lit * step(1.0, id.y) * near * night;
  let glow = 0.035 * floors * (1.0 - near) * night;

  if (a + glow <= 0.01) {
    discard;
  }

  // Warm light, some windows bluer (screens), drawn with additive blending
  let warm = vec3<f32>(1.0, 0.78, 0.45);
  let tint = mix(warm, vec3<f32>(0.75, 0.85, 1.0), step(0.85, hash(vec3<f32>(id.yx, in.place.x + 7.0 * in.place.y))));

  return vec4<f32>((tint * a + warm * glow) * 0.85, 0.0);
}
