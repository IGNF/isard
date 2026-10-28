/**
 * 3D Tiles in a React Native app: the Lille photomesh (Métropole Européenne de Lille, 2020, 5 cm, open data) over the
 * IGN orthophoto, a layer of the view (`<IsardMapView>`'s `layers`: plain data, as the WebView takes them).
 */
import { IsardMapView, type MapLayer } from 'isard-react-native';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';

const OPTIONS = {
  center: [3.0635, 50.6366],
  zoom: 17,
  pitch: 55,
  bearing: 30,
  basemap: 'ign-ortho',
  projection: 'mercator',
  tiles3d: true,
};

const LAYERS: MapLayer[] = [
  {
    id: 'lille',
    type: 'tiles3d',
    url: 'https://webimaging.lillemetropole.fr/externe/maillage/2020_mel_5cm/tileset.json',
    maxScreenSpaceError: 8,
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
AppRegistry.registerComponent('Tiles3d', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Tiles3d', { rootTag: root as unknown as RootTag, initialProps: {} });
