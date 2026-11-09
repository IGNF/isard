"""Effects over the frame: the application's own passes in WGSL (`add_effect`), drawn over the whole frame once it is,
in their order. Paris from OpenFreeMap's Liberty style as geometry, its buildings outlined where the scene's depth
jumps, then a warm grading."""

from isard_map import Map, ref

# Dark where the distance to the scene jumps between neighbouring pixels: the buildings' edges
OUTLINE = """
fn effect(p: vec2<f32>, uv: vec2<f32>) -> vec4<f32> {
  let q = vec2<i32>(p);
  let d = distance_at(q);
  let jump = max(
    max(abs(distance_at(q + vec2<i32>(1, 0)) - d), abs(distance_at(q - vec2<i32>(1, 0)) - d)),
    max(abs(distance_at(q + vec2<i32>(0, 1)) - d), abs(distance_at(q - vec2<i32>(0, 1)) - d)),
  );
  let c = color_at(q);
  return vec4<f32>(mix(c.rgb, fx.values[0].rgb, smoothstep(0.02, 0.06, jump / max(d, 1.0))), c.a);
}"""

# The colors warmed: more red, less blue, by `fx.values[0].x`
GRADING = """
fn effect(p: vec2<f32>, uv: vec2<f32>) -> vec4<f32> {
  let c = color_at(vec2<i32>(p));
  let k = fx.values[0].x;
  return vec4<f32>(c.rgb * vec3<f32>(1.0 + 0.08 * k, 1.0, 1.0 - 0.1 * k), c.a);
}"""

m = Map(center=(2.3376, 48.8606), zoom=16.2, pitch=65, bearing=30, basemap="none")
m.vector_tiles(style=ref("OPENFREEMAP_STYLES.liberty")).vectors(roofs="generated")
m.add_effect(wgsl=OUTLINE, depth=True, values=[0.12, 0.1, 0.16, 1])
m.add_effect(wgsl=GRADING, order=1, values=[1])
m
