/**
 * A GeoPackage in a React Native app (#267): Briançon carried in one SQLite file read in place in the map's page, its
 * tile table reprojected from its Lambert-93 grid (`addGeoPackage`), its forts read as GeoJSON there (isard's
 * `openGeoPackage`, called in the page: the view's `module`) and drawn by geometry type (`js`: a filter run there).
 */
import { IsardMapView, type IsardMapViewHandle, js, prop } from 'isard-react-native';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';
import { CAMERA, DISC, FILL, FORTS, GPKG, IGN, LABEL, OUTLINE } from '../../shared/geopackage.ts';

const OPTIONS = { ...CAMERA, projection: 'mercator' };

const App = () => {
  const ready = (view: IsardMapViewHandle) => {
    const { api } = view;
    const forts = view.module('isard').openGeoPackage(GPKG).features(FORTS);
    const polygon = js("(p, i) => p.name === 'Cité Vauban'");
    const point = js("(p, i) => p.name !== 'Cité Vauban'");

    api.addGeoPackage({ url: GPKG, attribution: IGN });
    api.addFills({ data: forts, ...FILL, filter: polygon });
    api.addLines({ data: forts, ...OUTLINE, filter: polygon });
    api.addCircles({ data: forts, ...DISC, filter: point });
    api.addSymbols({ data: forts, text: prop('name'), ...LABEL });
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
AppRegistry.registerComponent('GeoPackage', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('GeoPackage', { rootTag: root as unknown as RootTag, initialProps: {} });
