/**
 * 3D Tiles in Draco in a React Native app: a piece of the Lille photomesh (Métropole Européenne de Lille, 2020, 5 cm,
 * Licence Ouverte 2.0) around the Grand Place, its geometry compressed with Draco, over the IGN orthophoto, a layer of
 * the view (`<IsardMapView>`'s `layers`: plain data, as the WebView takes them).
 */
import { IsardMapView, type MapLayer } from 'isard-react-native';
import { StyleSheet, View } from 'react-native';
import { mount } from '../shared/mount.ts';

const OPTIONS = {
  center: [3.0635, 50.6366],
  zoom: 17,
  pitch: 55,
  bearing: 30,
  basemap: 'ign-ortho',
  projection: 'mercator',
};

const LAYERS: MapLayer[] = [
  {
    id: 'lille-draco',
    type: 'tiles3d',
    url: 'https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v12/tiles3d/lille-draco/tileset.json',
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

mount('Tiles3dDraco', App);
