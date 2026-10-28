/**
 * Trees in a React Native app: the woods of the forest of Fontainebleau as 3D trees over the relief, through isard's
 * API from the app (the view's `api`). The basemap workers scatter the trees over the style's woods and grass
 * (`vectorTiles().trees()`), the same ones whenever a tile comes back; the engine draws them in one instanced draw,
 * dense around the view's center and fewer and fewer away from it.
 */
import { IsardMapView, type IsardMapViewHandle } from 'isard-react-native';
import { useEffect, useRef } from 'react';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';

const OPTIONS = {
  center: [2.6615, 48.4045],
  zoom: 16.3,
  pitch: 72,
  bearing: 20,
  basemap: 'osm-liberty',
  terrain: true,
};

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);

  // The trees of the basemap's data, a lighter green than the default, once: the calls wait in order for the map
  useEffect(() => {
    map.current?.api.vectorTiles().trees({ colors: { crown: [0.2, 0.42, 0.12, 1] } });
  }, []);

  return (
    <View style={styles.screen}>
      <IsardMapView ref={map} style={styles.map} options={OPTIONS} />
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Trees', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Trees', { rootTag: root as unknown as RootTag, initialProps: {} });
