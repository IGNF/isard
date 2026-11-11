/**
 * Tiles carried in an MBTiles file in a React Native app (#267): Briançon's area as PLAN IGN's images, the file read
 * in place by range requests in the map's page (`addMbtiles` through isard's API from the app: the view's `api`).
 */
import { IsardMapView, type IsardMapViewHandle } from 'isard-react-native';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';
import { CAMERA, FILES } from '../../shared/mbtiles.ts';

const OPTIONS = { ...CAMERA, basemap: 'none', projection: 'mercator' };

const App = () => {
  const ready = ({ api }: IsardMapViewHandle) => {
    api.addMbtiles({ url: FILES.images });
  };

  return (
    <View style={styles.screen}>
      <IsardMapView style={styles.map} options={OPTIONS} onReady={ready} />
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Mbtiles', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Mbtiles', { rootTag: root as unknown as RootTag, initialProps: {} });
