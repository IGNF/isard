/**
 * Models along paths in a React Native app: Cesium's milk trucks going round the Place Charles-de-Gaulle at 30 km/h,
 * each along its path at the map's time (`<IsardMapView>`'s `layers`: models whose instances have a `path`), turned
 * along it, the clock running a lap again and again (`play`, through isard's API from the app).
 */
import { IsardMapView, type IsardMapViewHandle, type MapLayer } from 'isard-react-native';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';
import { CAMERA, INSTANCES, LAP, TRUCK } from '../../shared/model-paths.ts';

const OPTIONS = { ...CAMERA, time: 0, basemap: 'ign-ortho', projection: 'mercator' };
const LAYERS: MapLayer[] = [{ id: 'trucks', type: 'models', url: TRUCK, instances: INSTANCES }];

const App = () => (
  <View style={styles.screen}>
    <IsardMapView
      style={styles.map}
      options={OPTIONS}
      layers={LAYERS}
      onReady={(view: IsardMapViewHandle) => view.api.play({ range: [0, LAP], speed: 1 })}
    />
  </View>
);

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('ModelPaths', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('ModelPaths', { rootTag: root as unknown as RootTag, initialProps: {} });
