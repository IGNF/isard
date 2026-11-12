/**
 * An EPT point cloud in a React Native app: the USGS's LiDAR of Los Angeles (2016, 3DEP, public domain), read by its
 * `ept.json` as the camera moves, colored by its classes, a layer of the view (`<IsardMapView>`'s `layers`).
 */
import { IsardMapView, type MapLayer } from 'isard-react-native';
import { StyleSheet, View } from 'react-native';
import { mount } from '../shared/mount.ts';

const OPTIONS = { center: [-118.2437, 34.0522], zoom: 16.5, pitch: 60, bearing: 30, projection: 'mercator' };

const LAYERS: MapLayer[] = [
  {
    id: 'cloud',
    type: 'pointcloud',
    url: 'https://s3-us-west-2.amazonaws.com/usgs-lidar-public/USGS_LPC_CA_LosAngeles_2016_LAS_2018/ept.json',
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

mount('PointcloudEpt', App);
