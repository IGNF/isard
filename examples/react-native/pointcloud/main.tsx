/**
 * A point cloud in a React Native app: a LiDAR HD tile (the IGN, COPC) of the Île de la Cité, colored by its classes,
 * Eye-Dome Lighting on, over the orthophoto and the relief, a layer of the view (`<IsardMapView>`'s `layers`: plain
 * data, as the WebView takes them).
 */
import { IsardMapView, type MapLayer } from 'isard-react-native';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';

const OPTIONS = {
  center: [2.3497, 48.8531],
  zoom: 17.2,
  pitch: 60,
  bearing: -60,
  basemap: 'ign-ortho',
  terrain: 'ign',
  projection: 'mercator',
  tiles3d: true,
};

const LAYERS: MapLayer[] = [
  {
    id: 'cloud',
    type: 'pointcloud',
    url: 'https://data.geopf.fr/telechargement/download/LiDARHD-NUALID/NUALHD_1-0__LAZ_LAMB93_KE_2025-06-06/LHD_FXX_0652_6862_PTS_LAMB93_IGN69.copc.laz',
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

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Pointcloud', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Pointcloud', { rootTag: root as unknown as RootTag, initialProps: {} });
