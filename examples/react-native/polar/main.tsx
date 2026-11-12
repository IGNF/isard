/**
 * A polar view in a React Native app (#252): the map drawn flat in NSIDC's north polar stereographic projection (the
 * map's `projection` option), its grid in kilometres, the pointer's coordinates in it, the compass facing its north
 * (through isard's API from the app: the view's `api`).
 */
import { IsardMapView, type IsardMapViewHandle } from 'isard-react-native';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';
import { CAMERA, POLAR } from '../../shared/polar.ts';

const OPTIONS = { ...CAMERA, projection: POLAR };

const App = () => {
  const ready = (view: IsardMapViewHandle) => {
    view.api.addCrsGrid({ crs: POLAR });
    view.api.addControl(view.make('NavigationControl', { north: POLAR }), 'top-right');
    view.api.addControl(view.make('CoordinatesControl', { crs: POLAR, label: 'EPSG:3413' }), 'bottom-left');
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
AppRegistry.registerComponent('Polar', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Polar', { rootTag: root as unknown as RootTag, initialProps: {} });
