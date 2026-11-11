/**
 * Positions in MGRS, in a React Native app: the MGRS grid over the map (`addMgrsGrid`, through isard's API from the
 * app: the view's `api`), the finger's position in MGRS, the search box reading one, a position given in MGRS marked.
 */
import { IsardMapView, type IsardMapViewHandle } from 'isard-react-native';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';
import { CAMERA, POSITION_LABEL, POSITION_LONLAT } from '../../shared/mgrs.ts';

const OPTIONS = { ...CAMERA, projection: 'mercator', basemap: 'ign-plan' };

/** The position given in MGRS (31U DQ 48252 11954): the middle of the metre it names */
const PLACE = [{ type: 'Feature', geometry: { type: 'Point', coordinates: POSITION_LONLAT }, properties: {} }];

const App = () => {
  // The grid, the controls and the position once the map is there
  const ready = (view: IsardMapViewHandle) => {
    const { api } = view;

    api.addMgrsGrid();
    api.addControl(view.make('SearchControl'), 'top-right');
    api.addControl(view.make('CoordinatesControl', { crs: 'MGRS' }), 'bottom-left');
    api.addCircles({ data: PLACE, color: '#c0392b', radius: 6, strokeColor: '#fff', strokeWidth: 2 });
    api.addSymbols({
      data: PLACE,
      text: POSITION_LABEL,
      size: 13,
      color: '#c0392b',
      haloColor: '#fff',
      haloWidth: 2,
      anchor: 'left',
      offset: [0.8, 0],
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
AppRegistry.registerComponent('Mgrs', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Mgrs', { rootTag: root as unknown as RootTag, initialProps: {} });
