/**
 * Camera controls in a React Native app: the gestures set in the map's options (`gestures`: the turn twice as fast,
 * the inertia off), a drag panning, two fingers pinching, turning and tilting.
 */
import { IsardMapView } from 'isard-react-native';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';
import { CAMERA } from '../../shared/camera-controls.ts';

const OPTIONS = {
  ...CAMERA,
  projection: 'mercator',
  basemap: 'osm-liberty',
  gestures: { rotateSpeed: 2, inertia: false },
};

const App = () => (
  <View style={styles.screen}>
    <IsardMapView style={styles.map} options={OPTIONS} />
  </View>
);

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('CameraControls', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('CameraControls', { rootTag: root as unknown as RootTag, initialProps: {} });
