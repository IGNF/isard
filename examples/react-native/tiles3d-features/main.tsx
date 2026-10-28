/**
 * 3D Tiles features in a React Native app: a city of blocks from the 3D Tiles samples (Cesium's, b3dm with batch
 * tables) picked one by one, each with its properties (`pickFeature` on a 3D Tiles layer: the batch table of 3D Tiles
 * 1.0, the property table of `EXT_structural_metadata` in 1.1), through isard's API from the app (the view's `api`);
 * the layer tinted by a color (`setStyle({ color })`), or each building colored by its height
 * (`setStyle({ featureColor })`: a thematic map, the color of each feature from its properties). A tap lists the
 * building's properties in a sheet of React Native views.
 */
import { IsardMapView, type IsardMapViewHandle, type IsardObject } from 'isard-react-native';
import { useEffect, useRef, useState } from 'react';
import { AppRegistry, type RootTag, StyleSheet, Text, View } from 'react-native';

const OPTIONS = {
  center: [-75.6123, 40.0425],
  zoom: 17.6,
  pitch: 55,
  bearing: 30,
  basemap: 'osm-positron',
  projection: 'mercator',
  tiles3d: true,
};

const isPicked = (value: unknown): value is { feature: { properties: Record<string, unknown> } } =>
  typeof value === 'object' &&
  value !== null &&
  'feature' in value &&
  typeof value.feature === 'object' &&
  value.feature !== null &&
  'properties' in value.feature &&
  typeof value.feature.properties === 'object' &&
  value.feature.properties !== null;

/** A building's properties, its numbers rounded */
const describe = (properties: Record<string, unknown>): string[] =>
  Object.entries(properties).map(
    ([name, value]) => `${name}: ${typeof value === 'number' ? Math.round(value * 1e6) / 1e6 : String(value)}`,
  );

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);
  const city = useRef<IsardObject>(undefined);
  const [picked, setPicked] = useState<string[]>();

  // The city drawn by isard's API, once: the calls wait in order for the map
  useEffect(() => {
    city.current = map.current?.api.addTiles3d({
      url: 'https://raw.githubusercontent.com/CesiumGS/3d-tiles-samples/main/1.0/TilesetWithRequestVolume/city/tileset.json',
      color: '#9ec5fe',
    });
    // Each building colored by its height (its batch table's `Height`: < 9 m, 9–10.5 m, 10.5–12 m, ≥ 12 m; none
    // without one): city.setStyle({ featureColor: js(`(p) => typeof p.Height !== 'number' ? undefined : p.Height < 9
    // ? '#fde725' : p.Height < 10.5 ? '#5ec962' : p.Height < 12 ? '#21918c' : '#3b528b'`) }); another tint:
    // city.setStyle({ color: '#f4a261' })
  }, []);

  return (
    <View style={styles.screen}>
      <IsardMapView
        ref={map}
        style={styles.map}
        options={OPTIONS}
        // The building under a tap: its properties
        onClick={async ({ point }) => {
          const view = map.current;

          if (!view || !city.current) return;

          const hit = await view.valueOf(view.api.pickFeature(point, { layers: [city.current] }));

          setPicked(isPicked(hit) ? describe(hit.feature.properties) : undefined);
        }}
      />
      <View style={styles.sheet}>
        {picked ? (
          picked.map((line) => (
            <Text key={line} style={styles.line}>
              {line}
            </Text>
          ))
        ) : (
          <Text style={styles.title}>Tap a building</Text>
        )}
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
  line: { color: '#1d2433', fontVariant: ['tabular-nums'] },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Tiles3dFeatures', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Tiles3dFeatures', { rootTag: root as unknown as RootTag, initialProps: {} });
