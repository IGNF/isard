// The vector tiles' fills (after `view.wgsl`, `overlay.wgsl` and the feature styles): drawn as they are on flat
// ground, over the relief as the prisms of a shadow volume (their bottom and top the tile's, `anchor.bias.zw`); their
// pattern (`fill-pattern`) from the icon atlas, faded from the whole zoom's to the next's as MapLibre's, over the relief
// read on the ground under the pixel, on the plane and on the globe; their translation along the ground
// (`fill-translate`)

// The fills are not pulled towards the camera
const DEPTH_BIAS: f32 = 0.0;

struct Fill {
  // The camera center (Mercator) in two parts, as the positions
  center_hi: vec2<f32>,
  center_lo: vec2<f32>,
  // The camera center in CSS pixels of the world at the whole zoom under the camera's and at the next (modulo 65536:
  // the patterns anchored to the world, exact around the view)
  pattern: vec4<f32>,
  // The whole zoom, the fraction past it, 1 when drawn as a volume, 1 with the relief's depth (`ground_depth`)
  zoom: vec4<f32>,
  // The translation along the ground (Mercator), the icon atlas's size (0: no pattern)
  translate: vec4<f32>,
  // Clip space (WebGL's, z from -1 to 1) to the local frame, the canvas (device pixels): a pixel's ground from the
  // relief's depth
  inverse: mat4x4<f32>,
  screen: vec4<f32>,
  // Its layer of the pixels' colors over the relief (`vectors/pixels.wgsl`), -1 for none
  pixels: vec4<f32>,
}

@group(3) @binding(0) var<uniform> fill: Fill;
@group(3) @binding(1) var icon_atlas: texture_2d<f32>;
// The relief's ground alone from the camera in a color (24 bits, alpha 0 where nothing was drawn: `fragment_depth`)
@group(3) @binding(2) var ground_depth: texture_2d<f32>;
// The pixels' colors over the relief of the fill sublayers of colors of their own, a layer each
@group(3) @binding(3) var pixel_colors: texture_2d_array<f32>;

struct Vertex {
  @location(0) hi: vec2<f32>,
  @location(1) lo: vec2<f32>,
  @location(2) feature: u32,
  @location(3) level: f32,
}

struct FillOut {
  @builtin(position) position: vec4<f32>,
  @location(0) @interpolate(flat) color: vec4<f32>,
  // Its pattern's place in the atlas (texels: x, y, width, height), its image pixels per CSS pixel (0: none) and its
  // average (over the relief, where no ground is under a pixel: past the globe's edge)
  @location(1) @interpolate(flat) pattern: vec4<f32>,
  @location(2) @interpolate(flat) ratio: f32,
  @location(3) @interpolate(flat) average: vec4<f32>,
  // Where the pixel lies in CSS pixels of the world at the two zooms
  @location(4) at: vec4<f32>,
  @location(5) @interpolate(flat) feature: u32,
}

// The pattern's pixel at a place (CSS pixels of the world at a whole zoom), repeated
fn pattern_at(at: vec2<f32>, pattern: vec4<f32>, ratio: f32) -> vec4<f32> {
  let p = at * ratio;
  let texel = p - pattern.zw * floor(p / pattern.zw);

  return textureLoad(icon_atlas, vec2<i32>(pattern.xy + texel), 0);
}

// The average of a pattern (straight alpha)
fn pattern_average(rect: vec4<f32>) -> vec4<f32> {
  var sum = vec4<f32>(0.0);

  for (var k = 0; k < 16; k++) {
    let t = (vec2<f32>(f32(k % 4), f32(k / 4)) + 0.5) / 4.0;

    sum += textureLoad(icon_atlas, vec2<i32>(rect.xy + t * rect.zw), 0);
  }

  sum /= 16.0;

  return vec4<f32>(sum.rgb / max(sum.a, 1e-4), sum.a);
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
  let volume = fill.zoom.z > 0.5;

  out.pattern = style_texel(f, 2u);
  out.ratio = select(0.0, style_texel(f, 3u).x, fill.translate.z > 0.0);
  let world = 512.0 * exp2(fill.zoom.x);

  out.at = vec4<f32>(d * world, d * world * 2.0) + fill.pattern;
  out.average = select(vec4<f32>(0.0), pattern_average(out.pattern), out.ratio > 0.0 && volume);
  let merc = v.hi + v.lo + fill.translate.xy;
  let h = select(0.0, mix(anchor.bias.z, anchor.bias.w, v.level), volume);
  var c = view.matrix * vec4<f32>(project_up(moved * view.up.w, merc, h), 1.0);

  // The prisms reach past the far plane: kept on it rather than clipped, so that their far faces still count behind
  // the ground
  if (volume && c.w > 0.0) {
    c.z = min(c.z, c.w * 0.999999);
  }

  out.position = c;

  return out;
}

@fragment
fn fragment(in: FillOut) -> @location(0) vec4<f32> {
  // Over the relief, features of colors of their own: the pixel's color found by its ground point, not the face's
  if (fill.zoom.z > 0.5 && fill.pixels.x >= 0.0) {
    let found = textureLoad(pixel_colors, vec2<i32>(in.position.xy), i32(fill.pixels.x), 0);

    if (found.a > 0.0) {
      return found;
    }
  }
  if (in.ratio <= 0.0) {
    return in.color;
  }

  var at = in.at;

  if (fill.zoom.z > 0.5) {
    // The prism's face drawn is not the ground: the ground under the pixel from the relief's depth, else its pattern's
    // average
    let packed = textureLoad(ground_depth, vec2<i32>(in.position.xy), 0);

    if (fill.zoom.w < 0.5 || packed.a < 0.5) {
      return vec4<f32>(in.average.rgb, in.average.a * in.color.a);
    }

    let depth = unpack_depth(packed);
    let uv = in.position.xy / fill.screen.xy;
    let p = fill.inverse * vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth * 2.0 - 1.0, 1.0);
    // Its offset from the camera center (Mercator), before the fill's translation
    let d = ground_offset(p.xyz / p.w, fill.center_hi + fill.center_lo) - fill.translate.xy;
    let world = 512.0 * exp2(fill.zoom.x);

    at = vec4<f32>(d * world, d * world * 2.0) + fill.pattern;
  }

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
