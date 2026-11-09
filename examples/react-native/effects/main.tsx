/**
 * Effects over the frame in a React Native app: the application's own passes in WGSL (`addEffect`), the buildings of
 * Paris outlined where the scene's depth jumps, then a warm grading, through isard's API from the app (the view's
 * `api`).
 */
import { IsardMapView, type IsardMapViewHandle, ref } from 'isard-react-native';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';

const OPTIONS = { center: [2.3376, 48.8606], zoom: 16.2, pitch: 65, bearing: 30, basemap: 'none' };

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

const App = () => {
  // The city and the effects set by isard's API once the map is there
  const ready = (view: IsardMapViewHandle) => {
    const { api } = view;

    api.vectorTiles({ style: ref('OPENFREEMAP_STYLES.liberty') }).vectors({ roofs: 'generated' });
    api.addEffect({ wgsl: OUTLINE, depth: true, values: [0.12, 0.1, 0.16, 1] });
    api.addEffect({ wgsl: GRADING, order: 1, values: [1] });
  };

  return (
    <View style={styles.screen}>
      <IsardMapView style={styles.map} options={OPTIONS} onReady={ready} />
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Effects', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Effects', { rootTag: root as unknown as RootTag, initialProps: {} });
