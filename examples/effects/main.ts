/**
 * Effects over the frame: the application's own passes in WGSL (`map.addEffect`), drawn over the whole frame once it
 * is, one after the other in their order. Paris from OpenFreeMap's Liberty style as geometry, its buildings outlined
 * where the scene's depth jumps (`depth: true`, `distance_at`), then a warm grading of the colors; each switched on or
 * off. The building or park under the pointer outlined in its own color, from the features' ids (`ids: true`,
 * `layer_at`, `feature_at`). Through WebGPU and the WebGL2 fallback.
 */
import { GeoMap, OPENFREEMAP_STYLES } from 'isard';
import { element } from '../shared/page.ts';

/** Dark where the distance to the scene jumps between neighbouring pixels: the buildings' edges */
const OUTLINE = `
fn effect(p: vec2<f32>, uv: vec2<f32>) -> vec4<f32> {
  let q = vec2<i32>(p);
  let d = distance_at(q);
  let jump = max(
    max(abs(distance_at(q + vec2<i32>(1, 0)) - d), abs(distance_at(q - vec2<i32>(1, 0)) - d)),
    max(abs(distance_at(q + vec2<i32>(0, 1)) - d), abs(distance_at(q - vec2<i32>(0, 1)) - d)),
  );
  let c = color_at(q);
  return vec4<f32>(mix(c.rgb, fx.values[0].rgb, smoothstep(0.02, 0.06, jump / max(d, 1.0))), c.a);
}`;

/** The colors warmed: more red, less blue, by `fx.values[0].x` */
const GRADING = `
fn effect(p: vec2<f32>, uv: vec2<f32>) -> vec4<f32> {
  let c = color_at(vec2<i32>(p));
  let k = fx.values[0].x;
  return vec4<f32>(c.rgb * vec3<f32>(1.0 + 0.08 * k, 1.0, 1.0 - 0.1 * k), c.a);
}`;

/** The feature of `fx.values[0]` (its layer's id, its index) tinted, and outlined where it meets another */
const SELECTED = `
fn selected(q: vec2<i32>) -> bool {
  return layer_at(q) == u32(fx.values[0].x) && feature_at(q) == u32(fx.values[0].y);
}

fn effect(p: vec2<f32>, uv: vec2<f32>) -> vec4<f32> {
  let q = vec2<i32>(p);
  let c = color_at(q);
  if (fx.values[0].x < 1.0) {
    return c;
  }
  let inside = selected(q);
  let edge = inside != selected(q + vec2<i32>(2, 0)) || inside != selected(q + vec2<i32>(0, 2))
    || inside != selected(q - vec2<i32>(2, 0)) || inside != selected(q - vec2<i32>(0, 2));
  let tinted = select(c.rgb, mix(c.rgb, fx.values[1].rgb, 0.35), inside);
  return vec4<f32>(select(tinted, fx.values[1].rgb, edge), c.a);
}`;

const map = await GeoMap.create(element('map'), {
  center: [2.3376, 48.8606],
  zoom: 16.2,
  pitch: 65,
  bearing: 30,
  basemap: 'none',
});

const city = map.vectorTiles({ style: OPENFREEMAP_STYLES.liberty }).vectors({ roofs: 'generated' });

const outline = map.addEffect({ wgsl: OUTLINE, depth: true, values: [0.12, 0.1, 0.16, 1] });
const grading = map.addEffect({ wgsl: GRADING, order: 1, values: [1] });
// Nothing selected (layer 0) until the pointer is over a feature of the city
const hovered = map.addEffect({ wgsl: SELECTED, ids: true, order: 2, values: [0, 0, 0, 0, 1, 0.45, 0.1, 1] });

map.hoverPicking = { layers: [city] };
map.on('hoverfeature', ({ hit }) => {
  hovered.setValues(hit ? [hit.layer.id, hit.index, 0, 0, 1, 0.45, 0.1, 1] : [0, 0, 0, 0, 1, 0.45, 0.1, 1]);
});

const outlineBox = element('outline', HTMLInputElement);
const gradingBox = element('grading', HTMLInputElement);

outlineBox.onchange = () => outline.setEnabled(outlineBox.checked);
gradingBox.onchange = () => grading.setEnabled(gradingBox.checked);
