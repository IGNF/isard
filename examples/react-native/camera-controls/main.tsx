/**
 * Camera controls in a React Native app: the gestures set in the map's options (`gestures`: the turn twice as fast,
 * the inertia off), a drag panning, two fingers pinching, turning and tilting.
 */
import { IsardMapView } from 'isard-react-native';
import { StyleSheet, View } from 'react-native';
import { CAMERA } from '../../shared/camera-controls.ts';
import { mount } from '../shared/mount.ts';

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

mount('CameraControls', App);
