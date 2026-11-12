/**
 * A point cloud in a React Native app: a LiDAR HD tile (the IGN, COPC) of the Île de la Cité, colored by its classes,
 * Eye-Dome Lighting on, over the orthophoto and the relief, a layer of the view (`<IsardMapView>`'s `layers`: plain
 * data, as the WebView takes them).
 */
import { IsardMapView, type MapLayer } from 'isard-react-native';
import { StyleSheet, View } from 'react-native';
import { NOTRE_DAME } from '../../shared/pointcloud.ts';
import { mount } from '../shared/mount.ts';

const OPTIONS = {
  center: [2.3497, 48.8531],
  zoom: 17.2,
  pitch: 60,
  bearing: -60,
  basemap: 'ign-ortho',
  terrain: 'ign',
  projection: 'mercator',
};

const LAYERS: MapLayer[] = [
  {
    id: 'cloud',
    type: 'pointcloud',
    url: NOTRE_DAME,
    colorBy: 'classification',
    edl: true,
    pointBudget: 2_000_000,
  },
];

const App = () => (
  <View style={styles.screen}>
    <IsardMapView style={styles.map} options={OPTIONS} layers={LAYERS} />
  </View>
);

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

mount('Pointcloud', App);
