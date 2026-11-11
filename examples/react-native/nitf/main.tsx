/**
 * NITF images in a React Native app (#267): a CADRG-like frame of PLAN IGN (vector quantization) placed by its corners
 * as a raster layer, in the map's page (`addNitf` through isard's API from the app: the view's `api`).
 */
import { IsardMapView, type IsardMapViewHandle } from 'isard-react-native';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';
import { CAMERA, FILES, IGN } from '../../shared/nitf.ts';

const OPTIONS = { ...CAMERA, projection: 'mercator' };

const App = () => {
  const ready = ({ api }: IsardMapViewHandle) => {
    api.addNitf({ url: FILES.cadrg, attribution: IGN });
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
AppRegistry.registerComponent('Nitf', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Nitf', { rootTag: root as unknown as RootTag, initialProps: {} });
