/**
 * A virtual point cloud in a React Native app: four tiles of the IGN's LiDAR HD in the heart of Paris (Licence
 * Ouverte), four COPC files listed in a Virtual Point Cloud (`paris.vpc`) and read as one, colored by class, Eye-Dome
 * Lighting on, over the orthophoto and the relief: a layer of the view (`<IsardMapView>`'s `layers`: plain data, as
 * the WebView takes them), the URL of its VPC.
 */
import { IsardMapView, type MapLayer } from 'isard-react-native';
import { StyleSheet, View } from 'react-native';
import { CAMERA } from '../../shared/vpc.ts';
import { mount } from '../shared/mount.ts';

const OPTIONS = { ...CAMERA, basemap: 'ign-ortho', terrain: 'ign', projection: 'mercator' };

const LAYERS: MapLayer[] = [
  {
    id: 'cloud',
    type: 'pointcloud',
    // The VPC next to the TypeScript example
    url: new URL('../../vpc/paris.vpc', location.href).href,
    colorBy: 'classification',
    edl: true,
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

mount('Vpc', App);
