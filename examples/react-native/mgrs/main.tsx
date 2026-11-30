/**
 * Positions in MGRS, in a React Native app: the MGRS grid over the map (`addMgrsGrid`, through isard's API from the
 * app: the view's `api`), the finger's position in MGRS, the search box reading one, a position given in MGRS marked.
 */
import { IsardMapView, type IsardMapViewHandle } from 'isard-react-native';
import { StyleSheet, View } from 'react-native';
import { CAMERA, POSITION_LABEL, POSITION_LONLAT } from '../../shared/mgrs.ts';
import { mount } from '../shared/mount.ts';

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
    // A glow around it, fading from its center to its edge (`blur`: 1, MapLibre's `circle-blur`)
    api.addCircles({ data: PLACE, color: 'rgba(192, 57, 43, 0.45)', radius: 22, blur: 1 });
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

mount('Mgrs', App);
