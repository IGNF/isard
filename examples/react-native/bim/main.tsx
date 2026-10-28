/**
 * A BIM building in a React Native app: a COLLADA model (iTowns' sample building, exported from Blender) read into a
 * glTF binary in the map's page (`loadCollada` of `isard/formats`: its meshes, its materials' colors and textures, its
 * up axis and unit) and set on the IGN's orthophotos and relief (`addModels`), turned to lie along the orthophoto's
 * building, through isard's API from the app (the view's `module` and `api`).
 */
import { IsardMapView, type IsardMapViewHandle } from 'isard-react-native';
import { useEffect, useRef } from 'react';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';

const BUILDING = 'https://raw.githubusercontent.com/iTowns/iTowns2-sample-data/master/models/collada/building.dae';

const OPTIONS = {
  center: [4.2165, 44.8441],
  zoom: 18.2,
  pitch: 60,
  bearing: 180,
  basemap: 'ign-ortho',
  terrain: 'ign',
};

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);

  // The building read and set by isard's API, once: the calls wait in order for the map
  useEffect(() => {
    const view = map.current;

    if (!view) return;

    // The glTF read in the page, kept there: its handle passed on
    const data = view.module('isard/formats').loadCollada(BUILDING);

    // On the ground under it, turned 36° and a fifth larger, as iTowns' example sets it
    view.api.addModels({ data, instances: [{ lonLat: [4.2165, 44.844], heading: 36, scale: 1.2 }] });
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
AppRegistry.registerComponent('Bim', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Bim', { rootTag: root as unknown as RootTag, initialProps: {} });
