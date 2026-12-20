// The vector tiles' fills (after `view.wgsl`, `overlay.wgsl` and the feature styles): drawn as they are on flat
// ground, and into the ground's pages over the relief (`draping`: the same, from the page's view); their pattern
// (`fill-pattern`) from the icon atlas, faded from the whole zoom's to the next's as MapLibre's; their translation
// along the ground (`fill-translate`)

// The fills are not pulled towards the camera
const DEPTH_BIAS: f32 = 0.0;

struct Fill {
  // The camera center (Mercator) in two parts, as the positions
  center_hi: vec2<f32>,
  center_lo: vec2<f32>,
  // The camera center in CSS pixels of the world at the whole zoom under the camera's and at the next (modulo 65536:
  // the patterns anchored to the world, exact around the view)
  pattern: vec4<f32>,
  // The whole zoom, the fraction past it
  zoom: vec4<f32>,
  // The translation along the ground (Mercator), the icon atlas's size (0: no pattern)
  translate: vec4<f32>,
}

@group(3) @binding(0) var<uniform> fill: Fill;
@group(3) @binding(1) var icon_atlas: texture_2d<f32>;
struct Vertex {
  @location(0) hi: vec2<f32>,
  @location(1) lo: vec2<f32>,
  @location(2) feature: u32,
  @location(3) level: f32,
}

struct FillOut {
  @builtin(position) position: vec4<f32>,
  @location(0) @interpolate(flat) color: vec4<f32>,
  // Its pattern's place in the atlas (texels: x, y, width, height), its image pixels per CSS pixel (0: none)
  @location(1) @interpolate(flat) pattern: vec4<f32>,
  @location(2) @interpolate(flat) ratio: f32,
  // Where the pixel lies in CSS pixels of the world at the two zooms
  @location(3) at: vec4<f32>,
  @location(4) @interpolate(flat) feature: u32,
}

// The pattern's pixel at a place (CSS pixels of the world at a whole zoom), repeated
fn pattern_at(at: vec2<f32>, pattern: vec4<f32>, ratio: f32) -> vec4<f32> {
  let p = at * ratio;
  let texel = p - pattern.zw * floor(p / pattern.zw);

  return textureLoad(icon_atlas, vec2<i32>(pattern.xy + texel), 0);
}

@vertex
fn vertex(v: Vertex) -> FillOut {
  var out: FillOut;
  let f = v.feature;

  out.color = feature_color(f, 0u);
  out.feature = f;
  out.color.a *= layer_opacity();

  if (!feature_visible(f)) {
    out.position = HIDDEN;

    return out;
  }

  // The offset from the camera center, part by part: exact even for a polygon as large as the world
  let d = (v.hi - fill.center_hi) + (v.lo - fill.center_lo);
  // Moved along the ground, its pattern with it
  let moved = d + fill.translate.xy;

  out.pattern = style_texel(f, 2u);
  out.ratio = select(0.0, style_texel(f, 3u).x, fill.translate.z > 0.0);
  let world = 512.0 * exp2(fill.zoom.x);

  out.at = vec4<f32>(d * world, d * world * 2.0) + fill.pattern;
  let merc = v.hi + v.lo + fill.translate.xy;
  let c = view.matrix * vec4<f32>(project_up(moved * view.up.w, merc, 0.0), 1.0);

  out.position = c;

  return out;
}

@fragment
fn fragment(in: FillOut) -> @location(0) vec4<f32> {
  if (in.ratio <= 0.0) {
    return in.color;
  }

  let at = in.at;

  // As MapLibre: the pattern of the whole zoom under the camera's fading into the next's, twice as fine
  let p = mix(pattern_at(at.xy, in.pattern, in.ratio), pattern_at(at.zw, in.pattern, in.ratio), fill.zoom.y);

  return vec4<f32>(p.rgb / max(p.a, 1e-4), p.a * in.color.a);
}

// Into the features' ids the effects read (`Layer::encode_ids`): the feature's number across the layer's tiles (its
// tile's first, `pick_base`), the layer's ordinal
@fragment
fn fragment_ids(in: FillOut) -> @location(0) vec4<f32> {
  return pick_color(pick_base() + in.feature);
}
