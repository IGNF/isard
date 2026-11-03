/**
 * Gaussian splats in a React Native app: a scene of 2.8 million splats in 3D Tiles (glTF `KHR_gaussian_splatting`,
 * SPZ), a layer of the view (`<IsardMapView>`'s `layers`: plain data, as the WebView takes them).
 */
import { IsardMapView, type MapLayer } from 'isard-react-native';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';
import { CAMERA, TILESET } from '../../shared/splats.ts';

const OPTIONS = { ...CAMERA, basemap: 'osm-positron', projection: 'mercator' };

const LAYERS: MapLayer[] = [{ id: 'elevator', type: 'tiles3d', url: TILESET }];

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
AppRegistry.registerComponent('Splats', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Splats', { rootTag: root as unknown as RootTag, initialProps: {} });
