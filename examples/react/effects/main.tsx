/**
 * Effects over the frame in React: the application's own passes in WGSL (`<Effect>`), drawn over the whole frame once
 * it is, in their order. Paris from OpenFreeMap's Liberty style as geometry, its buildings outlined where the scene's
 * depth jumps, then a warm grading; each switched on or off by a state.
 */
import { OPENFREEMAP_STYLES } from 'isard';
import { Effect, Geometry, IsardMap, VectorTiles } from 'isard/react';
import { useState } from 'react';
import { createRoot } from 'react-dom/client';
import { element } from '../../shared/page.ts';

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
// Kept at the module's level: the same arrays from one render to the next
const OUTLINE_COLOR = [0.12, 0.1, 0.16, 1];
const WARMTH = [1];

const App = () => {
  const [outline, setOutline] = useState(true);
  const [grading, setGrading] = useState(true);

  return (
    <>
      <IsardMap id="map" center={[2.3376, 48.8606]} zoom={16.2} pitch={65} bearing={30} basemap="none">
        <VectorTiles style={OPENFREEMAP_STYLES.liberty}>
          <Geometry roofs="generated" />
        </VectorTiles>
        <Effect wgsl={OUTLINE} depth values={OUTLINE_COLOR} enabled={outline} />
        <Effect wgsl={GRADING} order={1} values={WARMTH} enabled={grading} />
      </IsardMap>
      <div className="panel">
        <h1>Effects over the frame</h1>
        <p>The buildings outlined where the scene's depth jumps, then a warm grading.</p>
        <p>
          <label>
            <input type="checkbox" checked={outline} onChange={(e) => setOutline(e.currentTarget.checked)} /> Outlines
          </label>{' '}
          <label>
            <input type="checkbox" checked={grading} onChange={(e) => setGrading(e.currentTarget.checked)} /> Grading
          </label>
        </p>
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
