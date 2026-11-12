/**
 * A Potree point cloud in a React Native app: iTowns' sample lion (Potree 2.0, Brotli), stood in the Tuileries by a
 * Transverse Mercator of its own (`crs`, made in the page), a layer of the view (`<IsardMapView>`'s `layers`).
 */
import { IsardMapView, js, type MapLayer } from 'isard-react-native';
import { StyleSheet, View } from 'react-native';
import { mount } from '../shared/mount.ts';

const OPTIONS = { center: [2.32902, 48.8634], zoom: 21.2, pitch: 65, bearing: 0, projection: 'mercator' };

const LAYERS: MapLayer[] = [
  {
    id: 'lion',
    type: 'pointcloud',
    url: 'https://raw.githubusercontent.com/iTowns/iTowns2-sample-data/master/pointclouds/potree2.0/lion/metadata.json',
    crs: js('isard.transverseMercator({ lon0: 2.329, k0: 1, x0: 0, y0: -5414437 })'),
    geoid: false,
    verticalOffset: -2.55,
    colorBy: 'rgb',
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

mount('PointcloudPotree', App);
