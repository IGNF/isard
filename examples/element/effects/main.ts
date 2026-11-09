/**
 * Effects over the frame: the application's own passes in WGSL (`map.addEffect`), the buildings of Paris outlined where
 * the scene's depth jumps, then a warm grading.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the map awaited from
 * it (`ready`).
 */

import { OPENFREEMAP_STYLES } from 'isard';
import { defineIsardMap } from 'isard/element';
import { mapElement } from '../../shared/page.ts';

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

defineIsardMap();

const map = await mapElement().ready;

map.vectorTiles({ style: OPENFREEMAP_STYLES.liberty }).vectors({ roofs: 'generated' });
map.addEffect({ wgsl: OUTLINE, depth: true, values: [0.12, 0.1, 0.16, 1] });
map.addEffect({ wgsl: GRADING, order: 1, values: [1] });
