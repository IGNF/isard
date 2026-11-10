/**
 * glTF models in a React Native app: a wind turbine (a small GLB next to the TypeScript example) drawn at a row of
 * positions on the IGN relief, one instanced draw, each instance standing on the ground and facing the wind; Cesium's
 * van (Car Kit, CC0) from isard-data, through isard's API from the app (the view's `api`). The
 * instance under the cursor is told in a sheet of React Native views.
 */
import { IsardMapView, type IsardMapViewHandle } from 'isard-react-native';
import { useState } from 'react';
import { AppRegistry, type RootTag, StyleSheet, Text, View } from 'react-native';

/** The turbine next to the TypeScript example, by its URL from this page (the map's page reads it against it) */
const TURBINE = '../../models/wind-turbine.glb';
const VAN = 'https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v6/van/van.glb';

const OPTIONS = {
  center: [2.8, 44.1852],
  zoom: 15.7,
  pitch: 62,
  bearing: 30,
  basemap: 'osm-liberty',
  terrain: { model: 'ign', exaggeration: 1.5, maxZoom: 14 },
  projection: 'mercator',
};

// A row of turbines across the plateau, 250 m apart, the rotors facing the south-west wind
const TURBINES = Array.from({ length: 7 }, (_, i) => ({
  lonLat: [2.7955 + i * 0.0025, 44.183 + i * 0.0013],
  heading: 225,
  scale: 0.9 + 0.05 * (i % 3),
}));

/** A hover with an instance under the cursor */
const isHit = (event: unknown): event is { hit: { index: number } } =>
  typeof event === 'object' &&
  event !== null &&
  'hit' in event &&
  typeof event.hit === 'object' &&
  event.hit !== null &&
  'index' in event.hit &&
  typeof event.hit.index === 'number';

const App = () => {
  const [hovered, setHovered] = useState<number>();

  // The models drawn by isard's API once the map is there
  const ready = ({ api }: IsardMapViewHandle) => {
    api.addModels({ url: TURBINE, instances: TURBINES });
    api.addModels({
      url: VAN,
      instances: [0, 1, 2].map((i) => ({
        lonLat: [2.7992 + i * 0.0003, 44.1846 + i * 0.00015],
        heading: 60,
        scale: 3,
      })),
    });
    // Khronos' morphing cube (CC0): its morph targets' weights played
    api.addModels({
      url: 'https://raw.githubusercontent.com/KhronosGroup/glTF-Sample-Assets/main/Models/AnimatedMorphCube/glTF-Binary/AnimatedMorphCube.glb',
      instances: [{ lonLat: [2.8006, 44.1852], heading: 30, scale: 12 }],
      animation: { speed: 1 },
    });
    // The instance under the cursor: its number in its layer
    api.on('hoverfeature', (event: unknown) => setHovered(isHit(event) ? event.hit.index : undefined));
  };

  return (
    <View style={styles.screen}>
      <IsardMapView style={styles.map} options={OPTIONS} onReady={ready} />
      <View style={styles.sheet}>
        <Text style={styles.title}>{hovered === undefined ? 'A wind farm and vans' : `Instance ${hovered + 1}`}</Text>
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
AppRegistry.registerComponent('Models', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Models', { rootTag: root as unknown as RootTag, initialProps: {} });
