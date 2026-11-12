/**
 * A square of Paris in Gaussian splats in a React Native app: the capture cut into 3D Tiles with levels of detail
 * (`bun run splats:tiles`), a layer of the view (`<IsardMapView>`'s `layers`: plain data, as the WebView takes them).
 * No basemap: the scene is not georeferenced.
 */
import { IsardMapView, type MapLayer } from 'isard-react-native';
import { StyleSheet, View } from 'react-native';
import { CAMERA, TILESET } from '../../shared/splats-paris.ts';
import { mount } from '../shared/mount.ts';

const OPTIONS = { ...CAMERA, basemap: 'none', projection: 'mercator' };

const LAYERS: MapLayer[] = [{ id: 'square', type: 'tiles3d', url: TILESET }];

const App = () => (
  <View style={styles.screen}>
    <IsardMapView style={styles.map} options={OPTIONS} layers={LAYERS} />
  </View>
);

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

mount('SplatsParis', App);
