/**
 * Gaussian splats in a React Native app: a scene of 2.8 million splats in 3D Tiles (glTF `KHR_gaussian_splatting`,
 * SPZ), a layer of the view (`<IsardMapView>`'s `layers`: plain data, as the WebView takes them).
 */
import { IsardMapView, type MapLayer } from 'isard-react-native';
import { StyleSheet, View } from 'react-native';
import { CAMERA, TILESET } from '../../shared/splats.ts';
import { mount } from '../shared/mount.ts';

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

mount('Splats', App);
