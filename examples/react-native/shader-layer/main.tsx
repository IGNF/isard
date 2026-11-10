/**
 * A shader layer in a React Native app: the page's geometry drawn with its own WGSL among the layers
 * (`addShaderLayer`, through isard's API from the app: the view's `api`), on WebGPU and on the WebGL2 fallback alike.
 * One hexagonal prism instanced at 576 columns over the centre of Paris, casting its shadows in the sun; the column
 * under the finger picked and lit.
 */
import { IsardMapView, type IsardMapViewHandle } from 'isard-react-native';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';
import { CAMERA, SUN, shaderLayer } from '../../shared/shader-layer.ts';

const OPTIONS = { ...CAMERA, projection: 'mercator', basemap: 'ign-plan', sun: SUN };

/** A hover over a feature, with its index */
const isHit = (event: unknown): event is { hit: { index: number } } =>
  typeof event === 'object' &&
  event !== null &&
  'hit' in event &&
  typeof event.hit === 'object' &&
  event.hit !== null &&
  'index' in event.hit &&
  typeof event.hit.index === 'number';

const App = () => {
  // The columns once the map is there, the one under the finger lit (the only layer picked)
  const ready = ({ api }: IsardMapViewHandle) => {
    const columns = api.addShaderLayer(shaderLayer());

    api.on('hoverfeature', (event: unknown) => {
      columns.setUniform('hovered', isHit(event) ? event.hit.index : -1);
    });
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
AppRegistry.registerComponent('ShaderLayer', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('ShaderLayer', { rootTag: root as unknown as RootTag, initialProps: {} });
