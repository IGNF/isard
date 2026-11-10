/**
 * A closed network in a React Native app: the map's requests kept on the network's servers (isard's
 * `setAllowedOrigins`, called in the map's page from the app: `view.module`), PLAN IGN's style, sprite and fonts from
 * a folder gathered by `npx isard-assets` (`glyphs`, the style's URL), its tiles from the Géoplateforme. A raster of
 * OpenStreetMap's tiles, off the network: its requests refused before they go out (a warning in the page's console).
 */
import { IsardMapView, type IsardMapViewHandle } from 'isard-react-native';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';
import { ALLOWED, CAMERA, GLYPHS, OUTSIDE, STYLE } from '../../shared/closed-network.ts';

const OPTIONS = { ...CAMERA, projection: 'mercator', basemap: 'none', glyphs: GLYPHS };

const App = () => {
  // The allowed origins, then PLAN IGN and the raster off the network, once the map is there
  const ready = (view: IsardMapViewHandle) => {
    const { api } = view;

    view.module('isard').setAllowedOrigins(ALLOWED);

    const plan = api.vectorTiles({ style: STYLE });

    plan.raster();
    plan.labels();
    // Off the network: refused
    api.addRaster({ url: OUTSIDE, opacity: 0.5 });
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
AppRegistry.registerComponent('ClosedNetwork', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('ClosedNetwork', { rootTag: root as unknown as RootTag, initialProps: {} });
