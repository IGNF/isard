/**
 * Paris by night in a React Native app: the 3D vector map of OpenFreeMap's Liberty style (`vectors()`, `trees()`,
 * `labels()`) once the sun has set (a date of the night): the scene in the blue of the night, the windows of the
 * buildings lit floor by floor, the streets glowing, the labels over them, through isard's API from the app (the
 * view's `api`). The night falls by itself as the sun sets, the lights coming on.
 */
import { IsardMapView, type IsardMapViewHandle, ref } from 'isard-react-native';
import { useEffect, useRef } from 'react';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';

const OPTIONS = {
  center: [2.3322, 48.8705],
  zoom: 16.4,
  pitch: 70,
  bearing: -20,
  basemap: 'none',
  // The 21st of June, 23:30 in Paris
  sun: { date: new Date('2026-06-21T21:30:00Z') },
};

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);

  // The city drawn by isard's API, once: the calls wait in order for the map
  useEffect(() => {
    const api = map.current?.api;

    if (!api) return;

    // Another hour of the day, the sun where it stands then: the evening at 21:00 in Paris
    // api.setSun({ date: new Date('2026-06-21T19:00:00Z') });
    const tiles = api.vectorTiles({ style: ref('OPENFREEMAP_STYLES.liberty') });
    const city = tiles.vectors({ roofs: 'generated' });

    // The buildings opaque: the style's let the streets and their labels show through them (`fill-extrusion-opacity`
    // 0.8)
    city.setPaintProperty('building-3d', 'fill-extrusion-opacity', 1);
    tiles.trees({ colors: { crown: [0.2, 0.42, 0.12, 1] } });
    tiles.lamps();
    tiles.furniture();
    tiles.labels();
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
AppRegistry.registerComponent('VectorNight', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('VectorNight', { rootTag: root as unknown as RootTag, initialProps: {} });
