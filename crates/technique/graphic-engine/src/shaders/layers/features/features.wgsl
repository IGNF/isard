// The styles of the features (group 2), after `STYLE_TEXELS` and `table.rs`'s WGSL: per feature, the texels of its
// style its layer keeps (`crate::renderer::feature_tables::Layout`), a value turned into a color by the layer's ramp,
// its visibility; the layer's opacity as zoom stops

// Whether the features are a vector tile's: the only styles of 7 texels
// (`isard_graphic_engine::renderer::FEATURE_TEXELS`)
const OF_VECTOR_TILES = STYLE_TEXELS == 7u;

struct FeatureLayer {
  opacity_zooms: vec4<f32>,
  opacity_values: vec4<f32>,
  // The ramp: its lowest and highest value, 1 when the layer has one; the zoom
  ramp: vec4<f32>,
  // The pixel ratio, 1 when the colors follow the zoom (the vector tiles' features), 1 when all the features have
  // `layer_color`
  misc: vec4<f32>,
  layer_color: vec4<f32>,
}

@group(2) @binding(0) var<uniform> feature_layer: FeatureLayer;
@group(2) @binding(1) var feature_styles: texture_2d<f32>;
@group(2) @binding(2) var feature_values: texture_2d<f32>;
@group(2) @binding(3) var feature_mask: texture_2d<f32>;
@group(2) @binding(4) var feature_ramp: texture_2d<f32>;
@group(2) @binding(5) var feature_ramp_sampler: sampler;

// The texel of the patterns' atlas at a place (CSS pixels of the world at a whole zoom) of a `pattern` repeated (its
// place in the atlas: x, y, width, height), of `ratio` image pixels a CSS pixel
fn pattern_texel(at: vec2<f32>, pattern: vec4<f32>, ratio: f32) -> vec2<i32> {
  let p = at * ratio;

  return vec2<i32>(pattern.xy + p - pattern.zw * floor(p / pattern.zw));
}

fn zoom() -> f32 { return feature_layer.ramp.w; }
fn pixel_ratio() -> f32 { return feature_layer.misc.x; }

fn style_texel(f: u32, k: u32) -> vec4<f32> {
  return textureLoad(feature_styles, table_texel(f * STYLE_TEXELS + k), 0);
}

// Linear between up to four (zoom, value) stops, constant outside
fn stops(z: vec4<f32>, v: vec4<f32>) -> f32 {
  let at = zoom();

  if (at <= z.x) { return v.x; }
  if (at <= z.y) { return mix(v.x, v.y, (at - z.x) / max(z.y - z.x, 1e-6)); }
  if (at <= z.z) { return mix(v.y, v.z, (at - z.y) / max(z.z - z.y, 1e-6)); }
  if (at <= z.w) { return mix(v.z, v.w, (at - z.z) / max(z.w - z.z, 1e-6)); }
  return v.w;
}

fn feature_visible(f: u32) -> bool {
  if (textureLoad(feature_mask, table_texel(f), 0).r <= 0.5) { return false; }
  // A vector tile's feature: hidden out of its zoom range (its
  // filter at each whole zoom); a range whose end is not past its start (0 to 0: a filter that does not read the zoom)
  // shown at every zoom
  if (OF_VECTOR_TILES) {
    let range = style_texel(f, 5u);

    if (range.y > range.x && (zoom() < range.x || zoom() >= range.y)) { return false; }
  }

  return true;
}

// The color of value `v` through the layer's ramp, with the alpha of `c`; `c` without a ramp or a value
fn ramp_color(c: vec4<f32>, v: f32) -> vec4<f32> {
  let r = feature_layer.ramp;

  if (r.z > 0.5 && v < 1e29) {
    let t = clamp((v - r.x) / max(r.y - r.x, 1e-30), 0.0, 1.0);
    let uv = vec2<f32>((t * 255.0 + 0.5) / 256.0, 0.5);
    let ramped = textureSampleLevel(feature_ramp, feature_ramp_sampler, uv, 0.0);

    return vec4<f32>(ramped.rgb, ramped.a * c.a);
  }

  return c;
}

// Its color (k = 0), through the ramp by its value; its second color (k = 1), the last texel of its style
fn feature_color(f: u32, k: u32) -> vec4<f32> {
  if (k > 0u) { return style_texel(f, STYLE_TEXELS - 1u); }
  if (feature_layer.misc.z > 0.5) { return feature_layer.layer_color; }

  var c = style_texel(f, 0u);

  if (feature_layer.misc.y > 0.5) {
    // The color follows the zoom: from the first color at the second zoom of the first size (the tile's level) to
    // the second color at its third (the next level, or two on for a stretched tile whose style still changes), held
    // past them
    let z = style_texel(f, 1u);

    c = mix(c, style_texel(f, STYLE_TEXELS - 1u), clamp((zoom() - z.y) / max(z.z - z.y, 1e-6), 0.0, 1.0));
  }

  if (feature_layer.ramp.z > 0.5) {
    return ramp_color(c, textureLoad(feature_values, table_texel(f), 0).r);
  }

  return c;
}

fn feature_size(f: u32, k: u32) -> f32 { return stops(style_texel(f, 1u + 2u * k), style_texel(f, 2u + 2u * k)); }

fn layer_opacity() -> f32 { return stops(feature_layer.opacity_zooms, feature_layer.opacity_values); }
