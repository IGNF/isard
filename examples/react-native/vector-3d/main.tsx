/**
 * A 3D vector map in a React Native app: Paris drawn from OpenFreeMap's Liberty style entirely as geometry, its
 * buildings raised with roofs generated from their outlines, the trees of its parks and woods, their shadows on a
 * summer evening, its labels over them, through isard's API from the app (the view's `api`). A tap picks a building,
 * a road or a park and names its style layer in a sheet of React Native views.
 */
import { IsardMapView, type IsardMapViewHandle, ref } from 'isard-react-native';
import { useEffect, useRef, useState } from 'react';
import { AppRegistry, type RootTag, StyleSheet, Text, View } from 'react-native';

const OPTIONS = {
  center: [2.3376, 48.8606],
  zoom: 16.2,
  pitch: 65,
  bearing: 30,
  basemap: 'none',
  // A summer evening, the 21st of June at 19:15 in Paris: the sun low in the west, the shadows long toward the east
  sun: { date: new Date('2026-06-21T17:15:00Z') },
};

const isPicked = (value: unknown): value is { feature: { layer: string } } =>
  typeof value === 'object' && value !== null && 'feature' in value;

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);
  const city = useRef<ReturnType<IsardMapViewHandle['api']['vectorTiles']>>(undefined);
  const [picked, setPicked] = useState<string>();

  // The city drawn by isard's API, once: the calls wait in order for the map
  useEffect(() => {
    const api = map.current?.api;

    if (!api) return;

    const tiles = api.vectorTiles({ style: ref('OPENFREEMAP_STYLES.liberty') });

    // The buildings with roofs generated from their outlines (the tiles have no roof shapes), opaque
    city.current = tiles.vectors({ roofs: 'generated' });
    city.current.setPaintProperty('building-3d', 'fill-extrusion-opacity', 1);
    tiles.trees({ colors: { crown: [0.2, 0.42, 0.12, 1] } });
    tiles.lamps();
    tiles.furniture();
    tiles.labels();
  }, []);

  return (
    <View style={styles.screen}>
      <IsardMapView
        ref={map}
        style={styles.map}
        options={OPTIONS}
        // What is under a tap: the feature's style layer
        onClick={async ({ point }) => {
          const view = map.current;

          if (!view || !city.current) return;

          const hit = await view.valueOf(view.api.pickFeature(point, { layers: [city.current] }));

          setPicked(isPicked(hit) ? hit.feature.layer : undefined);
        }}
      />
      <View style={styles.sheet}>
        <Text style={styles.title}>{picked ?? 'Tap a building, a road or a park'}</Text>
      </View>
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
  sheet: {
    position: 'absolute',
    left: 12,
    right: 12,
    bottom: 12,
    padding: 14,
    borderRadius: 14,
    backgroundColor: 'rgba(255, 255, 255, 0.94)',
  },
  title: { fontSize: 16, fontWeight: '600', color: '#1d2433' },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Vector3d', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Vector3d', { rootTag: root as unknown as RootTag, initialProps: {} });
