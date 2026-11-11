/**
 * Elevations from DTED in a React Native app (#267): the relief of the Mont Blanc read from a DTED level 1 cell,
 * composed over the worldwide Terrain Tiles (the map's `terrain` option, its `sources`).
 */
import { IsardMapView, prop } from 'isard-react-native';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';
import { CAMERA, LABEL, SUMMIT, TERRAIN } from '../../shared/dted.ts';

const OPTIONS = { ...CAMERA, basemap: 'ign-ortho', terrain: TERRAIN, projection: 'mercator' };

const App = () => (
  <View style={styles.screen}>
    <IsardMapView
      style={styles.map}
      options={OPTIONS}
      layers={[{ id: 'summit', type: 'symbols', data: SUMMIT, text: prop('name'), ...LABEL }]}
    />
  </View>
);

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Dted', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Dted', { rootTag: root as unknown as RootTag, initialProps: {} });
