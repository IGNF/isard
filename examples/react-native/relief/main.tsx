/**
 * Relief and a ground shader in a React Native app: the IGN terrain model (RGE ALTI) and PLAN.IGN with its hillshade
 * under the Mont Blanc, from the Géoplateforme, a sky and fog, and a fragment shader run over the ground itself (rings
 * every 500 m around the pointer), so that it lies on the mountains exactly as the basemap does, through isard's API
 * from the app (the view's `api`). The shader gets the Mercator offset of each pixel from its anchor, exact at any zoom.
 */
import { IsardMapView, type IsardMapViewHandle } from 'isard-react-native';
import { useEffect, useRef } from 'react';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';

const MONT_BLANC: [number, number] = [6.8652, 45.8326];

const OPTIONS = {
  center: [6.92, 45.87],
  zoom: 12.2,
  pitch: 68,
  bearing: -140,
  maxPitch: 80,
  basemap: 'ign-plan',
  hillshade: 0.5,
  terrain: { model: 'ign', exaggeration: 1.5 },
  atmosphere: {},
  projection: 'mercator',
};

const SHADER = `
  uniform vec2 u_cursor;
  uniform float u_metres;
  vec4 ground(vec2 offset) {
    // Mercator metres from the cursor, then ground metres (Web Mercator stretches by 1 / cos(latitude))
    float d = length((offset - u_cursor) * ISARD_CIRCUMFERENCE) * u_metres;
    if (d > 3000.0) return vec4(0.0);
    // Distance to the nearest ring, metres; lines two pixels wide whatever the zoom (fwidth: metres per pixel)
    float ring = abs(fract(d / 500.0 + 0.5) - 0.5) * 500.0;
    float line = 1.0 - smoothstep(fwidth(d), 2.0 * fwidth(d), ring);
    float fade = 1.0 - d / 3000.0;
    vec3 c = vec3(0.95, 0.35, 0.15);
    float a = max(line * 0.95, 0.18) * fade;
    return vec4(c * a, a);
  }`;

/** Web Mercator, from 0 to 1 */
const mercator = ([lon, lat]: [number, number]): [number, number] => [
  (lon + 180) / 360,
  0.5 - Math.log(Math.tan(Math.PI / 4 + (lat * Math.PI) / 360)) / (2 * Math.PI),
];

const [AX, AY] = mercator(MONT_BLANC);

const isLonLat = (value: unknown): value is [number, number] =>
  Array.isArray(value) && value.length === 2 && value.every((v) => typeof v === 'number');

/** Where a hover is, if over the map */
const lonLatOf = (hover: unknown): [number, number] | undefined =>
  typeof hover === 'object' && hover !== null && 'lonLat' in hover && isLonLat(hover.lonLat) ? hover.lonLat : undefined;

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);

  // The shader on the ground, once: the calls wait in order for the map
  useEffect(() => {
    const api = map.current?.api;

    if (!api) return;

    const rings = api.addGround({
      anchor: MONT_BLANC,
      code: SHADER,
      uniforms: { u_cursor: [0, 0], u_metres: Math.cos((MONT_BLANC[1] * Math.PI) / 180) },
    });

    // The rings around the pointer: its Mercator offset from the anchor
    api.on('hover', (hover: unknown) => {
      const lonLat = lonLatOf(hover);

      if (!lonLat) return;

      const [x, y] = mercator(lonLat);

      rings.setUniform('u_cursor', [x - AX, y - AY]);
    });
  }, []);

  return (
    <View style={styles.screen}>
      <IsardMapView ref={map} style={styles.map} options={OPTIONS} />
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Relief', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Relief', { rootTag: root as unknown as RootTag, initialProps: {} });
